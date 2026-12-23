use crate::store::Query;
use crate::{
    Result, local,
    sandbox::{self, Binding, Policy},
    store,
    wasm::compile::{compile_candidate, execute_artifact_cached},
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

fn accel_payload(
    db: &mut Connection,
    sql: Option<&str>,
    input: &str,
    p: Policy,
    deadline: Instant,
) -> Result<String> {
    let Some(q) = sql else {
        return Ok(input.to_owned());
    };
    let rows = read(db, q, None, p, deadline)?;
    Ok(db.scalar(
        "SELECT json_object('input', json(?1), 'rows', ?2)",
        params![input, rows],
    )?)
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
            |conn, request| {
                let kind: Option<String> = conn.scalar("SELECT ?1->>'kind'", [request])?;
                match kind.as_deref() {
                    Some("sql_query") => {
                        let sql =
                            store::json_text(conn, request, "$.query")?.ok_or("missing query")?;
                        let params: String =
                            conn.scalar("SELECT coalesce(?1->'params','[]')", [request])?;
                        sandbox::typed_query_replay(conn, &sql, &params, budget, p, deadline.get())
                    }
                    Some("sql_read") => {
                        let sql = store::json_text(conn, request, "$.query")?
                            .or(store::json_text(conn, request, "$.code")?)
                            .ok_or("missing query")?;
                        Ok(deser_json::to_string(&read(
                            conn,
                            &sql,
                            None,
                            p,
                            deadline.get(),
                        )?)?)
                    }
                    _ => Err("only walnut.sql_query() and read-only SQL run in Lua replay".into()),
                }
            },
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
        wasm: Option<crate::wasm::compile::CompiledArtifact>,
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
    let wasm = if proposal.is_some() && !used.get() && !crate::mcp::calls(&candidate.code) {
        (|| -> Result<_> {
            let Some(artifact) = compile_candidate(&candidate.language, &candidate.code)? else {
                return Ok(None);
            };
            let p = policy(&db)?;
            for ((_, input, _), expected) in cases.iter().zip(&cached_expected) {
                let rows_out = artifact
                    .sql
                    .as_deref()
                    .map(|sql| read(&mut db, sql, None, p, deadline.get()))
                    .transpose()?;
                if !matches!(
                    execute_artifact_cached(
                        &artifact.wasm,
                        artifact.sql.as_deref(),
                        artifact.has_filter,
                        rows_out.as_deref(),
                        input
                    ),
                    Ok(ref out) if out == expected
                ) {
                    return Ok(None);
                }
            }
            Ok(Some(artifact))
        })()?
    } else {
        None
    };
    Ok(Evaluation::Checked {
        spec,
        schema: hash,
        verification: proposal.map(|id| (id, args.to_owned())),
        wasm,
        candidate,
    })
}

impl Evaluation {
    pub fn save(self, db: &Connection, turn: i64, started: Instant) -> Result<String> {
        let (spec, hash, verification, wasm, c) = match self {
            Self::Output(output) => return Ok(output),
            Self::Checked {
                spec,
                schema,
                verification,
                wasm,
                candidate,
            } => (spec, schema, verification, wasm, candidate),
        };
        if schema(db)? != hash || store::cfg(db, "auto_skills", 1)? == 0 {
            return Err("workspace changed, repeat evaluation".into());
        }
        if db.scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM skills WHERE skill=?1
             UNION ALL SELECT 1 FROM _specializations WHERE skill=?1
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
            if let Some(artifact) = wasm {
                let _ =
                    crate::wasm::compile::save_artifact(db, &c.skill, &c.code, &hash, &artifact);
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

pub fn accelerate_skill(
    source: &Connection,
    skill: &str,
    language: &str,
    code: &str,
    sql: Option<&str>,
    compiled: Option<crate::wasm::compile::CompiledArtifact>,
) -> Result<String> {
    if !matches!(language, "wat" | "wasm" | "rust") {
        return Err("synthesize accelerator in wat, wasm, or rust".into());
    }
    let hash = schema(source)?;
    let (skill_lang, skill_code): (String, String) = source
        .tuple(
            "SELECT section, body FROM skills WHERE skill=? AND section IN ('reads','sql','python','lua','wat','wasm') LIMIT 1",
            [skill],
        )
        .optional()?
        .ok_or("unknown verified skill")?;
    if crate::mcp::calls(&skill_code) {
        return Err("skills that call MCP tools need live data and cannot be accelerated".into());
    }
    let (spec, holdout): (String, Option<String>) = source
        .tuple(
            "SELECT spec, holdout FROM _proposals WHERE skill=? AND verified IS NOT NULL AND schema_hash=? ORDER BY id DESC LIMIT 1",
            params![skill, hash],
        )
        .optional()?
        .ok_or("skill must be verified on the current workspace schema before acceleration")?;
    let Some(artifact) = (match compiled {
        Some(artifact) => Some(artifact),
        None => compile_candidate(language, code)?,
    }) else {
        return Err(format!("could not compile {language} accelerator for {skill}").into());
    };
    let deadline = Cell::new(Instant::now() + Duration::from_secs(15));
    let mut db = snapshot(source)?;
    let cases = db.tuples::<(i64, String, bool)>(
        include_str!("../sql/cases.sql"),
        params![spec, holdout.as_deref()],
    )?;
    if cases.is_empty() {
        return Err("missing verification cases for skill".into());
    }
    let p = policy(&db)?;
    for (i, (_, input, _)) in cases.iter().enumerate() {
        let expected = compute(
            &mut db,
            &skill_lang,
            &skill_code,
            Some(input),
            &deadline,
            &Mcp::Recorded(0, String::new()),
            &Cell::new(false),
        )?;
        let payload = accel_payload(&mut db, sql, input, p, deadline.get())?;
        let actual = crate::wasm::run_pure_json(&artifact.wasm, "run", &payload)
            .map_err(|e| format!("WASM accelerator failed parity case {}: {e}", i + 1))?;
        if actual != expected {
            return Err(format!(
                "WASM accelerator parity mismatch on case {}: got {actual}, expected {expected}",
                i + 1
            )
            .into());
        }
    }
    let stored_source = match sql {
        Some(q) => source.scalar::<String>(
            "SELECT json_object('sql', ?1, 'code', ?2)",
            params![q, code],
        )?,
        None => code.to_string(),
    };
    let accel_lang = format!("accel-{language}");
    let skill_sha = crate::sha256(&skill_code);
    let digest = crate::wasm::compile::save_entry(
        source,
        skill,
        "udf-json-v1",
        &accel_lang,
        &skill_sha,
        Some(&stored_source),
        &hash,
        &artifact.wasm,
    )?;
    Ok(format!("accelerated {skill} ({accel_lang}) -> {digest}"))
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
        let (skill, lang, code, input, hash): (String, String, String, String, String) = db.tuple(
            "SELECT r.skill,r.language,r.code,b.input,p.schema_hash FROM _bindings b
             JOIN _skill_runs r USING(turn,call_id) JOIN _proposals p ON p.id=b.proposal
             WHERE b.turn=? AND b.call_id=?",
            params![turn, id],
        )?;
        if hash != schema(db)? {
            return Err("stale verified skill".into());
        }
        let deadline = Cell::new(Instant::now() + Duration::from_secs(10));
        let source_sha = crate::sha256(&code);
        let compiled: Option<(Vec<u8>, String, Option<String>)> = db
            .tuple(
                "SELECT wasm, source_lang, source FROM _wasm_artifacts
                 WHERE name=? AND schema_hash=? AND source_sha256=?",
                params![skill, hash, source_sha],
            )
            .optional()?;
        if let Some((wasm, source_lang, stored_source)) =
            compiled.filter(|_| !crate::mcp::calls(&code))
        {
            if source_lang.starts_with("accel-") {
                let sql_opt = stored_source
                    .as_deref()
                    .and_then(|s| crate::store::json_text(db, s, "$.sql").ok().flatten());
                let payload = match sql_opt.as_deref() {
                    Some(q) => {
                        let p = policy(db)?;
                        accel_payload(db, Some(q), &input, p, deadline.get()).ok()
                    }
                    None => Some(input.clone()),
                };
                if let Some(p) = payload
                    && let Ok(out) = crate::wasm::run_pure_json(&wasm, "run", &p)
                {
                    return Ok(out);
                }
            } else {
                let plan = if source_lang == "python-tier2" {
                    crate::wasm::compile::parse_python_sql_tier2(&code)
                } else {
                    None
                };
                let has_filter = plan
                    .as_ref()
                    .is_some_and(crate::wasm::compile::Tier2Plan::has_filter);
                let sql = plan.as_ref().map(|p| p.sql.as_str());
                let rows_out = match sql {
                    Some(q) => Some(read(db, q, None, policy(db)?, deadline.get())?),
                    None => None,
                };
                if let Ok(out) = crate::wasm::compile::execute_artifact_cached(
                    &wasm,
                    sql,
                    has_filter,
                    rows_out.as_deref(),
                    &input,
                ) {
                    return Ok(out);
                }
            }
        }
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

pub fn query(db: &mut Connection, sql: &str, value: Option<i64>) -> Result<String> {
    let p = policy(db)?;
    let deadline = Instant::now() + p.timeout;
    read(db, sql, value.map(Binding::Integer), p, deadline)
}

pub fn observe(db: &Connection, turn: i64, result: i64, query: &str) -> Result<()> {
    let sql = query.trim();
    let sql = sql.strip_suffix(';').unwrap_or(sql);
    static DRAFT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?is)^select\b.*\bfrom\s+[a-zA-Z]").unwrap()
    });
    if sql.chars().count() > 4000
        || [";", "'", "\"", "--", "/*"].iter().any(|m| sql.contains(m))
        || !DRAFT.is_match(sql)
    {
        return Ok(());
    }
    let draft: i64 = db.scalar(
        "INSERT INTO _team_drafts(turn,result,query) VALUES (?,?,?)
         ON CONFLICT(query) DO UPDATE SET result=excluded.result,turn=excluded.turn RETURNING id",
        params![turn, result, sql],
    )?;
    db.execute(
        "INSERT OR IGNORE INTO _team_reuse VALUES (?,?)",
        [draft, turn],
    )?;
    static POLICY_REGEX: std::sync::Mutex<Option<(String, Option<regex::Regex>)>> =
        std::sync::Mutex::new(None);
    let pattern: Option<String> = db.scalar("SELECT pattern FROM _learning_policy", [])?;
    let rule = pattern.and_then(|pattern| {
        let mut cache = crate::store::lock(&POLICY_REGEX);
        if let Some((cached, compiled)) = cache.as_ref()
            && *cached == pattern
        {
            return compiled.clone();
        }
        let compiled = regex::RegexBuilder::new(&pattern)
            .size_limit(1 << 20)
            .build()
            .ok();
        *cache = Some((pattern, compiled.clone()));
        compiled
    });
    if let Some(rule) = rule
        && let Some(c) = rule.captures(sql)
        && let (Some(table), Some(number)) = (c.get(1), c.get(2))
        && sql[number.end()..].trim().is_empty()
        && let Ok(value) = number.as_str().parse::<i64>()
    {
        let prefix = sql[..number.start()]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        db.execute(
            "INSERT OR REPLACE INTO _read_examples SELECT ?,?,?,?,name,sql FROM sqlite_schema
             WHERE name=? COLLATE NOCASE AND type='table' AND sql NOT LIKE 'CREATE VIRTUAL%'",
            params![
                draft,
                turn,
                format!("{prefix} :value"),
                value,
                table.as_str()
            ],
        )?;
    }
    Ok(())
}

fn finished(text: &str) -> String {
    text.replace("{finished}", include_str!("../sql/finished.sql"))
}

pub fn learn(db: &mut Connection, turn: i64) -> Result<()> {
    db.execute(include_str!("../sql/retire.sql"), [])?;
    let pair: Option<(String, String, String, i64, i64, String, i64, String, i64)> = db
        .tuple(&finished(include_str!("../sql/examples.sql")), [turn])
        .optional()?;
    if let Some((template, source, ddl, first, second, original, a, other, b)) = pair {
        let digest = crate::sha256(format!("{template}\0{ddl}"));
        let base = format!("{}-filter-{digest:.12}", local::clip(&source, 30));
        let name: String = db.scalar(include_str!("../sql/available.sql"), [base])?;
        let fresh = [0, 1, -1].into_iter().find(|v| *v != a && *v != b).unwrap();
        let prefix = original
            .trim_end()
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .trim_end_matches('-');
        let alternate = format!("{prefix}{fresh}");
        let start = Instant::now();
        let deadline = start + Duration::from_millis(200);
        let p = policy(db)?;
        let matches = [(original, a), (other, b), (alternate, fresh)]
            .into_iter()
            .all(|(query, value)| {
                let expected = read(db, &query, None, p, deadline);
                let actual = read(db, &template, Some(Binding::Integer(value)), p, deadline);
                matches!((expected,actual),(Ok(x),Ok(y)) if x==y)
            });
        if matches {
            db.execute(
                "INSERT INTO skills VALUES (?1,'reads',?2),(?1,'description',?3)",
                params![
                    name,
                    template,
                    format!("Append one integer to the skill name for :value. {template}")
                ],
            )?;
            db.execute(
                "INSERT INTO _specializations VALUES(?,?,?,?,?,?,?,3,?,NULL)",
                params![
                    name,
                    template,
                    source,
                    ddl,
                    first,
                    second,
                    turn,
                    start.elapsed().as_secs_f64()
                ],
            )?;
            db.execute(
                "UPDATE _team_drafts SET promoted=? WHERE id IN
                 (SELECT draft FROM _read_examples WHERE template=? AND ddl=?) AND promoted IS NULL",
                params![name,template,ddl],
            )?;
        }
    }
    static FROM: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\bfrom\s+([a-z][a-z0-9_]*)").unwrap());
    let drafts =
        db.tuples::<(i64, String)>(&finished(include_str!("../sql/repeated.sql")), [turn])?;
    for (id, query) in drafts {
        let Some(table) = FROM.captures(&query).map(|c| c[1].to_lowercase()) else {
            continue;
        };
        let name = format!(
            "{}-query-{:.12}",
            local::clip(&table, 30),
            crate::sha256(&query)
        );
        if db.execute(
            "INSERT INTO skills SELECT ?1,'reads',?2 WHERE NOT EXISTS(SELECT 1 FROM skills WHERE skill=?1)",
            params![name,query],
        )?==1 {
            db.execute("UPDATE _team_drafts SET promoted=? WHERE id=?",params![name,id])?;
        }
    }
    db.execute(include_str!("../sql/query-checks.sql"), [turn])?;
    Ok(())
}
