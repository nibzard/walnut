mod artifact;
mod chat;
mod decisions;
mod direct;
mod local;
mod mcp;
mod model;
mod outbox;
mod owner;
mod provider;
mod questions;
mod replay;
mod routine;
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

const WHATS_NEW: &str = concat!(
    "Walnut ",
    env!("CARGO_PKG_VERSION"),
    " · What’s new\n\n",
    include_str!("whats-new.txt")
);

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

fn help(words: &[&str]) {
    let usage = match words[0] {
        "export" => {
            terminal::help("export");
            println!(
                "walnut export PATH --template skill:NAME [soul]\nwalnut export PATH --share skill:NAME [file:ID] [schedule:ID] [soul]"
            );
            return;
        }
        "routine" => routine::USAGE,
        "run" => run::USAGE,
        "schedule" => schedule::USAGE,
        "team" => team::HELP,
        "mcp" => mcp::USAGE,
        "provider" => provider::USAGE,
        "fs" => wasm::cli::FS_USAGE,
        "wasm" => wasm::cli::usage(words[1]),
        name => return terminal::help(name),
    };
    println!("{usage}");
}

fn dispatch() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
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
    if has("yolo") && matches!(cmd, Some("worker" | "resume")) {
        return Err("--yolo applies only to new requests".into());
    }
    if has("review")
        && (!matches!(args, [] | [_])
            || !matches!(cmd, None | Some("--new" | "-c"))
            || !crate::workspace::interactive())
    {
        return Err("--review requires interactive chat without a prompt".into());
    }
    let words: Vec<_> = args
        .iter()
        .map(String::as_str)
        .take_while(|a| *a != "--")
        .collect();
    if words.contains(&"-h")
        || words.contains(&"--help")
        || matches!(
            words.as_slice(),
            ["--help-all", ..] | ["fs" | "mcp" | "provider" | "team" | "wasm", "help", ..]
        )
    {
        help(&words);
        return Ok(());
    }
    if args == ["--whats-new"] {
        print!("{WHATS_NEW}");
        return Ok(());
    }
    if matches!(cmd, Some("--version")) {
        println!("walnut {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if matches!(cmd, Some("run")) {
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
    if let [cmd, path, profile, items @ ..] = args
        && cmd == "export"
        && matches!(profile.as_str(), "--share" | "--template")
    {
        return workspace::portable(path, profile, items);
    }
    match args[0].as_str() {
        "questions" => questions::list(&store::open()?),
        "answer" if args.len() >= 3 => {
            questions::answer(&mut store::open()?, &args[1], &args[2..].join(" "))
        }
        "answer" => Err("use walnut answer ID TEXT".into()),
        "show" | "sql" | "config" | "sessions" | "log" | "usage" | "undo" | "secret" | "resume" => {
            owner::run(&args[0], &args[1..])
        }
        "info" | "backup" | "backups" | "restore" | "--fresh" => {
            workspace::command(&args[0], &args[1..], &grants)
        }
        "routine" => routine::command(
            &mut store::open()?,
            &args[1..].iter().map(String::as_str).collect::<Vec<_>>(),
        ),
        "schedule" | "worker" => schedule::command(&args[0], &args[1..], &grants),
        "deliver" => Err("usage: walnut deliver".into()),
        "import" | "artifacts" | "export" => artifact::command(&args[0], &args[1..]),
        "fs" | "wasm" => {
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
