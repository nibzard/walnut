mod approval;
mod artifact;
#[cfg(feature = "benchmark")]
mod benchmark;
mod chat;
mod decisions;
mod local;
mod migration;
mod model;
mod outbox;
mod owner;
mod peers;
mod permission;
mod recovery;
mod replay;
mod retry;
mod run;
mod runtime;
mod sandbox;
mod schedule;
mod script;
mod sources;
mod store;
mod suspension;
mod team;
mod terminal;
mod tls;
mod tools;
mod undo;
use deser::{Deserialize, Serialize};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{env, error::Error, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn sha256(data: impl AsRef<[u8]>) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

#[derive(Deserialize)]
#[deser(deny_unknown_fields)]
struct Request {
    key: String,
    fact: String,
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    id: i64,
    inserted: bool,
}

enum Decision {
    Apply,
    Replay(Receipt),
    Conflict,
}

fn decide(fact: &str, prior: Option<(String, Receipt)>) -> Decision {
    match prior {
        None => Decision::Apply,
        Some((saved, receipt)) if saved == fact => Decision::Replay(receipt),
        Some(_) => Decision::Conflict,
    }
}

fn remember(db: &mut Connection, req: Request) -> Result<Receipt> {
    if req.key.trim().is_empty() || req.fact.trim().is_empty() {
        return Err("key and fact must be nonempty".into());
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.prepare("SELECT id, fact FROM walnut_memory")?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS _rs_memory (
        key TEXT PRIMARY KEY, fact TEXT NOT NULL, result TEXT NOT NULL
    ) STRICT;",
    )?;
    let prior = tx
        .query_row(
            "SELECT fact, result FROM _rs_memory WHERE key = ?",
            [&req.key],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    let saved = match prior {
        Some((fact, json)) => Some((fact, deser_json::from_str(&json)?)),
        None => None,
    };
    match decide(&req.fact, saved) {
        Decision::Conflict => Err("key already used for a different fact".into()),
        Decision::Replay(receipt) => Ok(receipt),
        Decision::Apply => {
            let inserted = tx.execute(
                "INSERT INTO walnut_memory(fact) VALUES (?)
                ON CONFLICT(fact) DO NOTHING",
                [&req.fact],
            )? == 1;
            let id = tx.query_row(
                "SELECT id FROM walnut_memory WHERE fact = ?",
                [&req.fact],
                |r| r.get(0),
            )?;
            let receipt = Receipt { id, inserted };
            if tx.execute(
                "INSERT INTO _rs_memory(key, fact, result) VALUES (?, ?, ?)",
                params![req.key, req.fact, deser_json::to_string(&receipt)?],
            )? != 1
            {
                return Err("missing journal result".into());
            }
            tx.commit()?;
            Ok(receipt)
        }
    }
}

fn main() {
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    if let Err(e) = dispatch() {
        eprintln!("Walnut · {e}");
        std::process::exit(1);
    }
}

fn dispatch() -> Result<()> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    #[cfg(feature = "benchmark")]
    if let [cmd, mode, prompt] = args.as_slice()
        && cmd == "--benchmark"
    {
        return benchmark::run(mode, prompt);
    }
    if args == ["--monty-resume"] || args == ["--monty-child"] {
        return script::child(args[0] == "--monty-resume");
    }
    let mut grants = Vec::new();
    while args.first().is_some_and(|s| {
        matches!(
            s.as_str(),
            "--allow-local" | "--allow-delivery" | "--allow-destructive" | "--review" | "--yolo"
        )
    }) {
        match args.remove(0).as_str() {
            "--review" => grants.extend(["local".to_string(), "review".to_string()]),
            "--yolo" => grants.extend(["local".to_string(), "yolo".to_string()]),
            flag => grants.push(flag[8..].to_string()),
        }
    }
    grants.sort();
    grants.dedup();
    let has = |g: &str| grants.iter().any(|s| s == g);
    let cmd = args.first().map(String::as_str);
    if has("yolo") && has("review") {
        return Err("choose either --review or --yolo".into());
    }
    if has("yolo") && matches!(cmd, Some("worker" | "tick" | "resume")) {
        return Err("--yolo applies only to new requests".into());
    }
    if has("review")
        && (!matches!(args.as_slice(), [] | [_])
            || !matches!(cmd, None | Some("--new" | "-c"))
            || !std::io::IsTerminal::is_terminal(&std::io::stdin())
            || !std::io::IsTerminal::is_terminal(&std::io::stdout()))
    {
        return Err("--review requires interactive chat without a prompt".into());
    }
    if matches!(cmd, Some("-h" | "--help")) {
        terminal::help_page();
        return Ok(());
    }
    local::configure(&grants, None);
    if args.is_empty() {
        return chat::chat(&args, &grants);
    }
    if matches!(args[0].as_str(), "run" | "--json" | "--non-interactive") {
        let mut opts = Vec::new();
        opts.extend(grants.iter().map(|g| match g.as_str() {
            "yolo" => "--yolo".to_string(),
            _ => format!("--allow-{g}"),
        }));
        opts.extend_from_slice(&args[1..]);
        return run::command(&opts);
    }
    if args == ["deliver"] {
        let (db, _) = store::open()?;
        println!("sent {}", outbox::deliver(&db)?);
        return Ok(());
    }
    if args == ["resume"] {
        return runtime::resume();
    }
    if let [cmd, path, json] = args.as_slice()
        && cmd == "remember"
        && json.trim_start().starts_with('{')
    {
        return remember_in(path, json);
    }
    match args[0].as_str() {
        "sql" | "config" | "sessions" | "log" | "usage" | "backup" | "undo" | "secret"
        | "resume" => owner::run(&args[0], &args[1..]),
        "schedule" | "schedules" | "cancel-schedule" | "worker" | "tick" => {
            schedule::command(&args[0], &args[1..], &grants)
        }
        "deliver" => Err("usage: walnut deliver".into()),
        "import" | "artifacts" | "export" => artifact::command(&args[0], &args[1..]),
        "team" => team::command(&args[1..]),
        flag if flag.starts_with('-') && !matches!(flag, "--new" | "-c") => {
            Err("unknown option".into())
        }
        _ => chat::chat(&args, &grants),
    }
}

fn remember_in(path: &str, json: &str) -> Result<()> {
    let req = deser_json::from_str(json)?;
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(Duration::from_secs(30))?;
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL; PRAGMA trusted_schema=OFF;",
    )?;
    println!("{}", deser_json::to_string(&remember(&mut db, req)?)?);
    Ok(())
}
