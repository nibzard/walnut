use crate::store::{CHAT_USER, Query};
use crate::terminal::Output;
use crate::{Result, local, store};
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashSet;
use std::io;
use std::sync::{Arc, Mutex};

pub static SESSIONS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!("SELECT session AS Session,count(*) AS Turns,substr(replace(json_extract(body,'$'),char(10),' '),1,64) AS [Last message]
        FROM _log WHERE {CHAT_USER}
        GROUP BY session ORDER BY max(id) DESC LIMIT 12")
});

fn config(db: &Connection, args: &[String]) -> Result<()> {
    let defaults = store::defaults()?;
    let key = args.first();
    let unknown = |k: &str| {
        let known: Vec<&str> = defaults.iter().map(|(n, _, _)| n.as_str()).collect();
        format!("unknown setting {k}; use one of {}", known.join(", "))
    };
    if let [k, v] = args {
        let (_, _, numeric) = defaults
            .iter()
            .find(|(name, _, _)| name == k)
            .ok_or_else(|| unknown(k))?;
        if k == "search_args" && !v.is_empty() && !store::is_json_object(db, v).unwrap_or(false) {
            return Err("search_args must be a JSON object".into());
        }
        let value = if *numeric {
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
                Some(n) if k == "context_mode" && n > 2.0 => {
                    return Err("context_mode must be 0, 1 or 2".into());
                }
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
    let mut settings =
        db.tuples::<(String, String)>("SELECT k,CAST(v AS TEXT) FROM _config ORDER BY rowid", [])?;
    if let Some(k) = key.filter(|k| {
        !defaults.iter().any(|(name, _, _)| name == *k)
            && !settings.iter().any(|(name, _)| name == *k)
    }) {
        return Err(unknown(k).into());
    }
    for (name, default, _) in defaults {
        let value = settings
            .iter()
            .position(|(k, _)| k == name)
            .map(|i| settings.remove(i).1)
            .unwrap_or_else(|| default.clone());
        if key.is_none_or(|k| k == name) {
            println!(
                "{name} = {value}{}",
                if &value == default { "" } else { "  (set)" }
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

fn target(sql: &str) -> Option<(String, i64)> {
    let (rest, insert) = if let Some(r) = sql.strip_prefix("INSERT INTO \"") {
        (r, true)
    } else {
        let r = sql
            .strip_prefix("DELETE FROM \"")
            .or_else(|| sql.strip_prefix("UPDATE \""))?;
        (r, false)
    };
    let mut table = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next()? {
            '"' if chars.as_str().starts_with('"') => {
                table.push('"');
                chars.next();
            }
            '"' => break,
            c => table.push(c),
        }
    }
    let row = if insert {
        let (_, values) = chars.as_str().split_once(" VALUES (")?;
        values.split_once(',')?.0.trim().parse().ok()?
    } else {
        chars.as_str().rsplit_once(" = ")?.1.trim().parse().ok()?
    };
    Some((table.to_lowercase(), row))
}

fn conflict(path: &str, mine: &[String], later: &[(i64, String)]) -> Result<Option<(i64, String)>> {
    use rusqlite::hooks::{AuthAction::*, AuthContext, Authorization};
    let mut db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let seen = Arc::new(Mutex::new(HashSet::new()));
    let sink = seen.clone();
    db.authorizer(Some(move |ctx: AuthContext<'_>| {
        if let Insert { table_name }
        | Update { table_name, .. }
        | Delete { table_name }
        | CreateTable { table_name }
        | DropTable { table_name }
        | AlterTable { table_name, .. }
        | CreateIndex { table_name, .. }
        | DropIndex { table_name, .. } = ctx.action
            && !table_name.starts_with("sqlite_")
        {
            sink.lock().unwrap().insert(table_name.to_lowercase());
        }
        Authorization::Allow
    }))?;
    let touched = |sql: &str| {
        seen.lock().unwrap().clear();
        let _ = db.prepare(sql);
        let row = target(sql);
        std::mem::take(&mut *seen.lock().unwrap())
            .into_iter()
            .map(|t| {
                let id = row.as_ref().filter(|(r, _)| *r == t).map(|(_, id)| *id);
                (t, id)
            })
            .collect::<Vec<_>>()
    };
    let mine: Vec<_> = mine.iter().flat_map(|sql| touched(sql)).collect();
    for (other, sql) in later {
        if let Some((table, _)) = touched(sql).iter().find(|(t, r)| {
            mine.iter()
                .any(|(m, mr)| m == t && (r.is_none() || mr.is_none() || r == mr))
        }) {
            return Ok(Some((*other, table.clone())));
        }
    }
    Ok(None)
}

type Left = Vec<String>;

fn generic(error: &rusqlite::Error) -> Option<String> {
    match error {
        rusqlite::Error::SqliteFailure(e, _) if e.code == rusqlite::ErrorCode::Unknown => {
            Some(error.to_string())
        }
        rusqlite::Error::SqlInputError { error, msg, .. }
            if error.code == rusqlite::ErrorCode::Unknown =>
        {
            Some(msg.clone())
        }
        _ => None,
    }
}

pub fn remaining(turn: Option<i64>, left: &Left) -> Option<String> {
    (!left.is_empty()).then(|| {
        let many = left.len() > 1;
        format!(
            "{} change{} of turn {} cannot run. {} in the journal. Restore what {}, or delete {} from _undo. Then run undo again. First error: {}",
            left.len(),
            if many { "s" } else { "" },
            turn.unwrap_or_default(),
            if many { "They stay" } else { "It stays" },
            if many { "they need" } else { "it needs" },
            if many { "their rows" } else { "its row" },
            left[0]
        )
    })
}

pub fn undo(db: &mut Connection, requested: Option<i64>) -> Result<(Option<i64>, usize, Left)> {
    let tx = db.immediate()?;
    let turn: Option<i64> = tx.scalar("SELECT coalesce(?,max(turn)) FROM _undo", [requested])?;
    let rows = tx.tuples::<(i64, String)>(
        "SELECT id,sql FROM _undo WHERE turn=? ORDER BY id DESC",
        [turn],
    )?;
    let statements: Vec<String> = rows.iter().map(|(_, sql)| sql.clone()).collect();
    let later = tx.tuples::<(i64, String)>(
        "SELECT turn,sql FROM _undo WHERE turn<>?1 AND id>(SELECT min(id) FROM _undo WHERE turn=?1) ORDER BY id",
        [turn],
    )?;
    tx.execute_batch("PRAGMA defer_foreign_keys=ON")?;
    if !later.is_empty() {
        let path = tx.path().unwrap_or_default();
        if let Some((other, table)) = conflict(path, &statements, &later)? {
            return Err(format!(
                "turn {other} changed {table} after turn {}. Undo turn {other} first.",
                turn.unwrap_or_default()
            )
            .into());
        }
    }
    let newer = tx
        .tuple::<(i64, String)>(
            "SELECT l.turn,l.file FROM _local_edits l JOIN _local_edits m ON l.root=m.root AND l.file=m.file AND l.id>m.id
             WHERE m.turn=?1 AND l.turn<>?1 ORDER BY l.id DESC LIMIT 1",
            [turn],
        )
        .optional()?;
    if let Some((other, file)) = newer {
        return Err(format!(
            "turn {other} changed {file} after turn {}. Undo turn {other} first.",
            turn.unwrap_or_default()
        )
        .into());
    }
    let mut blobs = Vec::new();
    let mut edits = Vec::new();
    let mut done = 0usize;
    let mut left = Vec::new();
    for (id, sql) in &rows {
        match target(sql) {
            Some((table, row)) if table == "fs_blobs" && sql.starts_with("DELETE") => blobs.push(row),
            Some((table, row)) if table == "_local_edits" => edits.push((*id, row, sql)),
            Some((table, row))
                if table == "outbox"
                    && sql.starts_with("DELETE")
                    && tx.scalar::<bool>(
                        "SELECT EXISTS(SELECT 1 FROM outbox WHERE rowid=? AND NOT (status='pending' AND attempts=0 AND claim IS NULL))",
                        [row],
                    )? =>
            {
                return Err(format!(
                    "outbox row {row} was already claimed or sent; undo cannot withdraw it"
                )
                .into());
            }
            _ => match tx.execute(sql, []) {
                Ok(_) => done += 1,
                Err(e) => match generic(&e) {
                    Some(message) => left.push((*id, message)),
                    None => return Err(e.into()),
                },
            },
        }
    }
    for row in blobs {
        tx.execute(
            "DELETE FROM fs_blobs WHERE rowid=?1 AND NOT EXISTS(SELECT 1 FROM fs_entries WHERE blob_sha256=fs_blobs.sha256)",
            [row],
        )?;
        done += 1;
    }
    for (id, row, sql) in edits {
        match local::revert(&tx, row) {
            Ok(()) => {
                tx.execute(sql, [])?;
                done += 1;
            }
            Err(e) => left.push((id, e.to_string())),
        }
    }
    if left.is_empty() {
        tx.execute("DELETE FROM _undo WHERE turn=?", [turn])?;
    } else {
        let ids: Vec<i64> = left.iter().map(|(id, _)| *id).collect();
        tx.execute(
            "DELETE FROM _undo WHERE turn=?1 AND id NOT IN (SELECT value FROM json_each(?2))",
            rusqlite::params![turn, deser_json::to_string(&ids)?],
        )?;
    }
    tx.commit()?;
    Ok((turn, done, left.into_iter().map(|(_, e)| e).collect()))
}

pub fn show_turn(db: &Connection, value: &str, session: Option<&str>) -> Result<()> {
    let turn = value
        .parse::<i64>()
        .map_err(|_| "use show TURN with a numeric turn ID")?;
    Output::Report.show(
        db,
        include_str!("../sql/show.sql"),
        rusqlite::params![turn, session],
    )
}

pub fn run(cmd: &str, args: &[String]) -> Result<()> {
    let mut db = store::open()?;
    match cmd {
        "show" if args.len()==1 => show_turn(&db,&args[0],None)?,
        "log" if args.len() <= 1 => transcript(&db, args.first())?,
        "sql" if !args.is_empty() => {
            db.set_db_config(
                rusqlite::config::DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER,
                true,
            )?;
            Output::Raw.show(&db, &args.join(" "), [])?
        }
        "sessions" if args.is_empty() => Output::Table.show(&db, &SESSIONS, [])?,
        "usage" if args.len() <= 1 => Output::Table.show(
            &db,
            "SELECT kind AS kind,model AS model,count(*) AS calls,sum(tok_in) AS input,sum(cached) AS cached,sum(tok_in-cached) AS uncached,
        coalesce(round(100.0*sum(cached)/nullif(sum(tok_in),0),1),0) AS cache_pct,sum(tok_out) AS output,round(sum(secs),2) AS seconds
        FROM _usage WHERE (?1 IS NULL OR session=?1) GROUP BY kind,model ORDER BY kind,model",
            [args.first()],
        )?,
        "config" if args.len() <= 2 => config(&db, args)?,
        "undo" if args.len() <= 1 => {
            let requested = args.first().map(|s| s.parse()).transpose()?;
            let (turn, n, left) = undo(&mut db, requested)?;
            if let Some(id) = turn.filter(|_| n > 0) {
                println!("undid turn {id}: {n} changes");
            }
            if let Some(note) = remaining(turn, &left) {
                return Err(note.into());
            }
            if n == 0 {
                println!("nothing to undo");
            }
        }
        "secret" if args.len() == 2 => {
            let mut value = String::new();
            io::stdin().read_line(&mut value)?;
            store::private(&store::location()?)?;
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
    for (turn, kind, body) in db.tuples::<(i64, String, String)>(
        &format!("SELECT turn,kind,body FROM _log
        WHERE session=coalesce(?,(SELECT session FROM _log WHERE {CHAT_USER} ORDER BY id DESC LIMIT 1))
        AND kind IN ('user','model','direct','result','route','summary') ORDER BY id"),
        [session],
    )? {
        match kind.as_str() {
            "user" => println!("\n[{turn}] › {}", deser_json::from_str::<String>(&body)?),
            "model" | "direct" => {
                for line in db
                    .column::<Option<String>>(
                        "SELECT CASE item.value->>'type'
                        WHEN 'message' THEN coalesce((SELECT group_concat(value->>'text','') FROM json_each(item.value,'$.content')),'')
                        WHEN 'function_call' THEN '  ' || coalesce(item.value->>'name','exec') ||
                          coalesce(': ' || json_extract(item.value->>'arguments','$.code'),'')
                        END FROM json_each(?) item ORDER BY item.key",
                        [body],
                    )?
                    .into_iter()
                    .flatten()
                {
                    println!("{line}")
                }
            }
            "result" => {
                let output: String = db.scalar("SELECT json_extract(?,'$.output')", [body])?;
                let clipped = local::clip(&output, 300);
                println!(
                    "    {}{}",
                    clipped.replace('\n', "\n    "),
                    if clipped.len() < output.len() { "…" } else { "" }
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
