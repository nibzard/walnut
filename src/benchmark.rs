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
    Broker::connect()?;
    if std::env::var_os("OPENAI_API_KEY").is_some()
        || !matches!(
            crate::wasm::run_pure_json(
                b"(module (func (export \"f\") (result i64) i64.const 7))",
                "f",
                "null",
                crate::wasm::DEFAULT_FUEL,
                crate::wasm::DEFAULT_MEMORY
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
            if mode == "solo"
                || matches!(mode, "learning" | "discovery")
                || mode.starts_with("local-")
            {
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
    let question;
    let prompt = if mode == "discovery" {
        let (text, skills, enabled): (String, Vec<(String, String, String)>, bool) =
            deser_json::from_str(prompt)?;
        db.execute(
            "INSERT INTO _config VALUES ('skill_discovery',?)",
            [enabled],
        )?;
        for (name, section, body) in skills {
            db.execute("INSERT INTO skills VALUES (?,?,?)", [name, section, body])?;
        }
        question = text;
        &question
    } else if mode == "learning" {
        db.execute("INSERT INTO _config VALUES ('skill_discovery',0)", [])?;
        let (text, skills): (String, Vec<(String, String)>) = deser_json::from_str(prompt)?;
        for (name, body) in skills {
            db.execute("INSERT INTO skills VALUES (?,'python',?)", [name, body])?;
        }
        question = text;
        &question
    } else {
        prompt
    };
    let turn = runtime::start(&mut db, "trial", prompt, &permissions)?;
    let answer = runtime::run(&mut db, "trial", turn)?;
    println!(
        "{}",
        deser_json::to_string(&(turn, answer, started.elapsed().as_secs_f64()))?
    );
    Ok(())
}
