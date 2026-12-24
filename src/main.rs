mod approval;
mod artifact;
#[cfg(feature = "benchmark")]
mod benchmark;
mod chat;
mod decisions;
mod direct;
mod local;
mod mcp;
mod model;
mod outbox;
mod owner;
mod peers;
mod permission;
mod provider;
mod recovery;
mod replay;
mod retry;
mod run;
mod runtime;
mod sandbox;
mod schedule;
mod sources;
mod store;
mod syntax;
mod team;
mod terminal;
mod tls;
mod tools;
mod undo;
mod wasm;
mod wasm_policy;
mod workspace;
use std::{env, error::Error};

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

fn main() {
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    if let Err(e) = dispatch() {
        eprintln!("Walnut · {e}");
        std::process::exit(1);
    }
}

fn permission(flag: &str, grants: &mut Vec<String>) -> bool {
    match flag {
        "--allow-destructive" | "--allow-delivery" | "--allow-local" => {
            grants.push(flag[8..].into())
        }
        "--yolo" => grants.extend(["local".into(), "yolo".into()]),
        _ => return false,
    }
    true
}

fn dispatch() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    #[cfg(feature = "benchmark")]
    if let [cmd, mode, prompt] = args.as_slice()
        && cmd == "--benchmark"
    {
        return benchmark::run(mode, prompt);
    }
    let mut grants = Vec::new();
    let mut args = args.as_slice();
    while let Some((flag, rest)) = args.split_first() {
        if flag == "--db" || flag.starts_with("--db=") {
            let path = if flag == "--db" {
                let (value, tail) = rest
                    .split_first()
                    .filter(|(v, _)| !v.starts_with('-'))
                    .ok_or("--db requires a path")?;
                args = tail;
                value.as_str()
            } else {
                args = rest;
                &flag[5..]
            };
            store::select(path)?;
            continue;
        }
        if flag == "--review" {
            grants.extend(["local".to_owned(), "review".to_owned()]);
        } else if !permission(flag, &mut grants) {
            break;
        }
        args = rest;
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
        && (!matches!(args, [] | [_])
            || !matches!(cmd, None | Some("--new" | "-c"))
            || !crate::workspace::interactive())
    {
        return Err("--review requires interactive chat without a prompt".into());
    }
    if matches!(cmd, Some("-h" | "--help" | "--help-all")) {
        terminal::help_page(cmd == Some("--help-all"));
        return Ok(());
    }
    if matches!(cmd, Some("--version")) {
        println!("walnut {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if matches!(cmd, Some("run" | "--json" | "--non-interactive")) {
        return run::command(&args[1..], grants);
    }
    local::configure(&grants, None);
    if args.is_empty() {
        return chat::chat(args, &grants);
    }
    if args == ["deliver"] {
        let db = store::open()?;
        println!("sent {}", outbox::deliver(&db)?);
        return Ok(());
    }
    if args == ["resume"] {
        return runtime::resume();
    }
    match args[0].as_str() {
        "show" | "sql" | "config" | "sessions" | "log" | "usage" | "undo" | "secret" | "resume" => {
            owner::run(&args[0], &args[1..])
        }
        "info" | "backup" | "backups" | "restore" | "--fresh" => {
            workspace::command(&args[0], &args[1..], &grants)
        }
        "schedule" | "schedules" | "cancel-schedule" | "worker" | "tick" => {
            schedule::command(&args[0], &args[1..], &grants)
        }
        "deliver" => Err("usage: walnut deliver".into()),
        "import" | "artifacts" | "export" => artifact::command(&args[0], &args[1..]),
        "fs" | "wasm" => {
            if let Some(text) = wasm::cli::help(&args[0], &args[1..]) {
                println!("{text}");
                return Ok(());
            }
            let mut db = store::open()?;
            wasm::cli::command(&mut db, &args[0], &args[1..])
        }
        "team" => team::command(&args[1..]),
        "mcp" => mcp::command(&args[1..]),
        "provider" => provider::command(&args[1..]),
        flag if flag.starts_with('-') && !matches!(flag, "--new" | "-c") => {
            Err(format!("unknown option {flag:?}. Run walnut --help-all").into())
        }
        _ => chat::chat(args, &grants),
    }
}
