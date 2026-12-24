use crate::{Result, local, runtime, sandbox, store, store::Query, undo, wasm::branch};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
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
    if mode == "swarm-bench" {
        return run_swarm_bench(prompt);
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

#[derive(deser::Deserialize)]
struct SwarmSpec {
    mode: String,
    actors: Option<Vec<usize>>,
    threads: Option<Vec<usize>>,
    repeat: Option<usize>,
    db: Option<String>,
    rows: Option<usize>,
    rows_per_actor: Option<usize>,
    table: Option<String>,
    slice: Option<String>,
    lua: Option<String>,
    results: Option<String>,
    pool: Option<bool>,
    backoff: Option<String>,
    memory_stats: Option<bool>,
}

#[derive(deser::Serialize)]
struct SwarmRun {
    mode: &'static str,
    backoff: &'static str,
    pool: bool,
    memory_stats: bool,
    actors: usize,
    threads: usize,
    repeat: usize,
    rows_per_actor: usize,
    wall_ms: f64,
    actors_per_sec: f64,
    p50_us: f64,
    p99_us: f64,
    max_us: f64,
    setup_p50_us: f64,
    instantiate_p50_us: f64,
    exec_p50_us: f64,
    merge_p50_us: f64,
    commit_ms: f64,
    fuel_p50: u64,
    busy_retries: u64,
    busy_timeouts: u64,
    busy_wait_ms: f64,
    errors: usize,
    error_samples: Vec<String>,
    result_rows: usize,
    peak_rss_bytes: Option<u64>,
    rss_before_bytes: Option<u64>,
    instance_peak_bytes: usize,
    workspace_bytes: u64,
    copy_bytes: u64,
    write_bytes: Option<u64>,
    disk_write_bytes: Option<u64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Rw,
    Ro,
    Copy,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Rw => "shared_wal_rw",
            Mode::Ro => "shared_wal_ro_batch",
            Mode::Copy => "isolated_copy",
        }
    }
}

#[derive(Default)]
struct Sample {
    ns: u64,
    setup_ns: u64,
    instantiate_ns: u64,
    exec_ns: u64,
    merge_ns: u64,
    peak_bytes: usize,
    fuel: u64,
    copy_bytes: u64,
    error: Option<String>,
}

#[derive(Default)]
struct Busy {
    retries: AtomicU64,
    timeouts: AtomicU64,
    slept_ns: AtomicU64,
    walnut: bool,
}

struct Swarm {
    mode: Mode,
    path: String,
    slice: String,
    rw: String,
    ro: String,
    actors: usize,
    rows_per_actor: usize,
    busy: Arc<Busy>,
    pool: bool,
    turn: i64,
}

const SWARM_SESSION: &str = "swarm-bench";
const SWARM_OWNER: &str = "bench-owner";
const SWARM_BUSY_MS: u64 = 5_000;
const SWARM_KERNEL: &str = "local results = {}\nfor _, row in ipairs(rows) do\n  local h = 5381\n  local text = row.text\n  for i = 1, #text do\n    h = (h * 33 ~ text:byte(i)) & 0xffffffff\n  end\n  results[#results + 1] = {\n    id = row.id,\n    hash = h,\n    score = (row.a * row.b + row.grp) % 9973,\n    flag = h % 13 == 0,\n  }\nend\n";

impl Busy {
    fn install(self: &Arc<Self>, db: &mut Connection) -> rusqlite::Result<()> {
        let busy = Arc::clone(self);
        let mut started = Instant::now();
        db.busy_handler(Some(move |tries: i32| {
            const DELAYS: [u64; 12] = [1, 2, 5, 10, 15, 20, 25, 25, 25, 50, 50, 100];
            const TOTALS: [u64; 12] = [0, 1, 3, 8, 18, 33, 53, 78, 103, 128, 178, 228];
            busy.retries.fetch_add(1, Ordering::Relaxed);
            let count = tries.max(0) as usize;
            let delay = if busy.walnut {
                if count == 0 {
                    started = Instant::now();
                }
                if started.elapsed() >= Duration::from_secs(30) {
                    Duration::ZERO
                } else {
                    Duration::from_micros(match count {
                        0..=3 => 50,
                        4..=7 => 100,
                        8..=15 => 250,
                        16..=31 => 500,
                        32..=63 => 1_000,
                        _ => 5_000,
                    })
                }
            } else {
                let (delay, prior) = match DELAYS.get(count) {
                    Some(delay) => (*delay, TOTALS[count]),
                    None => (100, 228 + 100 * (count - 11) as u64),
                };
                Duration::from_millis(delay.min(SWARM_BUSY_MS.saturating_sub(prior)))
            };
            if delay.is_zero() {
                busy.timeouts.fetch_add(1, Ordering::Relaxed);
                return false;
            }
            std::thread::sleep(delay);
            busy.slept_ns
                .fetch_add(delay.as_nanos() as u64, Ordering::Relaxed);
            true
        }))
    }
}

impl Swarm {
    fn run(
        &self,
        main: &mut Option<Connection>,
        index: usize,
        call_id: &str,
    ) -> Result<(Sample, Option<String>)> {
        let mut sample = Sample::default();
        let input = format!(
            "[{},{},{}]",
            index + 1,
            self.rows_per_actor,
            index * self.rows_per_actor
        );
        let started = Instant::now();
        let mut fresh = match (self.mode, main.is_some()) {
            (Mode::Copy, _) | (_, true) => None,
            _ => Some(connect(&self.path, self.mode, &self.busy)?),
        };
        sample.setup_ns = started.elapsed().as_nanos() as u64;
        let db = fresh.as_mut().or(main.as_mut()).expect("swarm connection");
        match self.mode {
            Mode::Rw => {
                let m = crate::wasm::lua::run_lua_measured(
                    db,
                    SWARM_SESSION,
                    self.turn,
                    SWARM_OWNER,
                    call_id,
                    &self.rw,
                    Some(&input),
                    false,
                )?;
                sample.record(&m);
                Ok((sample, None))
            }
            Mode::Ro => {
                let budget = store::cfg(db, "query_max_bytes", 33_554_432)?
                    .clamp(65_536, 1_073_741_824) as usize;
                let json = sandbox::typed_query(
                    db,
                    &self.slice,
                    &format!("[{},{}]", self.rows_per_actor, index * self.rows_per_actor),
                    budget,
                )?;
                let m = crate::wasm::lua::run_lua_measured(
                    db,
                    SWARM_SESSION,
                    self.turn,
                    SWARM_OWNER,
                    call_id,
                    &self.ro,
                    Some(&json),
                    false,
                )?;
                sample.record(&m);
                Ok((sample, Some(m.output)))
            }
            Mode::Copy => {
                let main = main
                    .as_mut()
                    .expect("branch workspace needs a main connection");
                let prepared = branch::fork(main, SWARM_SESSION, self.turn, call_id)?;
                let path = branch::branch_path(main, &prepared.id)?;
                sample.copy_bytes =
                    file_bytes(&path)? + file_bytes(&path.with_extension("base.db"))?;
                sample.setup_ns = started.elapsed().as_nanos() as u64;
                let outcome = (|| -> Result<()> {
                    let mut copy = store::connect(&path.to_string_lossy())?;
                    copy.execute(
                        "INSERT OR REPLACE INTO _runs(session,owner,until) VALUES(?,?,unixepoch('subsec')+3600)",
                        rusqlite::params![SWARM_SESSION, SWARM_OWNER],
                    )?;
                    let m = crate::wasm::lua::run_lua_measured(
                        &mut copy,
                        SWARM_SESSION,
                        self.turn,
                        SWARM_OWNER,
                        call_id,
                        &self.rw,
                        Some(&input),
                        false,
                    )?;
                    sample.record(&m);
                    drop(copy);
                    let started = Instant::now();
                    branch::merge_isolated(main, &prepared.id, self.turn, true, &|_| Ok(()))?;
                    sample.merge_ns = started.elapsed().as_nanos() as u64;
                    Ok(())
                })();
                if let Err(e) = outcome {
                    let _ = branch::discard(main, &prepared.id);
                    return Err(e);
                }
                Ok((sample, None))
            }
        }
    }
}

impl Sample {
    fn record(&mut self, m: &crate::wasm::lua::LuaRunMetrics) {
        self.instantiate_ns = m.instantiate_ns;
        self.exec_ns = m.exec_ns;
        self.peak_bytes = m.peak_memory_bytes;
        self.fuel = m.fuel_used;
    }
}

fn connect(path: &str, mode: Mode, busy: &Arc<Busy>) -> Result<Connection> {
    let mut db = match mode {
        Mode::Ro => {
            let db = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_ONLY
                    | OpenFlags::SQLITE_OPEN_NO_MUTEX
                    | OpenFlags::SQLITE_OPEN_URI,
            )?;
            store::functions(&db)?;
            db
        }
        _ => store::connect(path)?,
    };
    if mode != Mode::Copy {
        busy.install(&mut db)?;
    }
    Ok(db)
}

fn swarm_identifier(name: &str) -> Result<()> {
    let mut bytes = name.bytes();
    if !bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
        || !bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(format!("{name} must match [a-z_][a-z0-9_]*").into());
    }
    Ok(())
}

fn lua_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\{:03}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn swarm_chunks(kernel: &str, slice: &str, results: &str) -> (String, String) {
    let read = format!(
        "local actor, limit, offset = INPUT[1], INPUT[2], INPUT[3]\nlocal rows = walnut.sql_query({}, {{ limit, offset }})\n{kernel}",
        lua_string(slice),
    );
    let write = format!(
        "\nlocal values = {{}}\nfor seq, r in ipairs(results) do\n  values[seq] = string.format('(%d,%d,%s)', actor, seq, \"'\" .. walnut.json_encode(r):gsub(\"'\", \"''\") .. \"'\")\nend\nif #values > 0 then\n  walnut.sql_exec('INSERT INTO {results}(actor, seq, result) VALUES ' .. table.concat(values, ','))\nend\nreturn #values\n",
    );
    let decode = "local columns, raw = INPUT.columns, INPUT.rows\nlocal rows = {}\nfor i = 1, #raw do\n  local source, row = raw[i], {}\n  for j = 1, #columns do\n    row[columns[j]] = source[j]\n  end\n  rows[i] = row\nend\n";
    (
        format!("{read}{write}"),
        format!("{decode}{kernel}\nreturn results\n"),
    )
}

fn file_bytes(path: &std::path::Path) -> Result<u64> {
    Ok(std::fs::metadata(path)?.len())
}

fn proc_kb(field: &str) -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find_map(|line| {
            line.strip_prefix(field)?
                .trim()
                .split(' ')
                .next()?
                .parse::<u64>()
                .ok()
        })
        .map(|kb| kb * 1024)
}

fn proc_io() -> Option<(u64, u64)> {
    let io = std::fs::read_to_string("/proc/self/io").ok()?;
    let get = |name: &str| {
        io.lines()
            .find_map(|line| line.strip_prefix(name)?.trim().parse::<u64>().ok())
    };
    Some((get("wchar:")?, get("write_bytes:")?))
}

fn swarm_spawn(
    swarm: &Swarm,
    threads: usize,
    repeat: usize,
) -> Result<(Vec<Sample>, Vec<Option<String>>)> {
    let next = AtomicUsize::new(0);
    let samples = Mutex::new(
        (0..swarm.actors)
            .map(|_| Sample::default())
            .collect::<Vec<_>>(),
    );
    let outputs = Mutex::new((0..swarm.actors).map(|_| None).collect::<Vec<_>>());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut main = (swarm.mode == Mode::Copy || swarm.pool)
                    .then(|| connect(&swarm.path, swarm.mode, &swarm.busy))
                    .transpose()
                    .expect("open swarm workspace");
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= swarm.actors {
                        break;
                    }
                    let started = Instant::now();
                    let call_id = format!("swarm-{repeat}-{index}");
                    let mut sample = match swarm.run(&mut main, index, &call_id) {
                        Ok((sample, output)) => {
                            outputs.lock().unwrap()[index] = output;
                            sample
                        }
                        Err(e) => Sample {
                            error: Some(e.to_string()),
                            ..Default::default()
                        },
                    };
                    sample.ns = started.elapsed().as_nanos() as u64;
                    samples.lock().unwrap()[index] = sample;
                }
            });
        }
    });
    Ok((samples.into_inner().unwrap(), outputs.into_inner().unwrap()))
}

fn swarm_commit(db: &mut Connection, results: &str, outputs: &[Option<String>]) -> Result<f64> {
    let started = Instant::now();
    let tx = db.immediate()?;
    {
        let mut stmt = tx.prepare(&format!(
            "INSERT INTO {results}(actor, seq, result) SELECT ?1, key + 1, value FROM json_each(?2)"
        ))?;
        for (index, output) in outputs.iter().enumerate() {
            if let Some(output) = output {
                stmt.execute(rusqlite::params![index as i64 + 1, output])?;
            }
        }
    }
    tx.commit()?;
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

fn swarm_reset(db: &mut Connection, results: &str, turn: i64) -> Result<()> {
    db.execute_batch(&format!(
        "DELETE FROM {results}; DELETE FROM _wasm_effects WHERE turn={turn}; DELETE FROM _undo WHERE turn={turn}; DELETE FROM _wasm_branches WHERE parent_turn={turn}; PRAGMA wal_checkpoint(TRUNCATE);"
    ))?;
    Ok(())
}

fn seed_swarm(db: &mut Connection, table: &str, rows: usize) -> Result<()> {
    if db.scalar::<i64>(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
        [table],
    )? > 0
    {
        return Ok(());
    }
    let tx = db.immediate()?;
    let table = undo::ident(table);
    tx.execute_batch(&format!(
        "CREATE TABLE {table}(id INTEGER PRIMARY KEY, grp INTEGER, a INTEGER, b INTEGER, text TEXT)"
    ))?;
    {
        let mut stmt = tx.prepare(&format!("INSERT INTO {table} VALUES (?1,?2,?3,?4,?5)"))?;
        for id in 1..=rows {
            let (a, b) = ((id * 7919) % 10_007, (id * 104_729) % 65_521);
            stmt.execute(rusqlite::params![
                id as i64,
                (id % 97) as i64,
                a as i64,
                b as i64,
                format!("item {id} g{} {a} {b}", id % 97)
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn run_swarm_bench(spec_path: &str) -> Result<()> {
    let raw = std::fs::read_to_string(spec_path)?;
    let spec: SwarmSpec = deser_json::from_str(&raw)?;
    let mode = match spec.mode.as_str() {
        "shared_wal_rw" => Mode::Rw,
        "shared_wal_ro_batch" => Mode::Ro,
        "isolated_copy" => Mode::Copy,
        other => return Err(format!("unknown swarm mode {other}").into()),
    };
    let memory_stats = spec.memory_stats.unwrap_or(true);
    if !memory_stats {
        let code =
            unsafe { rusqlite::ffi::sqlite3_config(rusqlite::ffi::SQLITE_CONFIG_MEMSTATUS, 0) };
        if code != rusqlite::ffi::SQLITE_OK {
            return Err(format!("cannot disable SQLite memory statistics: {code}").into());
        }
    }
    let _dir = if let Some(path) = &spec.db {
        store::select(path)?;
        None
    } else if std::env::var_os("WALNUT_DB").is_none() {
        let dir = tempfile::tempdir()?;
        store::select(&dir.path().join("swarm.db").to_string_lossy())?;
        Some(dir)
    } else {
        None
    };
    let table = spec.table.clone().unwrap_or_else(|| "swarm_items".into());
    let results = undo::ident(
        &spec
            .results
            .clone()
            .unwrap_or_else(|| "swarm_results".into()),
    );
    swarm_identifier(&table)?;
    let mut db = store::open()?;
    let actors_all = spec.actors.unwrap_or_else(|| vec![100, 500, 1000]);
    let threads_all = spec.threads.unwrap_or_else(|| vec![1, 4, 8, 16, 32]);
    let rows_per_actor = spec.rows_per_actor.unwrap_or(10);
    let pool = spec.pool.unwrap_or(false);
    let backoff = match spec.backoff.as_deref() {
        None | Some("sqlite") => "sqlite",
        Some("walnut") => "walnut",
        Some(other) => return Err(format!("unknown swarm backoff {other}").into()),
    };
    if spec.table.is_none() {
        let rows = match spec.rows {
            Some(rows) => rows,
            None => (actors_all.iter().copied().max().unwrap_or(0) * rows_per_actor).max(10_000),
        };
        seed_swarm(&mut db, &table, rows)?;
    }
    let slice = spec.slice.clone().unwrap_or_else(|| {
        format!(
            "SELECT id, grp, a, b, text FROM {} ORDER BY id LIMIT ?1 OFFSET ?2",
            undo::ident(&table)
        )
    });
    let kernel = spec.lua.clone().unwrap_or_else(|| SWARM_KERNEL.into());
    let (rw, ro) = swarm_chunks(&kernel, &slice, &results);
    db.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS {results}(actor INTEGER NOT NULL, seq INTEGER NOT NULL, result TEXT NOT NULL, PRIMARY KEY(actor, seq)) WITHOUT ROWID"
    ))?;
    let path = store::location()?.to_string_lossy().into_owned();
    let grants = vec![
        "local".to_string(),
        "destructive".to_string(),
        "delivery".to_string(),
    ];
    local::configure(&grants, None);
    let turn = runtime::start(&mut db, SWARM_SESSION, "swarm-bench", &grants)?;
    local::begin(SWARM_SESSION, turn);
    db.execute(
        "INSERT OR REPLACE INTO _runs(session,owner,until) VALUES(?,?,unixepoch('subsec')+3600)",
        rusqlite::params![SWARM_SESSION, SWARM_OWNER],
    )?;
    crate::wasm::lua::warm_module();

    let outcome = (|| -> Result<()> {
        for &actors in &actors_all {
            for &threads in &threads_all {
                for repeat in 0..=spec.repeat.unwrap_or(3) {
                    let swarm = Swarm {
                        mode,
                        path: path.clone(),
                        slice: slice.clone(),
                        rw: rw.clone(),
                        ro: ro.clone(),
                        actors,
                        rows_per_actor,
                        busy: Arc::new(Busy {
                            walnut: backoff == "walnut",
                            ..Default::default()
                        }),
                        pool,
                        turn,
                    };
                    swarm_reset(&mut db, &results, turn)?;
                    if repeat == 1 {
                        let _ = std::fs::write("/proc/self/clear_refs", "5\n");
                    }
                    let io_before = proc_io();
                    let rss_before = proc_kb("VmRSS:");
                    let started = Instant::now();
                    let (samples, outputs) = swarm_spawn(&swarm, threads.min(actors), repeat)?;
                    let commit_ms = if mode == Mode::Ro {
                        swarm_commit(&mut db, &results, &outputs)?
                    } else {
                        0.0
                    };
                    let wall = started.elapsed();
                    let result_rows: i64 =
                        db.scalar(&format!("SELECT count(*) FROM {results}"), [])?;
                    let io_after = proc_io();
                    let ok: Vec<&Sample> = samples.iter().filter(|s| s.error.is_none()).collect();
                    let error_samples: Vec<String> = samples
                        .iter()
                        .filter_map(|s| s.error.clone())
                        .take(3)
                        .collect();
                    if repeat == 0 {
                        if let Some(error) = error_samples.first() {
                            return Err(format!("swarm-bench warm-up failed: {error}").into());
                        }
                        continue;
                    }
                    let column = |pick: fn(&Sample) -> u64| -> Vec<u64> {
                        ok.iter().map(|s| pick(s)).collect()
                    };
                    let (mut ns, mut setup, mut inst, mut exec, mut merge, fuel) = (
                        column(|s| s.ns),
                        column(|s| s.setup_ns),
                        column(|s| s.instantiate_ns),
                        column(|s| s.exec_ns),
                        column(|s| s.merge_ns),
                        column(|s| s.fuel),
                    );
                    let run = SwarmRun {
                        mode: mode.name(),
                        backoff,
                        pool,
                        memory_stats,
                        actors,
                        threads: threads.min(actors),
                        repeat,
                        rows_per_actor,
                        wall_ms: wall.as_secs_f64() * 1000.0,
                        actors_per_sec: actors as f64 / wall.as_secs_f64(),
                        p50_us: percentile_us(&mut ns, 0.50),
                        p99_us: percentile_us(&mut ns, 0.99),
                        max_us: ns.last().copied().unwrap_or(0) as f64 / 1000.0,
                        setup_p50_us: percentile_us(&mut setup, 0.50),
                        instantiate_p50_us: percentile_us(&mut inst, 0.50),
                        exec_p50_us: percentile_us(&mut exec, 0.50),
                        merge_p50_us: percentile_us(&mut merge, 0.50),
                        commit_ms,
                        fuel_p50: fuel.get(fuel.len() / 2).copied().unwrap_or(0),
                        busy_retries: swarm.busy.retries.load(Ordering::Relaxed),
                        busy_timeouts: swarm.busy.timeouts.load(Ordering::Relaxed),
                        busy_wait_ms: swarm.busy.slept_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0,
                        errors: samples.len() - ok.len(),
                        error_samples,
                        result_rows: result_rows.max(0) as usize,
                        peak_rss_bytes: proc_kb("VmHWM:"),
                        rss_before_bytes: rss_before,
                        instance_peak_bytes: ok.iter().map(|s| s.peak_bytes).max().unwrap_or(0),
                        workspace_bytes: db
                            .scalar::<i64>(
                                "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
                                [],
                            )?
                            .max(0) as u64,
                        copy_bytes: samples.iter().map(|s| s.copy_bytes).sum(),
                        write_bytes: io_before.zip(io_after).map(|(b, a)| a.0 - b.0),
                        disk_write_bytes: io_before
                            .zip(io_after)
                            .map(|(b, a)| a.1.saturating_sub(b.1)),
                    };
                    println!("{}", deser_json::to_string(&run)?);
                }
            }
        }
        Ok(())
    })();
    runtime::log(&db, SWARM_SESSION, turn, "end", "{}")?;
    outcome
}
