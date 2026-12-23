use crate::{Result, local, runtime, store};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    sync::{Mutex, OnceLock, mpsc},
    time::{Duration, Instant},
};

type Response = std::result::Result<String, String>;

pub static FULL_HISTORY: OnceLock<bool> = OnceLock::new();

pub static BROKER: OnceLock<Broker> = OnceLock::new();

pub struct Broker {
    channel: Mutex<UnixStream>,
    pending: Mutex<HashMap<u64, mpsc::Sender<Response>>>,
    sequence: std::sync::atomic::AtomicU64,
}

impl Broker {
    fn connect() -> Result<()> {
        let socket = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
        socket.peer_addr()?;
        let reader = BufReader::new(socket.try_clone()?);
        let broker = BROKER.get_or_init(|| Broker {
            channel: Mutex::new(socket),
            pending: Mutex::default(),
            sequence: Default::default(),
        });
        std::thread::spawn(move || {
            for line in reader.lines().map_while(|line| line.ok()) {
                let Ok((id, body, error)) =
                    deser_json::from_str::<(u64, Option<String>, Option<String>)>(&line)
                else {
                    break;
                };
                if let Some(sender) = broker.pending.lock().unwrap().remove(&id) {
                    let _ = sender.send(
                        body.ok_or_else(|| error.unwrap_or_else(|| "missing broker reply".into())),
                    );
                }
            }
            std::process::exit(3)
        });
        Ok(())
    }

    pub fn post(&self, path: &str, body: &str) -> Result<String> {
        let id = self
            .sequence
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel();
        let request = deser_json::to_string(&(id, path, body))?;
        self.pending.lock().unwrap().insert(id, sender);
        let result = (|| -> Result<String> {
            writeln!(self.channel.lock().unwrap(), "{request}")?;
            Ok(receiver.recv_timeout(Duration::from_secs(240))??)
        })();
        self.pending.lock().unwrap().remove(&id);
        result
    }
}

pub fn run(mode: &str, prompt: &str) -> Result<()> {
    if mode == "lua-bench" {
        return run_lua_bench(prompt);
    }
    Broker::connect()?;
    if std::env::var_os("OPENAI_API_KEY").is_some()
        || !matches!(
            crate::wasm::run_pure_json(
                b"(module (func (export \"f\") (result i64) i64.const 7))",
                "f",
                "null",
            )
            .as_deref(),
            Ok("7")
        )
    {
        return Err("invalid benchmark environment".into());
    }
    std::fs::File::create_new(store::location()?)?;
    let mut db = store::open()?;
    db.execute(
        "INSERT INTO _config VALUES ('recall',0),('team_max_agents',?)",
        [
            if matches!(mode, "solo" | "learning" | "discovery") || mode.starts_with("local-") {
                0
            } else {
                5
            },
        ],
    )?;
    let scenario = matches!(mode, "local-full" | "local-preview");
    FULL_HISTORY.get_or_init(|| mode == "local-full");
    let permissions = ["local".to_owned()];
    local::configure(&permissions, None);
    let started = Instant::now();
    if scenario {
        let (rows, prompts): (String, Vec<String>) = deser_json::from_str(prompt)?;
        db.execute_batch("CREATE TABLE claims(id INTEGER PRIMARY KEY, category INTEGER, cents INTEGER, reference TEXT)")?;
        db.execute(
            "INSERT INTO claims SELECT value->>0,value->>1,value->>2,value->>3 FROM json_each(?)",
            [rows],
        )?;
        let mut answers = Vec::new();
        for question in prompts {
            let turn = runtime::start(&mut db, "trial", &question, &permissions)?;
            answers.push(runtime::run(&mut db, "trial", turn)?);
        }
        println!(
            "{}",
            deser_json::to_string(&(answers, started.elapsed().as_secs_f64()))?
        );
        return Ok(());
    }
    let prompt = match mode {
        "discovery" => {
            let (text, skills, enabled): (String, Vec<(String, String, String)>, bool) =
                deser_json::from_str(prompt)?;
            db.execute(
                "INSERT INTO _config VALUES ('skill_discovery',?)",
                [enabled],
            )?;
            for (name, section, body) in skills {
                db.execute("INSERT INTO skills VALUES (?,?,?)", [name, section, body])?;
            }
            text
        }
        "learning" => {
            db.execute("INSERT INTO _config VALUES ('skill_discovery',0)", [])?;
            let (text, skills): (String, Vec<(String, String)>) = deser_json::from_str(prompt)?;
            for (name, body) in skills {
                db.execute("INSERT INTO skills VALUES (?,'python',?)", [name, body])?;
            }
            text
        }
        _ => prompt.to_string(),
    };
    let turn = runtime::start(&mut db, "trial", &prompt, &permissions)?;
    let answer = runtime::run(&mut db, "trial", turn)?;
    println!(
        "{}",
        deser_json::to_string(&(turn, answer, started.elapsed().as_secs_f64()))?
    );
    Ok(())
}

#[derive(deser::Deserialize)]
struct BenchWorkload {
    name: String,
    lua: String,
    python: String,
}

#[derive(deser::Deserialize)]
struct BenchSpec {
    iters_lua: usize,
    iters_fresh_py: usize,
    iters_warm_py: usize,
    workloads: Vec<BenchWorkload>,
}

fn percentile_us(samples: &mut [u64], pct: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_unstable();
    let idx = (((samples.len() - 1) as f64) * pct).round() as usize;
    samples[idx.min(samples.len() - 1)] as f64 / 1000.0
}

fn run_lua_bench(spec_path: &str) -> Result<()> {
    let raw = std::fs::read_to_string(spec_path)?;
    let spec: BenchSpec = deser_json::from_str(&raw)?;
    let mut db = store::open()?;
    let session = "lua-bench";
    let owner = "bench-owner";
    let grants = vec![
        "local".to_string(),
        "destructive".to_string(),
        "delivery".to_string(),
    ];
    local::configure(&grants, None);
    let turn = runtime::start(&mut db, session, "lua-bench", &grants)?;
    local::begin(session, turn);
    db.execute(
        "INSERT OR REPLACE INTO _runs(session,owner,until) VALUES(?,?,unixepoch('subsec')+3600)",
        rusqlite::params![session, owner],
    )?;

    let t_compile = Instant::now();
    crate::wasm::lua::warm_module();
    let lua_compile_us = t_compile.elapsed().as_nanos() as f64 / 1000.0;

    let mut rows = Vec::new();
    for (wi, w) in spec.workloads.iter().enumerate() {
        let mut lua_total = Vec::with_capacity(spec.iters_lua);
        let mut lua_inst = Vec::with_capacity(spec.iters_lua);
        let mut lua_exec = Vec::with_capacity(spec.iters_lua);
        let mut lua_fuel = 0u64;
        let mut lua_mem = 0usize;
        let mut lua_out = String::new();
        for i in 0..spec.iters_lua {
            let cid = format!("lua-{wi}-{i}");
            let m = crate::wasm::lua::run_lua_measured(
                &mut db, session, turn, owner, &cid, &w.lua, None, false,
            )?;
            lua_inst.push(m.instantiate_ns);
            lua_exec.push(m.exec_ns);
            lua_total.push(m.instantiate_ns + m.exec_ns);
            lua_fuel = m.fuel_used;
            lua_mem = lua_mem.max(m.peak_memory_bytes);
            lua_out = m.output;
        }

        let mut fpy_total = Vec::with_capacity(spec.iters_fresh_py);
        let mut fpy_fuel = 0u64;
        let mut fpy_mem = 0usize;
        let mut fpy_out = String::new();
        for i in 0..spec.iters_fresh_py {
            let cid = format!("fpy-{wi}-{i}");
            let m = crate::wasm::cpython::bench_run_python_fresh(
                &mut db, session, turn, owner, &cid, &w.python,
            )?;
            fpy_total.push(m.elapsed_ns);
            fpy_fuel = m.fuel_used;
            fpy_mem = fpy_mem.max(m.peak_memory_bytes);
            fpy_out = m.output;
        }

        let _ = crate::wasm::cpython::bench_drain_pool();
        let boot_cid = format!("wpy-boot-{wi}");
        let _ = crate::wasm::cpython::bench_warm_cpython_metrics(
            &mut db, session, turn, owner, &boot_cid, "1+1",
        )?;
        let (boot_fuel, _) = crate::wasm::cpython::bench_drain_pool();

        let warm_cid = format!("wpy-warm-{wi}");
        let _ = crate::wasm::cpython::bench_warm_cpython_metrics(
            &mut db, session, turn, owner, &warm_cid, &w.python,
        )?;
        let mut wpy_total = Vec::with_capacity(spec.iters_warm_py);
        let mut wpy_out = String::new();
        for i in 0..spec.iters_warm_py {
            let cid = format!("wpy-{wi}-{i}");
            let m = crate::wasm::cpython::bench_warm_cpython_metrics(
                &mut db, session, turn, owner, &cid, &w.python,
            )?;
            wpy_total.push(m.elapsed_ns);
            wpy_out = m.output;
        }
        let (pool_total_fuel, wpy_mem) = crate::wasm::cpython::bench_drain_pool();
        let wpy_fuel_per_call =
            pool_total_fuel.saturating_sub(boot_fuel) / (spec.iters_warm_py as u64 + 1).max(1);

        rows.push(format!(
            "{{\"name\":{},\"lua\":{{\"p50_us\":{:.2},\"p99_us\":{:.2},\"inst_p50_us\":{:.2},\"exec_p50_us\":{:.2},\"fuel\":{},\"peak_mem_bytes\":{},\"output\":{}}},\"fresh_py\":{{\"p50_us\":{:.2},\"p99_us\":{:.2},\"fuel\":{},\"peak_mem_bytes\":{},\"output\":{}}},\"warm_py\":{{\"p50_us\":{:.2},\"p99_us\":{:.2},\"fuel\":{},\"peak_mem_bytes\":{},\"output\":{}}}}}",
            deser_json::to_string(&w.name)?,
            percentile_us(&mut lua_total, 0.50),
            percentile_us(&mut lua_total, 0.99),
            percentile_us(&mut lua_inst, 0.50),
            percentile_us(&mut lua_exec, 0.50),
            lua_fuel,
            lua_mem,
            deser_json::to_string(&lua_out)?,
            percentile_us(&mut fpy_total, 0.50),
            percentile_us(&mut fpy_total, 0.99),
            fpy_fuel,
            fpy_mem,
            deser_json::to_string(&fpy_out)?,
            percentile_us(&mut wpy_total, 0.50),
            percentile_us(&mut wpy_total, 0.99),
            wpy_fuel_per_call,
            wpy_mem,
            deser_json::to_string(&wpy_out)?,
        ));
    }

    println!(
        "{{\"lua_cold_compile_us\":{:.2},\"workloads\":[{}]}}",
        lua_compile_us,
        rows.join(",")
    );
    Ok(())
}
