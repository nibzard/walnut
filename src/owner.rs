use crate::store::Query;
use crate::terminal::Output;
use crate::{Result, store};
use rusqlite::Connection;
use std::{io, path::Path};

pub const SESSIONS: &str = "SELECT session AS Session,count(*) AS Turns,substr(replace(json_extract(body,'$'),char(10),' '),1,64) AS [Last message]
        FROM _log WHERE kind='user' AND session NOT GLOB 'scheduled-*' AND session NOT GLOB 'agent-*'
        GROUP BY session ORDER BY max(id) DESC LIMIT 12";

fn config(db: &Connection, mut seeds: store::Seeds, args: &[String]) -> Result<()> {
    let key = args.first();
    if key.is_some_and(|s| matches!(s.as_str(), "reflect" | "learn_after")) {
        return Err("automatic reflection has been removed".into());
    }
    if let [k, v] = args {
        if !seeds.defaults.iter().any(|(name, _, _)| name == k) {
            let known: Vec<&str> = seeds.defaults.iter().map(|(n, _, _)| n.as_str()).collect();
            return Err(format!("unknown setting {k}; use one of {}", known.join(", ")).into());
        }
        let value = if seeds
            .defaults
            .iter()
            .any(|(name, _, numeric)| name == k && *numeric)
        {
            let number = if k == "sql_timeout" {
                v.parse::<f64>().ok().filter(|n| {
                    std::time::Duration::try_from_secs_f64(*n)
                        .ok()
                        .and_then(|d| std::time::Instant::now().checked_add(d))
                        .is_some()
                })
            } else if matches!(k.as_str(), "max_rows" | "max_chars") {
                v.parse::<u32>().ok().map(f64::from)
            } else {
                v.parse::<i64>().ok().map(|n| n as f64)
            };
            match number {
                Some(n) if k == "lease" && n < 10.0 => {
                    return Err("lease must be at least 10 seconds".into());
                }
                Some(n) if n >= 0.0 => v.trim().to_string(),
                _ => return Err(format!("{k} must be a nonnegative number within range").into()),
            }
        } else {
            v.clone()
        };
        db.execute("INSERT OR REPLACE INTO _config VALUES(?,?)", [k, &value])?;
    }
    let mut settings = db.tuples::<(String, String)>("SELECT k,CAST(v AS TEXT) FROM _config WHERE k NOT IN ('reflect','learn_after') ORDER BY rowid",[])?;
    for (name, default, _) in seeds.defaults.drain(..) {
        let value = settings
            .iter()
            .position(|(k, _)| k == &name)
            .map(|i| settings.remove(i).1)
            .unwrap_or_else(|| default.clone());
        if key.is_none_or(|k| k == &name) {
            println!(
                "{name} = {value}{}",
                if value == default { "" } else { "  (set)" }
            )
        }
    }
    for (name, value) in settings {
        if key.is_none_or(|k| k == &name) {
            println!("{name} = {value}  (set)")
        }
    }
    Ok(())
}

pub fn undo(db: &mut Connection, requested: Option<i64>) -> Result<(Option<i64>, usize)> {
    let tx = db.immediate()?;
    let turn: Option<i64> = tx.scalar("SELECT coalesce(?,max(turn)) FROM _undo", [requested])?;
    let statements = tx.column::<String>(
        "SELECT sql FROM _undo WHERE turn=? ORDER BY id DESC",
        [turn],
    )?;
    for sql in &statements {
        tx.execute(sql, [])?;
    }
    tx.execute("DELETE FROM _undo WHERE turn=?", [turn])?;
    tx.commit()?;
    Ok((turn, statements.len()))
}

pub fn run(cmd: &str, args: &[String]) -> Result<()> {
    let (mut db, seeds) = store::open()?;
    match cmd {
        "log" if args.len() <= 1 => transcript(&db, args.first())?,
        "sql" if !args.is_empty() => {
            db.set_db_config(
                rusqlite::config::DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER,
                true,
            )?;
            Output::Raw.show(&db, &args.join(" "), [])?
        }
        "sessions" if args.is_empty() => Output::Table.show(&db, SESSIONS, [])?,
        "usage" if args.len() <= 1 => Output::Table.show(
            &db,
            "SELECT kind AS kind,model AS model,count(*) AS calls,sum(tok_in) AS input,sum(cached) AS cached,sum(tok_in-cached) AS uncached,
        coalesce(round(100.0*sum(cached)/nullif(sum(tok_in),0),1),0) AS cache_pct,sum(tok_out) AS output,round(sum(secs),2) AS seconds
        FROM _usage WHERE (?1 IS NULL OR session=?1) GROUP BY kind,model ORDER BY kind,model",
            [args.first()],
        )?,
        "backup" if args.len() == 1 => {
            let path = Path::new(&args[0]);
            let snapshot =
                tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
            db.backup(
                "main",
                snapshot.path(),
                None::<fn(rusqlite::backup::Progress)>,
            )?;
            snapshot.persist_noclobber(path).map_err(|e| e.error)?;
        }
        "config" if args.len() <= 2 => config(&db, seeds, args)?,
        "undo" if args.len() <= 1 => {
            match undo(&mut db, args.first().map(|s| s.parse()).transpose()?)? {
                (Some(id), n) if n > 0 => println!("undid turn {id}: {n} changes"),
                _ => println!("nothing to undo"),
            }
        }
        "secret" if args.len() == 2 => {
            let mut value = String::new();
            io::stdin().read_line(&mut value)?;
            db.execute(
                "INSERT OR REPLACE INTO _secrets VALUES(?,?,?)",
                [args[0].as_str(), value.trim(), &args[1]],
            )?;
            println!("stored {} for {}", args[0], args[1]);
        }
        _ => return Err("unknown command or invalid arguments".into()),
    }
    Ok(())
}

fn transcript(db: &Connection, session: Option<&String>) -> Result<()> {
    let mut stmt = db.prepare(
        "SELECT turn,kind,body FROM _log
        WHERE session=coalesce(?,(SELECT session FROM _log WHERE kind='user'
        AND session NOT GLOB 'agent-*' AND session NOT GLOB 'scheduled-*' ORDER BY id DESC LIMIT 1))
        AND kind IN ('user','reflect','model','result','route','summary') ORDER BY id",
    )?;
    let mut rows = stmt.query([session])?;
    while let Some(row) = rows.next()? {
        let turn: i64 = row.get(0)?;
        let kind: String = row.get(1)?;
        let body: String = row.get(2)?;
        match kind.as_str() {
            "user" | "reflect" => {
                println!("\n[{turn}] › {}", deser_json::from_str::<String>(&body)?)
            }
            "model" => {
                let mut messages=db.prepare("SELECT CASE item.value->>'type'
                WHEN 'message' THEN coalesce((SELECT group_concat(value->>'text','') FROM json_each(item.value,'$.content')),'')
                WHEN 'function_call' THEN '  ' || coalesce(item.value->>'name','sql') ||
                  coalesce(': ' || coalesce(json_extract(item.value->>'arguments','$.code'),json_extract(item.value->>'arguments','$.query')),'')
                END FROM json_each(?) item ORDER BY item.key")?;
                for msg in messages.query_map([body], |r| r.get::<_, Option<String>>(0))? {
                    if let Some(line) = msg? {
                        println!("{line}")
                    }
                }
            }
            "result" => {
                let output: String = db.scalar("SELECT json_extract(?,'$.output')", [body])?;
                let mut chars = output.chars();
                let excerpt = chars
                    .by_ref()
                    .take(300)
                    .collect::<String>()
                    .replace('\n', "\n    ");
                println!(
                    "    {excerpt}{}",
                    if chars.next().is_some() { "…" } else { "" }
                );
            }
            _ => {
                let text: String = db.scalar(
                    "SELECT coalesce(nullif(?1->>'effort',''),substr(?1->>'text',1,200),'')",
                    [body],
                )?;
                println!("  ({kind}: {text})");
            }
        }
    }
    Ok(())
}
