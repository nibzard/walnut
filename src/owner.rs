use crate::{Result, store};
use rusqlite::{Connection, TransactionBehavior};
use std::{
    io::{self, IsTerminal},
    path::Path,
};

pub fn rows(
    db: &Connection,
    sql: &str,
    values: impl rusqlite::Params,
    headers: &str,
) -> Result<()> {
    let (names, data) = crate::terminal::query(db, sql, values)?;
    let headers: Vec<&str> = if !headers.is_empty() {
        headers.split('\t').collect()
    } else if !names.is_empty() && io::stdout().is_terminal() {
        names.iter().map(String::as_str).collect()
    } else {
        Vec::new()
    };
    crate::terminal::rows(&data, &headers);
    Ok(())
}

fn config(db: &Connection, mut seeds: store::Seeds, args: &[String]) -> Result<()> {
    let key = args.first();
    if key.is_some_and(|s| matches!(s.as_str(), "reflect" | "learn_after")) {
        return Err("automatic reflection has been removed".into());
    }
    if let [k, v] = args {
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
                Some(n) if n >= 0.0 => v.trim().to_string(),
                _ => return Err(format!("{k} must be a nonnegative number within range").into()),
            }
        } else {
            v.clone()
        };
        db.execute("INSERT OR REPLACE INTO _config VALUES(?,?)", [k, &value])?;
    }
    let mut stmt=db.prepare("SELECT k,CAST(v AS TEXT) FROM _config WHERE k NOT IN ('reflect','learn_after') ORDER BY rowid")?;
    let mut settings = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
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
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let turn: Option<i64> = tx.query_row(
        "SELECT coalesce(?,max(turn)) FROM _undo",
        [requested],
        |r| r.get(0),
    )?;
    let statements = tx
        .prepare("SELECT sql FROM _undo WHERE turn=? ORDER BY id DESC")?
        .query_map([turn], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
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
        "log" if args.len()<=1=>transcript(&db,args.first())?,
        "sql" if !args.is_empty()=>{
            db.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, true)?;
            rows(&db,&args.join(" "),[],"")?
        },
        "sessions" if args.is_empty()=>rows(&db,"SELECT session,count(*),substr(replace(json_extract(body,'$'),char(10),' '),1,64)
        FROM _log WHERE kind='user' AND session NOT GLOB 'scheduled-*' AND session NOT GLOB 'agent-*'
        GROUP BY session ORDER BY max(id) DESC LIMIT 12",[],"Session\tTurns\tLast message")?,
        "usage" if args.len()<=1=>rows(&db,"SELECT kind,model,count(*),sum(tok_in),sum(cached),sum(tok_in-cached),
        coalesce(round(100.0*sum(cached)/nullif(sum(tok_in),0),1),0),sum(tok_out),round(sum(secs),2)
        FROM _usage WHERE (?1 IS NULL OR session=?1) GROUP BY kind,model ORDER BY kind,model",[args.first()],"kind\tmodel\tcalls\tinput\tcached\tuncached\tcache_pct\toutput\tseconds")?,
        "backup" if args.len()==1=>{
            let path=Path::new(&args[0]);
            let snapshot=tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
            db.backup("main",snapshot.path(),None::<fn(rusqlite::backup::Progress)>)?;
            snapshot.persist_noclobber(path).map_err(|e| e.error)?;
        }
        "config" if args.len()<=2=>config(&db,seeds,args)?,
        "undo" if args.len()<=1=>match undo(&mut db,args.first().map(|s|s.parse()).transpose()?)? {
            (Some(id),n) if n>0=>println!("undid turn {id}: {n} changes"),
            _=>println!("nothing to undo"),
        },
        "secret" if args.len()==2=>{
            let mut value=String::new();
            io::stdin().read_line(&mut value)?;
            db.execute("INSERT OR REPLACE INTO _secrets VALUES(?,?,?)",[args[0].as_str(),value.trim(),&args[1]])?;
            println!("stored {} for {}",args[0],args[1]);
        }
        _=>return Err("unknown command or invalid arguments".into())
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
                let output: String =
                    db.query_row("SELECT json_extract(?,'$.output')", [body], |r| r.get(0))?;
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
                let text: String = db.query_row(
                    "SELECT coalesce(nullif(?1->>'effort',''),substr(?1->>'text',1,200),'')",
                    [body],
                    |r| r.get(0),
                )?;
                println!("  ({kind}: {text})");
            }
        }
    }
    Ok(())
}
