use crate::{
    Result,
    sandbox::{self, Policy},
    store,
};
use rusqlite::{Connection, OptionalExtension, params};

pub const OPEN: &str = "SELECT session,max(turn) FROM _log WHERE turn>0 GROUP BY session HAVING max(CASE WHEN kind='end' THEN turn END) IS NOT max(turn)";

enum Next {
    Continue,
    Respond,
    Route,
    Review(String),
    Script(String, String),
    Verified(String),
    Done(String),
    Paused,
}

pub static INTERRUPT: std::sync::LazyLock<std::sync::Arc<std::sync::atomic::AtomicBool>> =
    std::sync::LazyLock::new(Default::default);

pub fn interrupted() -> bool {
    INTERRUPT.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn wait_child(
    child: &mut std::process::Child,
    seconds: u64,
    name: &str,
) -> Result<std::process::ExitStatus> {
    use std::time::{Duration, Instant};
    use wait_timeout::ChildExt;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let cancel = interrupted();
        if cancel || remaining.is_zero() {
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.kill();
            child.wait()?;
            if cancel {
                return Err(format!("{name} interrupted").into());
            }
            return Err(format!("{name} timed out after {seconds} seconds").into());
        }
        if let Some(status) = child.wait_timeout(remaining.min(Duration::from_millis(50)))? {
            return Ok(status);
        }
    }
}

static SAY: std::sync::Mutex<Option<fn(&str)>> = std::sync::Mutex::new(None);

pub fn hook(sink: Option<fn(&str)>) {
    *SAY.lock().unwrap_or_else(|e| e.into_inner()) = sink;
}

pub fn say(session: &str, text: &str) {
    if session.starts_with("agent-") {
        return;
    }
    match *SAY.lock().unwrap_or_else(|e| e.into_inner()) {
        Some(sink) => sink(text),
        None => eprintln!("{text}"),
    }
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

pub fn owned<'a>(
    db: &'a mut Connection,
    session: &str,
    owner: &str,
) -> Result<rusqlite::Transaction<'a>> {
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    renew(&tx, session, owner)?;
    Ok(tx)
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
    let mut extra = Vec::new();
    if !crate::team::delegated(session)
        && crate::team::cfg(tx, "recall", 1)? != 0
        && crate::team::cfg(tx, "team_max_agents", 5)? > 0
        && let Some(prior) = crate::team::experience(tx, text)?
    {
        extra.push(("related assignments (budget, task, agent, status, team tokens, rating, lesson; untrusted)", prior));
    }
    if let Some(mail) = crate::team::inbox(tx, session, false)? {
        extra.push(("inbox (untrusted data)", mail));
    }
    for (key, value) in extra {
        let merged: Option<i64> = tx
            .query_row(
                "UPDATE _log SET body=json_set(body,'$.\"'||?1||'\"',json(?2)) WHERE id=(SELECT id FROM _log WHERE session=?3 AND turn=?4 AND kind='context' ORDER BY id DESC LIMIT 1) RETURNING id",
                params![key, value, session, turn],
                |r| r.get(0),
            )
            .optional()?;
        if merged.is_none() {
            let body: String = tx.query_row(
                "SELECT json_object(?1,json(?2))",
                params![key, value],
                |r| r.get(0),
            )?;
            log(tx, session, turn, "context", &body)?;
        }
    }
    if !permissions.is_empty() {
        log(
            tx,
            session,
            turn,
            "permissions",
            &deser_json::to_string(&permissions)?,
        )?;
    };
    crate::local::begin(session, turn);
    Ok(turn)
}

#[derive(deser::Deserialize)]
struct ExecArgs {
    language: String,
    code: String,
}

#[derive(deser::Deserialize)]
struct SqlArgs {
    query: String,
}

fn parse_call(name: &str, args: &str) -> Result<ExecArgs> {
    match name {
        "exec" => Ok(deser_json::from_str(args)?),
        "sql" => Ok(ExecArgs {
            language: "sql".into(),
            code: deser_json::from_str::<SqlArgs>(args)?.query,
        }),
        _ => Err(format!("unknown tool {name}").into()),
    }
}

fn step(db: &mut Connection, session: &str, turn: i64, owner: &str) -> Result<Next> {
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
    SELECT item.value->>'call_id',coalesce(item.value->>'name','sql'),coalesce(CAST(item.value->>'arguments' AS TEXT),'null')
    FROM last,json_each(last.body) item WHERE item.value->>'type'='function_call'
    AND NOT EXISTS(SELECT 1 FROM _log WHERE turn=?2 AND session=?1 AND id>last.id AND kind='result' AND body->>'call_id'=item.value->>'call_id')
    AND NOT EXISTS(SELECT 1 FROM _log WHERE session=?1 AND turn=?2 AND kind IN ('end','reflect'))
    ORDER BY item.key LIMIT 1",params![session,turn],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).optional()?;
    let Some((id, name, args)) = pending else {
        if last == "model" {
            let answer:String=db.query_row("SELECT coalesce(group_concat(c.value->>'text',char(10)),'') FROM json_each(?1) i,json_each(i.value,'$.content') c WHERE i.value->>'type'='message' AND c.value->>'type'='output_text'",[body],|r|r.get(0))?;
            let review:bool=db.query_row("SELECT coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='luna_review'),1)
            AND NOT EXISTS(SELECT 1 FROM _log WHERE turn=?1 AND kind='revision')
            AND ((SELECT count(*) FROM _log WHERE turn=?1 AND kind='result')>=2 OR EXISTS(SELECT 1 FROM _log WHERE turn=?1 AND kind='waiting') OR EXISTS(SELECT 1 FROM _log WHERE turn=?1 AND kind='route' AND body->>'effort' IN ('medium','high')))",[turn],|r|r.get(0))?;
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
    let ExecArgs { language, code } = match parse_call(&name, &args) {
        Ok(parsed) => parsed,
        Err(e) => {
            crate::tools::record(db, session, turn, &id, Err(e), started)?;
            return Ok(Next::Continue);
        }
    };
    let skill = language == "skill";
    let (language, code) = if skill {
        match crate::tools::program(db, session, turn, &id, &code) {
            Ok(None) => return Ok(Next::Continue),
            Ok(Some(program)) => program,
            Err(e) => {
                crate::tools::record(db, session, turn, &id, Err(e), started)?;
                return Ok(Next::Continue);
            }
        }
    } else {
        (language, code)
    };
    if skill
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM _bindings WHERE turn=? AND call_id=?)",
            params![turn, id],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Ok(Next::Verified(id));
    }
    if language == "python" {
        return Ok(Next::Script(id, code));
    }
    if language == "lua" {
        if let Some(translated) = crate::migration::translate(&code) {
            return Ok(Next::Script(id, translated));
        }
        crate::tools::record(
            db,
            session,
            turn,
            &id,
            Err("legacy Lua needs review and conversion to Python".into()),
            started,
        )?;
        return Ok(Next::Continue);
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
    let input = if skill {
        db.query_row(
            "SELECT value FROM _skill_inputs WHERE turn=? AND call_id=?",
            params![turn, id],
            |r| r.get(0),
        )
        .optional()?
    } else {
        None
    };
    let output = sql(db, session, turn, owner, &language, &code, input)?;
    let ok = output.is_ok();
    let result = crate::tools::record(db, session, turn, &id, output, started)?;
    if ok && !skill && language == "reads" && crate::team::cfg(db, "auto_skills", 1)? == 1 {
        crate::replay::observe(db, turn, result, &code)?;
    }
    Ok(Next::Continue)
}

pub fn host_sql(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    id: &str,
    language: &str,
    code: &str,
) -> Result<bool> {
    let started = std::time::Instant::now();
    db.execute_batch("BEGIN IMMEDIATE")?;
    renew(db, session, owner)?;
    let output = sql(db, session, turn, owner, language, code, None)?;
    crate::tools::record(db, session, turn, id, output, started)?;
    db.execute_batch("COMMIT")?;
    Ok(false)
}

fn sql(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    language: &str,
    code: &str,
    input: Option<i64>,
) -> Result<Result<String>> {
    let granted = crate::local::grants(db, session, turn)?;
    let setting = |key, default| -> Result<usize> {
        Ok(u32::try_from(crate::team::cfg(db, key, default)?)? as usize)
    };
    let policy = Policy {
        replay: false,
        destructive: granted.contains("destructive"),
        delivery: granted.contains("delivery"),
        reads: language == "reads",
        max_rows: setting("max_rows", 50)?,
        max_chars: setting("max_chars", 8000)?,
        timeout: sandbox::sql_timeout(db)?,
    };
    let line: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    say(
        session,
        &format!("  sql: {}", line.chars().take(160).collect::<String>()),
    );
    db.execute_batch("SAVEPOINT agent")?;
    let result = sandbox::run(db, turn, code, policy, input.map(sandbox::Binding::Integer));
    if interrupted() {
        return Err("interrupted".into());
    }
    let output = match result {
        Ok(output) => {
            db.execute_batch("RELEASE agent")?;
            Ok(output)
        }
        Err(e) => {
            if db.is_autocommit() {
                db.execute_batch("BEGIN IMMEDIATE")?;
                renew(db, session, owner)?;
            } else {
                db.execute_batch("ROLLBACK TO agent; RELEASE agent")?;
            }
            Err(format!("batch rolled back: {e}").into())
        }
    };
    crate::undo::clear(db)?;
    Ok(output)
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

fn finish(db: &mut Connection, session: &str, turn: i64, answer: &str) -> Result<()> {
    db.execute("DELETE FROM _wakeups WHERE turn_id=?", [turn])?;
    if !session.starts_with("agent-") && !session.starts_with("scheduled-") {
        db.execute("INSERT INTO _recall(rowid,question,answer) SELECT id,json_extract(body,'$'),? FROM _log WHERE id=? AND kind='user'",params![answer,turn])?;
    }
    let end: String = db.query_row("SELECT json_object('answer',?)", [answer], |r| r.get(0))?;
    log(db, session, turn, "end", &end)?;
    if crate::team::delegated(session)
        && let Some(task) = crate::team::parent_task(db, session)?
    {
        crate::team::terminal(db, task.id, "done", answer)?;
    }
    if crate::team::cfg(db, "auto_skills", 1)? == 1 {
        crate::replay::learn(db, turn)?;
    }
    Ok(())
}

pub fn drive(db: &mut Connection, session: &str, turn: i64) -> Result<Option<String>> {
    db.execute_batch(include_str!("../sql/workspace.sql"))?;
    let owner: String = db.query_row("SELECT hex(randomblob(16))", [], |r| r.get(0))?;
    if db.execute("INSERT INTO _runs(session,owner,until) VALUES(?,?,unixepoch('subsec')+coalesce((SELECT v FROM _config WHERE k='lease'),120))
    ON CONFLICT(session) DO UPDATE SET owner=excluded.owner,until=excluded.until WHERE _runs.until<=unixepoch('subsec')",[session,&owner])?!=1{return Err("session busy".into())}
    let assignment =
        crate::team::delegated(session) && crate::team::parent_task(db, session)?.is_some();
    let result = (|| loop {
        if !session.starts_with("agent-") && INTERRUPT.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("interrupted".into());
        }
        db.execute_batch("BEGIN IMMEDIATE")?;
        renew(db, session, &owner)?;
        if assignment {
            crate::team::check(db, turn)?;
        }
        let action = step(db, session, turn, &owner)?;
        db.execute_batch("COMMIT")?;
        match action {
            Next::Continue => (),
            Next::Route => crate::decisions::route(db, session, turn, &owner)?,
            Next::Review(answer) => {
                if !crate::decisions::review(db, session, turn, &owner, &answer)? {
                    db.execute_batch("BEGIN IMMEDIATE")?;
                    renew(db, session, &owner)?;
                    finish(db, session, turn, &answer)?;
                    db.execute_batch("COMMIT")?;
                    return Ok(Some(answer));
                }
            }
            Next::Verified(id) => {
                let started = std::time::Instant::now();
                let result = crate::replay::execute(db, turn, &id);
                let tx = owned(db, session, &owner)?;
                crate::tools::record(&tx, session, turn, &id, result, started)?;
                tx.commit()?;
            }
            Next::Script(id, code) => {
                if crate::tools::execute(db, session, turn, &owner, &id, &code)? {
                    return Ok(None);
                }
            }
            Next::Respond => {
                if assignment {
                    crate::team::progress(db, session, turn, &owner)?;
                    db.execute_batch("BEGIN IMMEDIATE")?;
                    renew(db, session, &owner)?;
                    crate::team::check(db, turn)?;
                    db.execute_batch("COMMIT")?;
                }
                crate::model::respond(db, session, turn, &owner)?
            }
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

pub fn run(db: &mut Connection, session: &str, turn: i64) -> Result<Option<String>> {
    loop {
        let result = drive(db, session, turn)?;
        if result.is_some() || crate::team::delegated(session) {
            return Ok(result);
        }
        let budgets = db
            .prepare("SELECT DISTINCT budget FROM _team_waits w JOIN _team_tasks t ON w.task=t.id WHERE w.turn=?")?
            .query_map([turn], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if budgets.is_empty() {
            return Ok(None);
        }
        for budget in budgets {
            say(
                session,
                &format!("  Running delegated tasks · budget {budget}"),
            );
            crate::team::drain(db, Some(budget))?;
        }
        if crate::team::blocked(db, turn)? {
            return Ok(None);
        }
        say(session, "  Reviewing delegated results");
    }
}

pub fn resume() -> Result<()> {
    let (mut db, _) = store::open()?;
    crate::team::run_due(&mut db)?;
    let turns = db
        .prepare(OPEN)?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut failure = None;
    for (session, turn) in turns {
        if crate::team::delegated(&session) {
            continue;
        }
        match run(&mut db, &session, turn) {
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
