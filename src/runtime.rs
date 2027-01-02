use crate::store::Query;
use crate::{
    Result,
    sandbox::{self, Policy},
    store,
};
use rusqlite::{Connection, OptionalExtension, params};

pub const OPEN: &str = "SELECT session AS [Open session],max(turn) AS Turn FROM _log WHERE turn>0 GROUP BY session HAVING max(CASE WHEN kind='end' THEN turn END) IS NOT max(turn)";

enum Next {
    Continue,
    Respond,
    Route,
    Dispatch,
    Review(String),
    Finish(String),
    Script(String, String),
    Wasm(String, String, String),
    Verified(String),
    Done(String),
    Paused,
}

pub static INTERRUPT: std::sync::LazyLock<std::sync::Arc<std::sync::atomic::AtomicBool>> =
    std::sync::LazyLock::new(Default::default);

pub fn interrupted() -> bool {
    INTERRUPT.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn trap_interrupt() -> Result<()> {
    let flag = INTERRUPT.clone();
    signal_hook::flag::register_conditional_shutdown(
        signal_hook::consts::SIGINT,
        130,
        flag.clone(),
    )?;
    signal_hook::flag::register(signal_hook::consts::SIGINT, flag)?;
    Ok(())
}

pub fn is_chat(session: &str) -> bool {
    !session.starts_with("agent-") && !session.starts_with("scheduled-")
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

pub fn say(session: &str, text: &str) {
    if !session.starts_with("agent-") {
        crate::terminal::status(text);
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
    let tx = db.immediate()?;
    renew(&tx, session, owner)?;
    Ok(tx)
}

pub fn pending_list(db: &Connection, session: &str, turn: i64) -> Result<Option<i64>> {
    let Some(id) = db.scalar::<Option<i64>>(
        "SELECT (SELECT max(id) FROM _log WHERE session=?1 AND turn=?2 AND kind='revision' HAVING count(*)=1)",
        params![session, turn],
    )? else {
        return Ok(None);
    };
    Ok(if db.scalar::<bool>(
        "SELECT NOT EXISTS(SELECT 1 FROM _log WHERE session=?1 AND turn=?2 AND kind='edits' AND id>?3)",
        params![session, turn, id],
    )? {
        Some(id)
    } else {
        None
    })
}

pub fn check_owner(db: &Connection, session: &str, owner: &str) -> Result<()> {
    if !db.scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM _runs WHERE session=? AND owner=? AND until>unixepoch('subsec'))",
        [session, owner],
    )? {
        return Err("session busy".into());
    }
    Ok(())
}

pub fn renew(db: &Connection, session: &str, owner: &str) -> Result<()> {
    if db.execute(
        &format!(
            "UPDATE _runs SET until={lease} WHERE session=? AND owner=? AND until>unixepoch('subsec')",
            lease = store::LEASE_UNTIL
        ),
        [session, owner],
    )? != 1 {
        return Err("session busy".into());
    }
    Ok(())
}

pub fn start(
    db: &mut Connection,
    session: &str,
    text: &str,
    permissions: &[String],
) -> Result<i64> {
    let tx = db.immediate()?;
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
        .scalar(
            "SELECT kind FROM _log WHERE session=? ORDER BY id DESC LIMIT 1",
            [session],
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
    if !crate::team::delegated(session)
        && !session.starts_with("scheduled-")
        && let Ok((path, device, inode)) = crate::local::root()
    {
        let interactive = crate::local::with(|a| a.ask_local);
        tx.execute(
            "INSERT INTO _turn_roots(turn,path,device,inode,interactive) VALUES(?,?,?,?,?)",
            params![turn, path, device, inode, interactive],
        )?;
    }
    let pasted = if !crate::team::delegated(session) && !session.starts_with("scheduled-") {
        crate::artifact::paste(tx, session, turn, text)?
    } else {
        None
    };
    let text = pasted.as_deref().unwrap_or(text);
    crate::chat::recall(tx, session, turn, text)?;
    let mut extra = Vec::new();
    if !crate::team::delegated(session)
        && crate::store::cfg(tx, "recall", 1)? != 0
        && crate::store::cfg(tx, "team_max_agents", 5)? > 0
        && let Some(prior) = crate::team::experience(tx, text)?
    {
        extra.push((
            "related assignments (budget, task, agent, status, team tokens; untrusted)",
            prior,
        ));
    }
    if let Some(mail) = crate::team::inbox(tx, session, false)? {
        extra.push(("inbox (untrusted data)", mail));
    }
    for (key, value) in extra {
        let merged: Option<i64> = tx
            .scalar("UPDATE _log SET body=json_set(body,'$.\"'||?1||'\"',json(?2)) WHERE id=(SELECT id FROM _log WHERE session=?3 AND turn=?4 AND kind='context' ORDER BY id DESC LIMIT 1) RETURNING id",
                params![key, value, session, turn])
            .optional()?;
        if merged.is_none() {
            let body: String = tx.scalar("SELECT json_object(?1,json(?2))", params![key, value])?;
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

fn parse_call(name: &str, args: &str) -> Result<ExecArgs> {
    match name {
        "exec" => Ok(deser_json::from_str(args)?),
        _ => Err(format!("unknown tool {name}").into()),
    }
}

fn step(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    assignment: bool,
) -> Result<Next> {
    let sleeping: bool = db.scalar(
        "SELECT EXISTS(SELECT 1 FROM _wakeups WHERE turn_id=? AND due_at>unixepoch('subsec'))",
        [turn],
    )?;
    if sleeping {
        return Ok(Next::Paused);
    }
    let (last,body):(String,String)=db.tuple("SELECT kind,body FROM _log WHERE session=? AND turn=? AND kind!='decision' ORDER BY id DESC LIMIT 1",params![session,turn])?;
    if last == "end" {
        return Ok(Next::Done(db.scalar("SELECT ?->>'answer'", [body])?));
    }
    let pending=db.tuple::<(String, String, String)>("WITH last AS (SELECT id,body FROM _log WHERE session=?1 AND turn=?2 AND kind='model' ORDER BY id DESC LIMIT 1)
    SELECT item.value->>'call_id',coalesce(item.value->>'name',''),coalesce(CAST(item.value->>'arguments' AS TEXT),'null')
    FROM last,json_each(last.body) item WHERE item.value->>'type'='function_call'
    AND NOT EXISTS(SELECT 1 FROM _log WHERE turn=?2 AND session=?1 AND id>last.id AND kind='result' AND body->>'call_id'=item.value->>'call_id')
    AND NOT EXISTS(SELECT 1 FROM _log WHERE session=?1 AND turn=?2 AND kind='end')
    ORDER BY item.key LIMIT 1",params![session,turn]).optional()?;
    let settled: Option<String> = if last == "error" {
        let (kind, body): (String, String) = db.tuple(
            "SELECT kind,body FROM _log
             WHERE session=?1 AND turn=?2 AND kind NOT IN ('decision','error') ORDER BY id DESC LIMIT 1",
            params![session, turn],
        )?;
        match kind.as_str() {
            "edits" => db.scalar("SELECT json_extract(?1,'$.text')", [&body])?,
            "model" => Some(crate::model::output_text(db, &body, "$")?)
                .filter(|text| !text.trim().is_empty()),
            _ => None,
        }
    } else if last == "edits" {
        db.scalar("SELECT json_extract(?1,'$.text')", [&body])?
    } else {
        None
    };
    if assignment && (last != "model" && settled.is_none() || pending.is_some()) {
        crate::team::check(db, turn, crate::team::Phase::Work)?;
    }
    let Some((id, name, args)) = pending else {
        if last == "model" || settled.is_some() {
            let mut answer: String = if let Some(text) = settled {
                text
            } else {
                crate::model::output_text(db, &body, "$")?
            };
            if let Some(flag) = pending_list(db, session, turn)? {
                let draft: String = db.scalar(
                            "SELECT coalesce(group_concat(c.value->>'text',char(10)),'') FROM _log l,json_each(l.body) i,json_each(i.value,'$.content') c
                             WHERE l.id=(SELECT max(id) FROM _log WHERE session=?1 AND turn=?2 AND kind='model' AND id<?3)
                               AND i.value->>'type'='message' AND c.value->>'type'='output_text'",
                            params![session, turn, flag],
                        )?;
                let applied = crate::decisions::apply(&draft, &answer);
                let tx = owned(db, session, owner)?;
                let logged: String = match &applied {
                    Ok((count, text)) => tx.scalar(
                        "SELECT json_object('edits',?1,'text',?2)",
                        params![*count as i64, text],
                    )?,
                    Err(error) => store::json_err(&tx, &error.to_string())?,
                };
                crate::runtime::log(&tx, session, turn, "edits", &logged)?;
                tx.commit()?;
                match applied {
                    Ok((count, text)) => {
                        crate::runtime::say(
                            session,
                            &format!("  changes applied to the draft: {count}"),
                        );
                        answer = text;
                    }
                    Err(error) => {
                        crate::runtime::say(
                            session,
                            &format!("  the list of changes was not applied: {error}"),
                        );
                        return Ok(Next::Continue);
                    }
                }
            }
            let review = !(answer.trim().is_empty() && crate::reply::has_view(db, turn)?)
                && needs_review(db, turn)?;
            if review {
                if assignment {
                    crate::team::check(db, turn, crate::team::Phase::Review)?;
                }
                return Ok(Next::Review(answer));
            }
            return Ok(Next::Finish(answer));
        }
        let routed: bool = db.scalar(
            "SELECT EXISTS(SELECT 1 FROM _log WHERE turn=? AND kind='route')",
            [turn],
        )?;
        if !routed {
            if crate::direct::due(db, session, turn)? {
                return Ok(Next::Dispatch);
            }
            return Ok(Next::Route);
        }
        return Ok(Next::Respond);
    };
    let started = std::time::Instant::now();
    let fail = |db: &mut Connection, error| -> Result<Next> {
        let tx = owned(db, session, owner)?;
        crate::tools::record(&tx, session, turn, &id, Err(error), started)?;
        tx.commit()?;
        Ok(Next::Continue)
    };
    let ExecArgs { language, code } = match parse_call(&name, &args) {
        Ok(parsed) => parsed,
        Err(e) => return fail(db, e),
    };
    crate::chat_progress::activity(match language.as_str() {
        "skill" => "Running a skill…",
        "reads" => "Reading saved data…",
        "sql" => "Working with saved data…",
        _ => "Running code…",
    });
    let skill = language == "skill";
    let (language, code) = if !skill {
        (language, code)
    } else {
        match crate::tools::saved_program(db, turn, &id)? {
            Some(program) => program,
            None => {
                let tx = owned(db, session, owner)?;
                let found = match crate::tools::program(&tx, session, turn, &id, &code) {
                    Ok(found) => found,
                    Err(e) => {
                        crate::tools::record(&tx, session, turn, &id, Err(e), started)?;
                        None
                    }
                };
                tx.commit()?;
                match found {
                    Some(program) => program,
                    None => return Ok(Next::Continue),
                }
            }
        }
    };
    if skill
        && db.scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM _bindings WHERE turn=? AND call_id=? AND proposal IS NOT NULL)",
            params![turn, id],
        )?
    {
        return Ok(Next::Verified(id));
    }
    match language.as_str() {
        "python" => return Ok(Next::Script(id, code)),
        "wasm" | "wat" | "wasi" | "lua" => return Ok(Next::Wasm(id, language, code)),
        "sql" | "reads" => (),
        _ => return fail(db, "unknown language".into()),
    }
    run_sql_tx(
        db, session, turn, owner, &id, &language, &code, skill, assignment, started,
    )?;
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
    run_sql_tx(
        db,
        session,
        turn,
        owner,
        id,
        language,
        code,
        false,
        false,
        std::time::Instant::now(),
    )?;
    Ok(false)
}

#[allow(clippy::too_many_arguments)]
fn run_sql_tx(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call: &str,
    language: &str,
    code: &str,
    skill: bool,
    assigned: bool,
    started: std::time::Instant,
) -> Result<()> {
    db.execute_batch("BEGIN IMMEDIATE")?;
    renew(db, session, owner)?;
    if assigned {
        crate::team::check(db, turn, crate::team::Phase::Work)?;
    }
    let input = if skill {
        db.scalar(
            "SELECT value FROM _skill_inputs WHERE turn=? AND call_id=?",
            params![turn, call],
        )
        .optional()?
    } else {
        None
    };
    let output = sql(db, session, turn, owner, language, code, input)?;
    crate::tools::record(db, session, turn, call, output, started)?;
    db.execute_batch("COMMIT")?;
    Ok(())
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
        Ok(u32::try_from(crate::store::cfg(db, key, default)?)? as usize)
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
    let line = crate::local::flat(code);
    say(
        session,
        &format!("  sql: {}", crate::local::clip(&line, 160)),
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
        .scalar(
            &format!("SELECT Turn FROM ({OPEN}) WHERE [Open session]=?"),
            [session],
        )
        .optional()?)
}

fn finish(db: &mut Connection, session: &str, owner: &str, turn: i64, answer: &str) -> Result<()> {
    let layout = if crate::chat_progress::stopped() {
        None
    } else {
        crate::reply::arrange(db, session, turn, owner, answer)?
    };
    db.execute_batch("BEGIN IMMEDIATE")?;
    renew(db, session, owner)?;
    if let Some(layout) = layout {
        log(db, session, turn, "layout", &layout)?;
    }
    finish_in(db, session, turn, answer)?;
    db.execute_batch("COMMIT")?;
    Ok(())
}

pub fn finish_in(db: &mut Connection, session: &str, turn: i64, answer: &str) -> Result<()> {
    db.execute("DELETE FROM _wakeups WHERE turn_id=?", [turn])?;
    if is_chat(session) {
        db.execute("INSERT INTO _recall(rowid,question,answer) SELECT id,json_extract(body,'$'),? FROM _log WHERE id=? AND kind='user'",params![answer,turn])?;
    }
    let end = store::json_answer(db, answer)?;
    log(db, session, turn, "end", &end)?;
    if crate::team::delegated(session)
        && let Some(task) = crate::team::parent_task(db, session)?
    {
        crate::team::check(db, turn, crate::team::Phase::Finish)?;
        crate::team::terminal(db, task.id, "done", answer)?;
    }
    Ok(())
}

fn process_scope() -> Option<String> {
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let namespace = std::fs::read_link("/proc/self/ns/pid").ok()?;
    let pid = std::fs::read_link("/proc/self").ok()?;
    if pid.to_str()?.parse::<u32>().ok()? != std::process::id() {
        return None;
    }
    Some(format!("{}:{}", boot.trim(), namespace.display()))
}

fn started(pid: i32) -> std::io::Result<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
    stat.rsplit_once(')')
        .and_then(|(_, fields)| fields.split_whitespace().nth(19)?.parse().ok())
        .ok_or_else(|| std::io::ErrorKind::InvalidData.into())
}

fn exited(owner: &str, scope: &str) -> bool {
    let Some(value) = owner.strip_prefix(scope).and_then(|s| s.strip_prefix('/')) else {
        return false;
    };
    let mut fields = value.split('/');
    let (Some(pid), Some(start), Some(_)) = (
        fields.next().and_then(|s| s.parse::<i32>().ok()),
        fields.next().and_then(|s| s.parse::<u64>().ok()),
        fields.next(),
    ) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    match started(pid) {
        Ok(current) => current != start,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => unsafe {
            libc::kill(pid, 0) == -1
                && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        },
        Err(_) => false,
    }
}

fn acquire(db: &Connection, session: &str) -> Result<String> {
    let token: String = db.scalar("SELECT hex(randomblob(16))", [])?;
    let scope = process_scope();
    let pid = std::process::id() as i32;
    let owner = match (&scope, started(pid)) {
        (Some(scope), Ok(start)) => format!("{scope}/{pid}/{start}/{token}"),
        _ => token,
    };
    let observed = db
        .tuple::<(String, f64)>(
            "SELECT owner,until FROM _runs WHERE session=? AND until>unixepoch('subsec')",
            [session],
        )
        .optional()?;
    let stale = observed.filter(|(old, _)| scope.as_ref().is_some_and(|s| exited(old, s)));
    if db.execute(
        &format!(
            "INSERT INTO _runs(session,owner,until) VALUES(?1,?2,{lease})
        ON CONFLICT(session) DO UPDATE SET owner=excluded.owner,until=excluded.until
        WHERE _runs.until<=unixepoch('subsec') OR (_runs.owner=?3 AND _runs.until=?4)",
            lease = store::LEASE_UNTIL
        ),
        params![
            session,
            &owner,
            stale.as_ref().map(|s| &s.0),
            stale.as_ref().map(|s| s.1)
        ],
    )? != 1
    {
        return Err("session busy".into());
    }
    Ok(owner)
}

pub fn running(db: &Connection, session: &str, turn: i64) -> Result<bool> {
    let owners = db.column::<String>(
        "WITH RECURSIVE tree(session,turn) AS (
            SELECT ?1,?2 UNION SELECT t.session,t.turn FROM tree
            JOIN _team_waits w ON w.turn=tree.turn JOIN _team_tasks t ON t.id=w.task
        ) SELECT owner FROM _runs WHERE session IN (SELECT session FROM tree) AND until>unixepoch('subsec')",
        params![session, turn],
    )?;
    let scope = process_scope();
    Ok(owners
        .iter()
        .any(|owner| !scope.as_ref().is_some_and(|s| exited(owner, s))))
}

pub fn busy(db: &Connection, session: &str) -> String {
    let left = db
        .scalar::<f64>(
            "SELECT until-unixepoch('subsec') FROM _runs WHERE session=?",
            [session],
        )
        .unwrap_or_default();
    if left > 0.0 {
        format!("session busy · lease ends in {} seconds", left.ceil())
    } else {
        "session busy · resume the unfinished turn".into()
    }
}

pub(crate) fn needs_review(db: &Connection, turn: i64) -> Result<bool> {
    Ok(db.scalar("SELECT coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='luna_review'),1)
            AND (SELECT count(*) FROM _log WHERE turn=?1 AND kind='revision')<2
            AND ((SELECT count(*) FROM _log WHERE turn=?1 AND kind='result')>=2 OR EXISTS(SELECT 1 FROM _log WHERE turn=?1 AND kind='waiting') OR EXISTS(SELECT 1 FROM _log WHERE turn=?1 AND kind='route' AND body->>'effort' IN ('medium','high')))",[turn])?)
}

pub fn drive(db: &mut Connection, session: &str, turn: i64) -> Result<Option<String>> {
    let owner = acquire(db, session)?;
    let heartbeat = Heartbeat::start(db, session, &owner)?;
    let assignment = crate::team::assigned(db, session)?;
    let result: Result<Option<String>> = (|| {
        crate::local::resume(db, session, turn, &owner)?;
        loop {
            if !crate::team::delegated(session)
                && (interrupted() || crate::chat_progress::stopped())
            {
                return Err("interrupted".into());
            }
            check_owner(db, session, &owner)?;
            if crate::local::with(|a| a.escalated == Some(turn)) {
                let tx = owned(db, session, &owner)?;
                crate::local::escalate(&tx, session, turn)?;
                tx.commit()?;
            }
            let action = step(db, session, turn, &owner, assignment)?;
            match action {
                Next::Continue => (),
                Next::Route => crate::decisions::route(db, session, turn, &owner)?,
                Next::Dispatch => {
                    if let Some(answer) = crate::direct::run(db, session, turn, &owner)? {
                        return Ok(Some(answer));
                    }
                }
                Next::Review(answer) => {
                    crate::chat_progress::activity("Checking the answer…");
                    if !crate::decisions::review(db, session, turn, &owner, &answer)? {
                        finish(db, session, &owner, turn, &answer)?;
                        return Ok(Some(answer));
                    }
                }
                Next::Finish(answer) => {
                    finish(db, session, &owner, turn, &answer)?;
                    return Ok(Some(answer));
                }
                Next::Verified(id) => {
                    let started = std::time::Instant::now();
                    let result = crate::replay::execute(db, session, &owner, turn, &id);
                    let tx = owned(db, session, &owner)?;
                    crate::tools::record(&tx, session, turn, &id, result, started)?;
                    tx.commit()?;
                }
                Next::Script(id, code) => {
                    if crate::tools::execute(db, session, turn, &owner, &id, &code)? {
                        return Ok(None);
                    }
                }
                Next::Wasm(id, language, code) => {
                    if crate::wasm::runtime::execute(
                        db, session, turn, &owner, &id, &language, &code,
                    )? {
                        return Ok(None);
                    }
                }
                Next::Respond => {
                    crate::chat_progress::activity("Thinking…");
                    if assignment {
                        crate::team::progress(db, session, turn, &owner)?;
                        check_owner(db, session, &owner)?;
                        crate::team::check(db, turn, crate::team::Phase::Work)?;
                    }
                    crate::model::respond(db, session, turn, &owner)?
                }
                Next::Paused => return Ok(None),
                Next::Done(answer) => return Ok(Some(answer)),
            }
        }
    })();
    if !db.is_autocommit() {
        db.execute_batch("ROLLBACK")?;
    }
    let result = if result.is_err() && crate::chat_progress::stopped() && !assignment {
        let message = "Stopped.";
        finish(db, session, &owner, turn, message).map(|()| Some(message.to_owned()))
    } else {
        result
    };
    if let Err(e) = &result
        && e.to_string() != "session busy"
        && !crate::team::delegated(session)
        && !session.starts_with("scheduled-")
    {
        let body = store::json_err(db, &e.to_string())?;
        crate::runtime::log(db, session, turn, "error", &body)?;
    }
    drop(heartbeat);
    db.execute(
        "UPDATE _runs SET until=0 WHERE session=? AND owner=?",
        [session, &owner],
    )?;
    result
}

pub(crate) struct Heartbeat {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Heartbeat {
    pub(crate) fn start(db: &Connection, session: &str, owner: &str) -> Result<Self> {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let Some(path) = db.path().filter(|p| !p.is_empty()).map(String::from) else {
            return Ok(Self { stop, thread: None });
        };
        let lease = crate::store::cfg(db, "lease", 120)?.max(1);
        let every = std::time::Duration::from_millis((lease as u64 * 1000 / 3).max(100));
        let (session, owner, flag) = (session.to_string(), owner.to_string(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut conn: Option<Connection> = None;
            let mut last = std::time::Instant::now();
            while !flag.load(std::sync::atomic::Ordering::SeqCst) {
                let wait = every.saturating_sub(last.elapsed());
                if !wait.is_zero() {
                    std::thread::park_timeout(wait);
                    continue;
                }
                last = std::time::Instant::now();
                let db = match conn.as_mut() {
                    Some(db) => db,
                    None => {
                        let Ok(db) = Connection::open(&path) else {
                            return;
                        };
                        let _ = db.busy_timeout(std::time::Duration::from_secs(5));
                        let _ = db.execute_batch("PRAGMA synchronous=NORMAL;");
                        conn.insert(db)
                    }
                };
                if let Ok(0) = db.execute(
                    "UPDATE _runs SET until=unixepoch('subsec')+?3 WHERE session=?1 AND owner=?2 AND until>unixepoch('subsec')",
                    params![session, owner, lease],
                ) {
                    return;
                }
            }
        });
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Heartbeat {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

pub fn run(db: &mut Connection, session: &str, turn: i64) -> Result<Option<String>> {
    loop {
        let result = drive(db, session, turn)?;
        if result.is_some() || crate::team::delegated(session) {
            return Ok(result);
        }
        let budgets = db
            .column::<i64>("SELECT DISTINCT budget FROM _team_waits w JOIN _team_tasks t ON w.task=t.id WHERE w.turn=?", [turn])?;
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
    let mut db = store::open()?;
    crate::team::run_due(&mut db)?;
    let turns = db.tuples::<(String, i64)>(OPEN, [])?;
    let result = resume_turns(
        &mut db,
        turns
            .into_iter()
            .filter(|(session, _)| !crate::team::delegated(session)),
    );
    crate::outbox::deliver(&db)?;
    if result? {
        std::process::exit(3)
    }
    Ok(())
}

fn resume_turns(
    db: &mut Connection,
    turns: impl IntoIterator<Item = (String, i64)>,
) -> Result<bool> {
    let mut pending = false;
    let mut failure = None;
    for (session, turn) in turns {
        match run(db, &session, turn) {
            Ok(Some(answer)) => println!("{answer}"),
            Ok(None) => {
                pending = true;
                eprintln!("{session} paused");
            }
            Err(e) if e.to_string() != "session busy" => {
                eprintln!("{session}: {e}");
                failure = Some(e)
            }
            Err(_) => {
                pending = true;
                eprintln!("{session}: {}", busy(db, &session));
            }
        }
    }
    failure.map_or(Ok(pending), Err)
}
