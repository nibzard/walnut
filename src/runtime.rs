use crate::{
    Result,
    sandbox::{self, Policy},
    store,
};
use rusqlite::{Connection, OptionalExtension, params};

const OPEN: &str = "SELECT session,max(turn) FROM _log WHERE turn>0 GROUP BY session HAVING max(CASE WHEN kind='end' THEN turn END) IS NOT max(turn)";

enum Next {
    Continue,
    Respond,
    Route,
    Review(String),
    Lua(String, String),
    Done(String),
    Paused,
}

pub fn log(db: &Connection, session: &str, turn: i64, kind: &str, json: &str) -> Result<i64> {
    if db.execute(
        "INSERT INTO _log(session,turn,kind,body,at) VALUES(?,?,?,?,unixepoch('subsec'))",
        params![session, turn, kind, json],
    )? != 1
    {
        return Err("missing journal entry".into());
    }
    Ok(db.last_insert_rowid())
}

pub fn renew(db: &Connection, session: &str, owner: &str) -> Result<()> {
    if db.execute("UPDATE _runs SET until=unixepoch('subsec')+coalesce((SELECT v FROM _config WHERE k='lease'),120) WHERE session=? AND owner=?",[session,owner])?!=1{return Err("session busy".into())}
    Ok(())
}

pub fn start(
    db: &mut Connection,
    session: &str,
    text: &str,
    permissions: &[String],
) -> Result<i64> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let turn = start_in(&tx, session, text, permissions)?;
    tx.commit()?;
    Ok(turn)
}

pub fn start_in(
    tx: &rusqlite::Transaction<'_>,
    session: &str,
    text: &str,
    permissions: &[String],
) -> Result<i64> {
    let last: Option<String> = tx
        .query_row(
            "SELECT kind FROM _log WHERE session=? ORDER BY id DESC LIMIT 1",
            [session],
            |r| r.get(0),
        )
        .optional()?;
    match last.as_deref() {
        None => {
            log(
                tx,
                session,
                0,
                "system",
                &deser_json::to_string(&crate::model::prompt(tx, session)?)?,
            )?;
        }
        Some("end") => (),
        _ => return Err("session busy".into()),
    }
    let turn = log(tx, session, 0, "user", &deser_json::to_string(text)?)?;
    tx.execute("UPDATE _log SET turn=id WHERE id=?", [turn])?;
    tx.execute_batch(include_str!("../sql/workspace.sql"))?;
    crate::chat::recall(tx, session, turn, text)?;
    if !permissions.is_empty() {
        log(
            tx,
            session,
            turn,
            "permissions",
            &deser_json::to_string(&permissions)?,
        )?;
    };
    Ok(turn)
}

fn step(db: &mut Connection, session: &str, turn: i64) -> Result<Next> {
    let sleeping: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM _wakeups WHERE turn_id=? AND due_at>unixepoch('subsec'))",
        [turn],
        |r| r.get(0),
    )?;
    if sleeping {
        return Ok(Next::Paused);
    }
    let (last,body):(String,String)=db.query_row("SELECT kind,body FROM _log WHERE session=? AND turn=? AND kind!='decision' ORDER BY id DESC LIMIT 1",params![session,turn],|r|Ok((r.get(0)?,r.get(1)?)))?;
    if last == "end" {
        return Ok(Next::Done(db.query_row(
            "SELECT ?->>'answer'",
            [body],
            |r| r.get(0),
        )?));
    }
    let pending=db.query_row("WITH last AS (SELECT id,body FROM _log WHERE session=?1 AND turn=?2 AND kind='model' ORDER BY id DESC LIMIT 1)
    SELECT item.value->>'call_id',coalesce(item.value->>'name','sql'),item.value->>'arguments'
    FROM last,json_each(last.body) item WHERE item.value->>'type'='function_call'
    AND NOT EXISTS(SELECT 1 FROM _log WHERE turn=?2 AND session=?1 AND id>last.id AND kind='result' AND body->>'call_id'=item.value->>'call_id')
    AND NOT EXISTS(SELECT 1 FROM _log WHERE session=?1 AND turn=?2 AND kind IN ('end','reflect'))
    ORDER BY item.key LIMIT 1",params![session,turn],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).optional()?;
    let Some((id, name, args)) = pending else {
        if last == "model" {
            let answer:String=db.query_row("SELECT coalesce(group_concat(c.value->>'text',char(10)),'') FROM json_each(?1) i,json_each(i.value,'$.content') c WHERE i.value->>'type'='message' AND c.value->>'type'='output_text'",[body],|r|r.get(0))?;
            let review:bool=db.query_row("SELECT coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='luna_review'),1)
            AND NOT EXISTS(SELECT 1 FROM _log WHERE turn=?1 AND kind='revision')
            AND ((SELECT count(*) FROM _log WHERE turn=?1 AND kind='result')>=2 OR EXISTS(SELECT 1 FROM _log WHERE turn=?1 AND kind='route' AND body->>'effort' IN ('medium','high')))",[turn],|r|r.get(0))?;
            if review {
                return Ok(Next::Review(answer));
            }
            finish(db, session, turn, &answer)?;
            return Ok(Next::Done(answer));
        }
        let routed: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM _log WHERE turn=? AND kind='route')",
            [turn],
            |r| r.get(0),
        )?;
        if !routed {
            return Ok(Next::Route);
        }
        return Ok(Next::Respond);
    };
    let started = std::time::Instant::now();
    let (language, code): (String, String) = match name.as_str() {
        "sql" => db.query_row("SELECT 'sql',?1->>'query'", [args], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?,
        "exec" => db.query_row("SELECT ?1->>'language',?1->>'code'", [args], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?,
        _ => return Ok(Next::Paused),
    };
    let (language, code) = if language == "skill" {
        match crate::tools::program(db, session, turn, &id, &code) {
            Ok(program) => program,
            Err(e) => {
                crate::tools::record(db, session, turn, &id, Err(e), started)?;
                return Ok(Next::Continue);
            }
        }
    } else {
        (language, code)
    };
    if language == "lua" {
        return Ok(Next::Lua(id, code));
    }
    if !matches!(language.as_str(), "sql" | "reads") {
        crate::tools::record(
            db,
            session,
            turn,
            &id,
            Err("unknown language".into()),
            started,
        )?;
        return Ok(Next::Continue);
    }
    let grant = |key: &str| {
        db.query_row("SELECT EXISTS(SELECT 1 FROM json_each((SELECT body FROM _log WHERE session=? AND turn=? AND kind='permissions' ORDER BY id DESC LIMIT 1)) WHERE value=?)",params![session,turn,key],|r|r.get::<_,bool>(0))
    };
    let setting = |key: &str, default: usize| {
        db.query_row(
            "SELECT CAST(v AS INTEGER) FROM _config WHERE k=?",
            [key],
            |r| r.get::<_, u32>(0).map(|v| v as usize),
        )
        .optional()
        .map(|n| n.unwrap_or(default))
    };
    let policy = Policy {
        destructive: grant("destructive")?,
        delivery: grant("delivery")?,
        reads: language == "reads",
        max_rows: setting("max_rows", 50)?,
        max_chars: setting("max_chars", 8000)?,
        timeout: setting("sql_timeout", 10)? as u64,
    };
    db.execute_batch("SAVEPOINT agent")?;
    let output = match sandbox::run(db, turn, &code, policy) {
        Ok(output) => Ok(output),
        Err(e) => {
            db.execute_batch("ROLLBACK TO agent")?;
            Err(format!("batch rolled back: {e}").into())
        }
    };
    db.execute_batch("RELEASE agent")?;
    crate::undo::clear(db)?;
    crate::tools::record(db, session, turn, &id, output, started)?;
    Ok(Next::Continue)
}

pub fn open_turn(db: &Connection, session: &str) -> Result<Option<i64>> {
    Ok(db
        .query_row(
            &format!("SELECT * FROM ({OPEN}) WHERE session=?"),
            [session],
            |r| r.get(1),
        )
        .optional()?)
}

fn finish(db: &Connection, session: &str, turn: i64, answer: &str) -> Result<()> {
    db.execute("DELETE FROM _wakeups WHERE turn_id=?", [turn])?;
    if !session.starts_with("agent-") && !session.starts_with("scheduled-") {
        db.execute("INSERT INTO _recall(rowid,question,answer) SELECT id,json_extract(body,'$'),? FROM _log WHERE id=? AND kind='user'",params![answer,turn])?;
    }
    let end: String = db.query_row("SELECT json_object('answer',?)", [answer], |r| r.get(0))?;
    log(db, session, turn, "end", &end)?;
    Ok(())
}

pub fn drive(db: &mut Connection, session: &str, turn: i64) -> Result<Option<String>> {
    db.execute_batch(include_str!("../sql/workspace.sql"))?;
    let owner: String = db.query_row("SELECT hex(randomblob(16))", [], |r| r.get(0))?;
    if db.execute("INSERT INTO _runs(session,owner,until) VALUES(?,?,unixepoch('subsec')+coalesce((SELECT v FROM _config WHERE k='lease'),120))
    ON CONFLICT(session) DO UPDATE SET owner=excluded.owner,until=excluded.until WHERE _runs.until<=unixepoch('subsec')",[session,&owner])?!=1{return Err("session busy".into())}
    let result = (|| loop {
        db.execute_batch("BEGIN IMMEDIATE")?;
        renew(db, session, &owner)?;
        let action = step(db, session, turn)?;
        db.execute_batch("COMMIT")?;
        match action {
            Next::Continue => (),
            Next::Route => crate::decisions::route(db, session, turn, &owner)?,
            Next::Review(answer) => {
                if !crate::decisions::review(db, session, turn, &owner, &answer)? {
                    let tx =
                        db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                    renew(&tx, session, &owner)?;
                    finish(&tx, session, turn, &answer)?;
                    tx.commit()?;
                    return Ok(Some(answer));
                }
            }
            Next::Lua(id, code) => crate::tools::execute(db, session, turn, &owner, &id, &code)?,
            Next::Respond => crate::model::respond(db, session, turn, &owner)?,
            Next::Paused => return Ok(None),
            Next::Done(answer) => return Ok(Some(answer)),
        }
    })();
    if !db.is_autocommit() {
        db.execute_batch("ROLLBACK")?;
    }
    db.execute(
        "UPDATE _runs SET until=0 WHERE session=? AND owner=?",
        [session, &owner],
    )?;
    result
}

pub fn resume() -> Result<()> {
    let (mut db, _) = store::open()?;
    let turns = db
        .prepare(OPEN)?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut failure = None;
    for (session, turn) in turns {
        if session.starts_with("agent-team-") {
            continue;
        }
        match drive(&mut db, &session, turn) {
            Ok(Some(answer)) => println!("{answer}"),
            Ok(None) => eprintln!("{session} paused"),
            Err(e) if e.to_string() == "session busy" => continue,
            Err(e) => {
                eprintln!("{session}: {e}");
                failure = Some(e)
            }
        }
    }
    crate::outbox::deliver(&db)?;
    failure.map_or(Ok(()), Err)
}
