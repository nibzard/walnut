use crate::store::Query;
use crate::{
    Result,
    sandbox::{self, Binding, Policy},
    store,
};
use rusqlite::{
    Connection, OptionalExtension,
    backup::{Backup, StepResult},
    params,
};
use std::{
    cell::Cell,
    collections::HashSet,
    time::{Duration, Instant},
};

enum Mcp<'a> {
    Recorded(i64, String),
    Live {
        session: &'a str,
        owner: &'a str,
        turn: i64,
        id: &'a str,
    },
}

fn live(db: &mut Connection, mcp: &Mcp, seq: i64, request: &str) -> Result<String> {
    let Mcp::Live {
        session,
        owner,
        turn,
        id,
    } = *mcp
    else {
        return Err("MCP calls do not run here".into());
    };
    crate::mcp::read_only(db, request)?;
    let (op, args): (String, String) = db.tuple(
        "SELECT ?1->>'operation',coalesce(json(?1->'arguments'),'{}')",
        [request],
    )?;
    if !db.is_autocommit() {
        db.execute_batch("COMMIT")?;
    }
    let token = format!("{id}-mcp-{seq}");
    let (ok, response) =
        match crate::tools::run_subcall(db, session, turn, owner, &token, &op, &args) {
            Ok(raw) => (true, raw),
            Err(e) => (false, crate::store::json_err(db, &e.to_string())?),
        };
    let tx = crate::runtime::owned(db, session, owner)?;
    tx.execute(
        "INSERT OR REPLACE INTO _wasm_effects(turn,call_id,seq,kind,request_hash,request,response,ok) VALUES(?,?,?,'host_call',?,?,?,?)",
        params![turn, id, seq, crate::sha256(request), request, response, ok],
    )?;
    tx.commit()?;
    db.execute_batch("BEGIN DEFERRED")?;
    Ok(response)
}

fn snapshot(db: &Connection) -> Result<Connection> {
    if let Some(path) = db.path().filter(|p| !p.is_empty()) {
        let copy = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        crate::store::functions(&copy)?;
        copy.busy_timeout(Duration::from_secs(5))?;
        copy.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; BEGIN DEFERRED")?;
        let _: Option<i64> = copy
            .scalar("SELECT 1 FROM sqlite_schema LIMIT 1", [])
            .optional()?;
        return Ok(copy);
    }
    let source = db.unchecked_transaction()?;
    let size: i64 = source.scalar(
        "SELECT page_count*page_size FROM pragma_page_count,pragma_page_size",
        [],
    )?;
    if size > 128 << 20 {
        return Err("replay workspace exceeds 128 MiB".into());
    }
    let mut copy = Connection::open_in_memory()?;
    crate::store::functions(&copy)?;
    if !matches!(Backup::new(&source, &mut copy)?.step(-1)?, StepResult::Done) {
        return Err("workspace busy, retry replay".into());
    }
    copy.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF")?;
    Ok(copy)
}

pub(crate) fn schema(db: &Connection) -> Result<String> {
    Ok(db.scalar("SELECT digest FROM _replay_schema", [])?)
}

fn policy(db: &Connection) -> Result<Policy> {
    Ok(Policy {
        replay: true,
        reads: true,
        destructive: false,
        delivery: false,
        max_rows: store::cfg(db, "max_rows", 50)?.clamp(0, 1000) as usize,
        max_chars: store::cfg(db, "max_chars", 8000)?.clamp(0, 64000) as usize,
        timeout: sandbox::sql_timeout(db)?.min(Duration::from_secs(2)),
    })
}

fn read(
    db: &mut Connection,
    sql: &str,
    input: Option<Binding>,
    p: Policy,
    deadline: Instant,
) -> Result<String> {
    let timeout = p
        .timeout
        .min(deadline.saturating_duration_since(Instant::now()));
    sandbox::run(db, 0, sql, Policy { timeout, ..p }, input)
}

fn lua_read(
    conn: &mut Connection,
    request: &str,
    budget: usize,
    p: Policy,
    deadline: Instant,
) -> Result<String> {
    let kind: Option<String> = conn.scalar("SELECT ?1->>'kind'", [request])?;
    match kind.as_deref() {
        Some("sql_query") => {
            let sql = store::json_text(conn, request, "$.query")?.ok_or("missing query")?;
            let params: String = conn.scalar("SELECT coalesce(?1->'params','[]')", [request])?;
            sandbox::typed_query_replay(conn, &sql, &params, budget, p, deadline)
        }
        Some("sql_read") => {
            let sql = store::json_text(conn, request, "$.query")?
                .or(store::json_text(conn, request, "$.code")?)
                .ok_or("missing query")?;
            Ok(deser_json::to_string(&read(
                conn, &sql, None, p, deadline,
            )?)?)
        }
        _ => Err("only walnut.sql_query() and read-only SQL run in Lua replay".into()),
    }
}

pub fn read_lua(db: &mut Connection, code: &str, input: &str, timeout: Duration) -> Result<String> {
    let p = policy(db)?;
    let deadline = Instant::now() + timeout;
    crate::wasm::lua::run_replay(
        db,
        code,
        Some(input),
        crate::wasm::MAX_OUTPUT,
        timeout,
        |conn, request| {
            if conn.scalar::<bool>("SELECT ?1->>'kind' IS 'clock_now'", [request])? {
                return Ok(format!(
                    "{{\"unix_ms\":{}}}",
                    jiff::Timestamp::now().as_millisecond()
                ));
            }
            lua_read(conn, request, crate::wasm::MAX_OUTPUT, p, deadline)
        },
    )
}

fn compute(
    db: &mut Connection,
    lang: &str,
    code: &str,
    input: Option<&str>,
    deadline: &Cell<Instant>,
    mcp: &Mcp,
    used: &Cell<bool>,
) -> Result<String> {
    let p = policy(db)?;
    if lang == "reads" {
        return read(db, code, input.map(Binding::Json), p, deadline.get());
    }
    if matches!(lang, "wat" | "wasm") {
        let compiled = crate::wasm::compile_wat_or_wasm(code.as_bytes())?;
        let out = crate::wasm::run_pure_json(&compiled, "run", input.unwrap_or("null"))?;
        if out.chars().count() > p.max_chars {
            return Err("replay output too large".into());
        }
        return Ok(out);
    }
    if lang == "lua" {
        let remaining = deadline.get().saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("replay timeout".into());
        }
        let budget = crate::store::cfg(db, "query_max_bytes", 33_554_432)?
            .clamp(65_536, 1_073_741_824) as usize;
        return crate::wasm::lua::run_replay(
            db,
            code,
            input,
            p.max_chars,
            remaining,
            |conn, request| lua_read(conn, request, budget, p, deadline.get()),
        );
    }
    if lang != "python" {
        return Err("replay accepts only reads, python, lua, wat and wasm".into());
    }
    let remaining = deadline.get().saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err("replay timeout".into());
    }
    let mut seq = 0;
    let mut consumed = Vec::new();
    crate::wasm::cpython::run_replay(db, code, input, p.max_chars, remaining, |conn, request| {
        let (kind, sql): (Option<String>, Option<String>) = conn.tuple(
            "SELECT ?1->>'kind', coalesce(?1->>'query', ?1->>'$.arguments.code')",
            [request],
        )?;
        match (kind.as_deref(), sql) {
            (Some("sql_read"), Some(sql)) => Ok(deser_json::to_string(&read(
                conn,
                &sql,
                None,
                p,
                deadline.get(),
            )?)?),
            (Some("host_call"), _) => {
                used.set(true);
                seq += 1;
                match mcp {
                    Mcp::Recorded(turn, call) => {
                        crate::mcp::recorded(conn, *turn, call, request, &mut consumed)
                    }
                    Mcp::Live { .. } => {
                        let t0 = Instant::now();
                        let res = live(conn, mcp, seq, request);
                        deadline.set(deadline.get() + t0.elapsed());
                        res
                    }
                }
            }
            (Some("db_query"), _) => {
                let args: String =
                    conn.scalar("SELECT coalesce(?1->'arguments', ?1)", [request])?;
                let typed = sandbox::typed(conn, &args)?;
                if !typed.readonly {
                    return Err(
                        "replay runs only reads. A replayed Python call cannot change the workspace".into(),
                    );
                }
                let timeout = p
                    .timeout
                    .min(deadline.get().saturating_duration_since(Instant::now()));
                sandbox::run_typed(conn, 0, &typed, Policy { timeout, ..p })?.response()
            }
            _ => Err(
                "only host('reads', ...), sqlite3 reads, mcp() and mcp_read() run in replay".into(),
            ),
        }
    })
}

fn original(
    db: &mut Connection,
    result: i64,
    deadline: &Cell<Instant>,
    used: &Cell<bool>,
) -> Result<(i64, String, String, String)> {
    let (turn, lang, code, call): (i64, String, String, String) = db
        .tuple(
            "SELECT e.turn,e.language,e.code,l.body->>'call_id' FROM _replay_examples e JOIN _log l ON l.id=e.id WHERE e.id=?",
            [result],
        )
        .optional()?
        .ok_or("choose a successful result from a completed turn")?;
    let recorded = Mcp::Recorded(turn, call.clone());
    Ok((
        turn,
        compute(db, &lang, &code, None, deadline, &recorded, used)?,
        crate::sha256(code.trim()),
        call,
    ))
}

#[derive(deser::Deserialize)]
pub(crate) struct Candidate {
    skill: String,
    language: String,
    code: String,
    description: String,
}

#[allow(clippy::large_enum_variant)]
pub enum Evaluation {
    Output(String),
    Checked {
        spec: String,
        schema: String,
        verification: Option<(i64, String)>,
        candidate: Candidate,
    },
}

pub fn evaluate(source: &Connection, args: &str) -> Result<Evaluation> {
    let deadline = Cell::new(Instant::now() + Duration::from_secs(10));
    let mut db = snapshot(source)?;
    let (result, proposal): (Option<i64>, Option<i64>) =
        db.tuple("SELECT ?1->>'result',?1->>'proposal'", [args])?;
    if let Some(result) = result {
        if proposal.is_some() {
            return Err("use cases to verify a proposal".into());
        }
        return Ok(Evaluation::Output(
            original(&mut db, result, &deadline, &Cell::new(false))?.1,
        ));
    }
    if store::cfg(&db, "auto_skills", 1)? == 0 {
        return Err("automatic learning is disabled".into());
    }
    let hash = schema(&db)?;
    let (spec, frozen): (String, i64) = if let Some(id) = proposal {
        db.tuple(
            "SELECT spec,frozen FROM _proposals WHERE id=? AND verified IS NULL AND schema_hash=?",
            params![id, hash],
        )
        .optional()?
        .ok_or("unknown, verified or stale proposal")?
    } else {
        (args.to_owned(), 0)
    };
    let candidate: Candidate = deser_json::from_str(&spec)?;
    if candidate.skill.is_empty()
        || candidate.skill.len() > 100
        || !candidate
            .skill
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
        || candidate.description.trim().is_empty()
        || candidate.description.chars().count() > 500
    {
        return Err("use a short skill name and a description of up to 500 characters".into());
    }
    let (training, holdout, minimum): (i64, i64, i64) =
        db.tuple("SELECT training,holdout,outputs FROM _learning_policy", [])?;
    let later = proposal.map(|_| args);
    let cases =
        db.tuples::<(i64, String, bool)>(include_str!("../sql/cases.sql"), params![spec, later])?;
    let (n,m):(i64,i64)=db.tuple("SELECT coalesce(json_array_length(?,'$.cases'),0),coalesce(json_array_length(?,'$.cases'),0)",
        params![spec,later])?;
    if cases.len() as i64 != n + m
        || !(training..=8).contains(&n)
        || (later.is_some() && !(holdout..=8).contains(&m))
    {
        return Err(format!(
            "give {training}–8 training cases or {holdout}–8 later cases as [result_id, input]"
        )
        .into());
    }
    let mut turns = HashSet::new();
    let mut inputs = HashSet::new();
    let mut sources = HashSet::new();
    let mut outputs = HashSet::new();
    let mut cached_expected = Vec::with_capacity(cases.len());
    let used = Cell::new(false);
    for (result, input, held) in &cases {
        let (turn, expected, source, call) = original(&mut db, *result, &deadline, &used)?;
        if *held && turn <= frozen {
            return Err("use a turn started after the proposal".into());
        }
        if input.len() > 32000 {
            return Err("JSON input exceeds 32000 bytes".into());
        }
        if !turns.insert(turn) || !inputs.insert(input) || !sources.insert(source) {
            return Err("use different turns, computations and inputs".into());
        }
        let actual = compute(
            &mut db,
            &candidate.language,
            &candidate.code,
            Some(input),
            &deadline,
            &Mcp::Recorded(turn, call),
            &used,
        )?;
        if actual != expected {
            return Err(format!("replay mismatch for result {result}").into());
        }
        cached_expected.push(expected);
        outputs.insert(actual);
    }
    if proposal.is_some() && (outputs.len() as i64) < minimum {
        return Err(format!("use examples with at least {minimum} different outputs").into());
    }
    Ok(Evaluation::Checked {
        spec,
        schema: hash,
        verification: proposal.map(|id| (id, args.to_owned())),
        candidate,
    })
}

impl Evaluation {
    pub fn save(self, db: &Connection, turn: i64, started: Instant) -> Result<String> {
        let (spec, hash, verification, c) = match self {
            Self::Output(output) => return Ok(output),
            Self::Checked {
                spec,
                schema,
                verification,
                candidate,
            } => (spec, schema, verification, candidate),
        };
        if schema(db)? != hash || store::cfg(db, "auto_skills", 1)? == 0 {
            return Err("workspace changed, repeat evaluation".into());
        }
        if db.scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM skills WHERE skill=?1
             UNION ALL SELECT 1 FROM _proposals WHERE skill=?1 AND verified IS NOT NULL)",
            [&c.skill],
        )? {
            return Err("choose an unused skill name".into());
        }
        let seconds = started.elapsed().as_secs_f64();
        if let Some((id, holdout)) = verification {
            db.execute(
                "INSERT INTO skills VALUES (?1,?2,?3),(?1,'description',?4)",
                params![c.skill, c.language, c.code, c.description],
            )?;
            if db.execute(
                "UPDATE _proposals SET verified=?,holdout=?,verification_seconds=?
                 WHERE id=? AND verified IS NULL AND spec=? AND schema_hash=?",
                params![turn, holdout, seconds, id, spec, hash],
            )? != 1
            {
                return Err("proposal changed, repeat evaluation".into());
            }
            Ok(format!("Verified skill {}", c.skill))
        } else {
            db.execute(
                "INSERT INTO _proposals(skill,spec,schema_hash,turn,frozen,seconds)
                 VALUES (?,?,?,?,(SELECT max(id) FROM _log),?)",
                params![c.skill, spec, hash, turn, seconds],
            )?;
            Ok(format!(
                "Proposal {} saved. Verify on a later completed turn.",
                db.last_insert_rowid()
            ))
        }
    }
}

pub fn execute(
    db: &mut Connection,
    session: &str,
    owner: &str,
    turn: i64,
    id: &str,
) -> Result<String> {
    db.execute_batch("BEGIN DEFERRED")?;
    let result = (|| {
        let (lang, code, input, hash): (String, String, String, String) = db.tuple(
            "SELECT r.language,r.code,b.input,p.schema_hash FROM _bindings b
             JOIN _skill_runs r USING(turn,call_id) JOIN _proposals p ON p.id=b.proposal
             WHERE b.turn=? AND b.call_id=?",
            params![turn, id],
        )?;
        if hash != schema(db)? {
            return Err("stale verified skill".into());
        }
        let deadline = Cell::new(Instant::now() + Duration::from_secs(10));
        let mcp = Mcp::Live {
            session,
            owner,
            turn,
            id,
        };
        compute(
            db,
            &lang,
            &code,
            Some(&input),
            &deadline,
            &mcp,
            &Cell::new(false),
        )
    })();
    if !db.is_autocommit() {
        db.execute_batch("ROLLBACK")?;
    }
    result
}
