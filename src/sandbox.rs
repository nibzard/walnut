use crate::store::Query;
use crate::{Result, undo};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rusqlite::{
    Connection,
    hooks::{AuthAction, AuthAction::*, AuthContext, Authorization},
    types::ValueRef,
};
use std::{
    ffi::CString,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub struct Policy {
    pub replay: bool,
    pub destructive: bool,
    pub delivery: bool,
    pub reads: bool,
    pub max_rows: usize,
    pub max_chars: usize,
    pub timeout: Duration,
}

impl Policy {
    fn read_only(max_rows: usize, max_chars: usize, timeout: Duration) -> Self {
        Self {
            replay: false,
            destructive: false,
            delivery: false,
            reads: true,
            max_rows,
            max_chars,
            timeout,
        }
    }
}

fn stopped(error: Box<dyn std::error::Error>, deadline: Instant) -> Box<dyn std::error::Error> {
    if Instant::now() >= deadline && !crate::runtime::interrupted() {
        "SQL timeout".into()
    } else {
        error
    }
}

pub fn sql_timeout(db: &Connection) -> Result<Duration> {
    let seconds: f64 = db.scalar(
        "SELECT coalesce((SELECT CAST(v AS REAL) FROM _config WHERE k='sql_timeout'),10)",
        [],
    )?;
    Duration::try_from_secs_f64(seconds)
        .map_err(|_| "sql_timeout must be a nonnegative number of seconds".into())
}

fn public(name: &str) -> bool {
    !name.starts_with('_') && !name.eq_ignore_ascii_case("outbox")
}

#[derive(Clone, Default)]
struct Actions {
    created: Vec<String>,
    virtual_ddl: bool,
    lost: Vec<String>,
    destructive: bool,
    write: bool,
    outbox: bool,
    ddl: Vec<String>,
    denied: Option<String>,
}

fn authorize(ctx: AuthContext, p: Policy, prefix: &str, a: &mut Actions) -> Authorization {
    if allowed(ctx, p, prefix, a) {
        return Authorization::Allow;
    }
    let message = match ctx.action {
        Read {table_name,..} if table_name.eq_ignore_ascii_case("_artifacts") =>
            "cannot read _artifacts in this SQL scope. List the artifacts with request('list_artifacts', {})".into(),
        Read {table_name,column_name} => format!("cannot read {table_name}.{column_name} in this SQL scope. Use a permitted table"),
        _ if p.replay => "operation unavailable during replay. Use a read of public data".into(),
        Insert {table_name} | Update {table_name,..} | Delete {table_name} if p.reads =>
            format!("cannot write {table_name} in read mode. Use sql for permitted changes"),
        Insert {table_name} if table_name.eq_ignore_ascii_case("outbox") && !p.delivery =>
            "cannot queue delivery. Start a new turn with --allow-delivery".into(),
        Update {table_name,..} | Delete {table_name} | Insert {table_name}
            if table_name.eq_ignore_ascii_case("outbox") =>
                "cannot change outbox in SQL. A turn can only add a pending delivery with --allow-delivery".into(),
        Update {table_name,..} | Delete {table_name} | Insert {table_name} =>
            format!("cannot write protected table {table_name}. Use the workspace command for this operation"),
        DropIndex {index_name,..} if !p.destructive && !index_name.starts_with('_') =>
            format!("cannot drop index {index_name}. Start a new turn with --allow-destructive"),
        DropView {view_name} if !p.destructive && !view_name.starts_with('_') =>
            format!("cannot drop view {view_name}. Start a new turn with --allow-destructive"),
        _ if p.reads => "operation unavailable in read mode. Use a permitted SELECT query".into(),
        DropTable {table_name} if !p.destructive && !table_name.starts_with('_') && !table_name.eq_ignore_ascii_case("outbox") =>
            format!("cannot drop table {table_name}. Start a new turn with --allow-destructive"),
        AlterTable {table_name,..} if !p.destructive && !table_name.starts_with('_') && !table_name.eq_ignore_ascii_case("outbox") =>
            format!("cannot alter table {table_name}. Start a new turn with --allow-destructive"),
        Transaction {..} | Savepoint {..} =>
            "cannot open or change a transaction in workspace SQL. Walnut commits each effect as one transaction".into(),
        CreateTrigger {trigger_name,..} =>
            format!("cannot create trigger {trigger_name}. A trigger is not available in workspace SQL"),
        Analyze {..} | Reindex {..} =>
            "cannot run ANALYZE or REINDEX in workspace SQL. The owner can run it with walnut sql".into(),
        _ => "operation unavailable in workspace SQL. Use a supported workspace command".into(),
    };
    a.denied.get_or_insert(message);
    Authorization::Deny
}

fn allowed(ctx: AuthContext, p: Policy, prefix: &str, a: &mut Actions) -> bool {
    if ctx.accessor.is_some_and(|s| s.starts_with(prefix)) {
        return true;
    }
    if ctx.database_name == Some("temp") {
        let changing = !a.ddl.is_empty();
        return match ctx.action {
            DropTempTrigger {
                trigger_name,
                table_name,
            } => {
                trigger_name.starts_with(prefix)
                    && a.ddl.iter().any(|t| t.eq_ignore_ascii_case(table_name))
            }
            Read { table_name, .. } | Update { table_name, .. } | Delete { table_name } => {
                changing && table_name.eq_ignore_ascii_case("sqlite_temp_master")
            }
            _ => false,
        };
    }
    let mut create = |kind: &str, name: &str| {
        if !a.virtual_ddl {
            a.created
                .push(format!("DROP {kind} IF EXISTS {}", undo::ident(name)));
        }
        public(name)
    };
    match ctx.action {
        Select | Recursive => true,
        Read { table_name, .. } if p.replay => {
            public(table_name)
                && !table_name.eq_ignore_ascii_case("skills")
                && !(table_name.len() >= 7
                    && table_name.as_bytes()[..7].eq_ignore_ascii_case(b"sqlite_"))
        }
        Read { table_name, .. } => {
            !table_name.starts_with('_')
                || matches!(
                    table_name,
                    "_log"
                        | "_usage"
                        | "_config"
                        | "_inputs"
                        | "_decisions"
                        | "_skill_runs"
                        | "_skill_inputs"
                        | "_usage_turns"
                        | "_specializations"
                        | "_proposals"
                        | "_proposal_states"
                        | "_replay_schema"
                        | "_replay_examples"
                        | "_executions"
                        | "_bindings"
                        | "_wasm_artifacts"
                        | "_wasm_branches"
                        | "_team_evidence"
                        | "_team_ratings"
                        | "_team_agents"
                        | "_team_tasks"
                        | "_team_budgets"
                        | "_team_dependencies"
                        | "_team_messages"
                        | "_team_events"
                        | "_team_subscriptions"
                        | "_team_facts"
                        | "_team_reviews"
                        | "_mcp_servers"
                        | "_mcp_tools"
                        | "_mcp_resources"
                        | "_mcp_chats"
                        | "_mcp_delegates"
                        | "_mcp_prompts"
                )
        }
        Function { function_name } => !function_name.eq_ignore_ascii_case("load_extension"),
        Pragma { pragma_name, .. } if !p.replay => matches!(
            pragma_name,
            "table_info"
                | "table_xinfo"
                | "table_list"
                | "index_list"
                | "index_info"
                | "index_xinfo"
                | "foreign_key_list"
                | "data_version"
        ),
        _ if p.reads => false,
        Insert { table_name } => {
            a.write = true;
            let outbox = table_name.eq_ignore_ascii_case("outbox");
            a.outbox |= outbox;
            public(table_name) || p.delivery && outbox
        }
        Update { table_name, .. } | Delete { table_name } => {
            if table_name != "sqlite_master" && table_name != "sqlite_schema" {
                a.destructive = true;
                a.write = true;
            }
            public(table_name)
        }
        CreateVtable {
            table_name,
            module_name,
        }
        | DropVtable {
            table_name,
            module_name,
        } => {
            if !p.destructive || !public(table_name) || !module_name.eq_ignore_ascii_case("fts5") {
                return false;
            }
            if matches!(ctx.action, CreateVtable { .. }) {
                create("TABLE", table_name);
            } else {
                a.lost.push(table_name.into());
            }
            a.virtual_ddl = true;
            true
        }
        CreateTable { table_name } => create("TABLE", table_name),
        CreateView { view_name } => create("VIEW", view_name),
        CreateIndex {
            index_name,
            table_name,
        } => {
            public(table_name)
                && (index_name.starts_with("sqlite_autoindex_") || create("INDEX", index_name))
        }
        DropTable { table_name } | AlterTable { table_name, .. } => {
            if !a.virtual_ddl {
                a.lost.push(table_name.into());
            }
            let allowed = p.destructive && public(table_name);
            if allowed {
                a.ddl.push(table_name.to_ascii_lowercase());
            }
            allowed
        }
        DropView { view_name } => p.destructive && public(view_name),
        DropIndex {
            index_name,
            table_name,
        } => p.destructive && public(index_name) && public(table_name),
        DropTrigger {
            trigger_name,
            table_name,
        } => p.destructive && public(trigger_name) && public(table_name),
        Reindex { index_name } => public(index_name),
        _ => false,
    }
}

fn cell(v: ValueRef) -> String {
    match v {
        ValueRef::Null => "NULL".into(),
        ValueRef::Integer(n) => n.to_string(),
        ValueRef::Real(n) => format!("{n:?}"),
        ValueRef::Blob(b) => format!("<{} bytes>", b.len()),
        ValueRef::Text(s) => String::from_utf8_lossy(s)
            .replace('\\', "\\\\")
            .replace('\t', "\\t")
            .replace('\n', "\\n"),
    }
}

enum StatementOutput {
    Empty,
    Mutation,
    Rows(String),
}

#[derive(Clone, Copy)]
pub enum Binding<'a> {
    Integer(i64),
    Json(&'a str),
}

fn query(
    turn: i64,
    db: &Connection,
    sql: &str,
    p: Policy,
    input: Option<Binding<'_>>,
    bound: &mut bool,
    verify: bool,
) -> Result<StatementOutput> {
    use rusqlite::fallible_iterator::FallibleIterator;
    let Some(mut stmt) = rusqlite::Batch::new(db, sql).next()? else {
        return Ok(StatementOutput::Empty);
    };
    let n = stmt.column_count();
    let mut out = stmt.column_names().collect::<Vec<_>>().join("\t");
    let count = stmt.parameter_count();
    let first = stmt.parameter_name(1);
    let mut rows = match input {
        None if p.reads && !p.replay && count == 1 && first == Some(":turn") => {
            stmt.query([turn])?
        }
        Some(Binding::Integer(value))
            if p.reads
                && !p.replay
                && count == 2
                && stmt.parameter_index(":turn")?.is_some()
                && stmt.parameter_index(":value")?.is_some() =>
        {
            *bound = true;
            stmt.query(rusqlite::named_params! {":turn":turn,":value":value})?
        }
        Some(Binding::Json(json)) if p.reads && count == 1 && first == Some(":input") => {
            *bound = true;
            stmt.query([json])?
        }
        Some(Binding::Integer(value)) if p.reads && count == 1 && first == Some(":value") => {
            *bound = true;
            stmt.query([value])?
        }
        Some(_) if p.reads && count == 0 => stmt.query([])?,
        None if p.reads && first == Some(":value") => {
            return Err("append one integer to the skill name".into());
        }
        Some(Binding::Json(_)) => return Err("bind JSON with :input".into()),
        Some(_) => return Err("expected one :value parameter in a read skill".into()),
        None => stmt.query([])?,
    };
    if verify {
        if n != 1 {
            return Err("verification requires one column".into());
        }
        let row = rows.next()?.ok_or("verification returned no rows")?;
        let passed = match row.get_ref(0)? {
            ValueRef::Integer(value) => value != 0,
            ValueRef::Real(value) => value != 0.0,
            _ => false,
        };
        if !passed {
            return Err("verification requires a nonzero numeric result".into());
        }
        if rows.next()?.is_some() {
            return Err("verification requires one row".into());
        }
        return Ok(StatementOutput::Rows("1".into()));
    }
    let mut count = 0;
    let mut chars = out.chars().count();
    while let Some(row) = rows.next()? {
        if count == p.max_rows {
            if p.replay {
                return Err("replay rejected truncated data".into());
            }
            out.push_str(&format!(
                "\n… more than {count} rows: LIMIT/OFFSET or a narrower WHERE"
            ));
            break;
        }
        let before = out.len();
        out.push('\n');
        for i in 0..n {
            if i != 0 {
                out.push('\t')
            }
            out.push_str(&cell(row.get_ref(i)?));
        }
        chars += out[before..].chars().count();
        count += 1;
        if chars > p.max_chars {
            if p.replay {
                return Err("replay rejected truncated data".into());
            }
            let note = format!(
                "\n… cut at {} characters: fewer columns, or substr()",
                p.max_chars
            );
            let len =
                crate::local::clip(&out, p.max_chars.saturating_sub(note.chars().count())).len();
            out.truncate(len);
            out.push_str(&note);
            break;
        }
    }
    Ok(if n == 0 {
        StatementOutput::Mutation
    } else if count == 0 {
        StatementOutput::Rows("(no rows)".into())
    } else {
        StatementOutput::Rows(out)
    })
}

const TRIGGERS: rusqlite::config::DbConfig =
    rusqlite::config::DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER;

fn written(db: &mut Connection, sql: &str) -> Result<Vec<String>> {
    use rusqlite::fallible_iterator::FallibleIterator;
    let tables = Arc::new(Mutex::new(Vec::new()));
    let seen = tables.clone();
    db.authorizer(Some(move |ctx: AuthContext<'_>| {
        if ctx.database_name.is_none_or(|d| d == "main") {
            match ctx.action {
                Insert { table_name } | Update { table_name, .. } | Delete { table_name } => {
                    seen.lock().unwrap().push(table_name.to_string())
                }
                _ => (),
            }
        }
        Authorization::Allow
    }))?;
    db.set_db_config(TRIGGERS, true)?;
    let prepared = rusqlite::Batch::new(db, sql).next().map(|_| ());
    db.set_db_config(TRIGGERS, false)?;
    db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    drop(prepared);
    let mut names = std::mem::take(&mut *tables.lock().unwrap());
    names.sort();
    names.dedup();
    Ok(names)
}

fn data(name: &str) -> bool {
    public(name) && !name.starts_with("sqlite_")
}

fn removes(action: AuthAction<'_>) -> bool {
    match action {
        Delete { table_name } => data(table_name),
        DropTable { table_name }
        | DropVtable { table_name, .. }
        | AlterTable { table_name, .. } => public(table_name),
        DropView { view_name } => public(view_name),
        DropIndex {
            index_name,
            table_name,
        } => public(index_name) && public(table_name),
        DropTrigger {
            trigger_name,
            table_name,
        } => public(trigger_name) && public(table_name),
        _ => false,
    }
}

pub fn destructive(db: &mut Connection, sql: &str) -> Result<bool> {
    use rusqlite::fallible_iterator::FallibleIterator;
    let hit = Arc::new(Mutex::new(false));
    let seen = hit.clone();
    db.authorizer(Some(move |ctx: AuthContext<'_>| {
        if removes(ctx.action) {
            *seen.lock().unwrap() = true;
        }
        Authorization::Allow
    }))?;
    let mut batch = rusqlite::Batch::new(db, sql);
    while let Ok(Some(statement)) = batch.next() {
        drop(statement);
    }
    db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    Ok(*hit.lock().unwrap())
}

pub fn run(
    db: &mut Connection,
    turn: i64,
    sql: &str,
    p: Policy,
    input: Option<Binding<'_>>,
) -> Result<String> {
    run_sql(db, turn, sql, p, input, false)
}

pub fn verify(db: &mut Connection, turn: i64, sql: &str) -> Result<()> {
    let policy = Policy::read_only(1, 1000, Duration::from_secs(2));
    run_sql(db, turn, sql, policy, None, true).map(|_| ())
}

fn run_sql(
    db: &mut Connection,
    turn: i64,
    sql: &str,
    p: Policy,
    input: Option<Binding<'_>>,
    verify: bool,
) -> Result<String> {
    crate::wasm::sync_registry(db)?;
    let branch = p.delivery && crate::wasm::branch::is_branch(db);
    let p = Policy {
        delivery: p.delivery && !branch,
        ..p
    };
    const DIRTY: &str = "SELECT count(*) FROM outbox WHERE NOT (status='pending' AND attempts=0 AND error IS NULL AND claim IS NULL AND claimed_until IS NULL)";
    let deadline = Instant::now()
        .checked_add(p.timeout)
        .ok_or("invalid timeout")?;
    let mut undo = if p.reads {
        None
    } else {
        Some(undo::Undo::new(db, turn, p.destructive)?)
    };
    let mut bound = false;
    let mut size = 0;
    let mut start = 0;
    let mut outputs = Vec::new();
    let mut warnings = Vec::new();
    for end in sql
        .match_indices(';')
        .map(|(i, _)| i + 1)
        .chain([sql.len()])
    {
        let part = &sql[start..end];
        let c = CString::new(part)?;
        if end != sql.len() && unsafe { rusqlite::ffi::sqlite3_complete(c.as_ptr()) } == 0 {
            continue;
        }
        start = end;
        if part.trim().is_empty() {
            continue;
        }
        if crate::runtime::interrupted() {
            return Err("interrupted".into());
        }
        if Instant::now() >= deadline {
            return Err("SQL timeout".into());
        }
        let version = |db: &Connection| db.scalar::<i64>("PRAGMA schema_version", []);
        let before = if p.reads { 0 } else { version(db)? };
        if let Some(undo) = undo.as_mut() {
            let tables = written(db, part)?;
            undo.cover(db, &tables)?;
        }
        let changes = db.total_changes();
        let dirty = if p.delivery {
            db.scalar::<i64>(DIRTY, [])?
        } else {
            0
        };
        let trusted = undo
            .as_ref()
            .map_or_else(|| "\0".to_string(), |u| u.prefix().to_string());
        let (result, a) = guarded(db, p, &trusted, deadline, |db| {
            db.set_db_config(TRIGGERS, true)?;
            let result = query(turn, db, part, p, input, &mut bound, verify);
            db.set_db_config(TRIGGERS, false)?;
            result
        })?;
        if branch && a.outbox && result.is_err() {
            return Err("a branch cannot queue deliveries; queue them in the main workspace after the merge".into());
        }
        if let Some(message) = &a.denied {
            return Err(message.clone().into());
        }
        let output = result.map_err(|e| stopped(e, deadline))?;
        if p.delivery && a.outbox && db.scalar::<i64>(DIRTY, [])? != dirty {
            return Err("new outbox rows must be pending with no attempts, error or claim".into());
        }
        if a.destructive && !p.destructive && changes != db.total_changes() {
            return Err("this turn needs --allow-destructive permission".into());
        }
        if !p.reads && before != version(db)? {
            for inverse in &a.created {
                undo::record(db, turn, inverse)?;
            }
            warnings.extend(a.lost.iter().cloned());
            if let Some(undo) = undo.as_mut() {
                undo.reset(db)?;
            }
        }
        let changed = if a.write && changes != db.total_changes() {
            db.changes()
        } else {
            0
        };
        let output = match output {
            StatementOutput::Empty => continue,
            StatementOutput::Rows(text) => text,
            StatementOutput::Mutation => format!("ok, {changed} rows changed"),
        };
        if verify && !outputs.is_empty() {
            return Err("verification requires one query".into());
        }
        if p.reads {
            let item = format!("[{}] {output}", outputs.len() + 1);
            size += item.chars().count();
            outputs.push(item);
            if size >= p.max_chars {
                return Err("combined output too large, narrow the queries or use LIMIT".into());
            }
        } else {
            outputs.clear();
            outputs.push(output)
        }
    }
    if matches!(input, Some(Binding::Json(_))) && !bound {
        return Err("use :input for the JSON argument".into());
    }
    if input.is_some() && !bound {
        return Err("only reads skills with :value accept an integer".into());
    }
    if outputs.is_empty() {
        return Err("empty SQL".into());
    }
    if !warnings.is_empty() {
        outputs.push(format!("(not undoable: {})", warnings.join(", ")))
    }
    Ok(outputs.join("\n"))
}

fn guarded<T>(
    db: &mut Connection,
    p: Policy,
    trusted: &str,
    deadline: Instant,
    run: impl FnOnce(&mut Connection) -> Result<T>,
) -> Result<(Result<T>, Actions)> {
    let actions = Arc::new(Mutex::new(Actions::default()));
    let seen = actions.clone();
    let trusted = trusted.to_string();
    db.authorizer(Some(move |ctx: AuthContext<'_>| {
        authorize(ctx, p, &trusted, &mut seen.lock().unwrap())
    }))?;
    db.progress_handler(
        10000,
        Some(move || crate::runtime::interrupted() || Instant::now() >= deadline),
    )?;
    let result = run(db);
    db.progress_handler(0, None::<fn() -> bool>)?;
    db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    let actions = actions.lock().unwrap();
    Ok((result, actions.clone()))
}

pub fn decision_inputs(
    db: &mut Connection,
    sql: &str,
) -> Result<Vec<(rusqlite::types::Value, String)>> {
    use rusqlite::{fallible_iterator::FallibleIterator, types::Value};
    let timeout = sql_timeout(db)?;
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or("invalid timeout")?;
    let policy = Policy::read_only(100, 50000, timeout);
    let (result, a) = guarded(db, policy, "\0", deadline, |db| {
        let mut batch = rusqlite::Batch::new(db, sql);
        let mut stmt = batch.next()?.ok_or("select an ID and text")?;
        if batch.next()?.is_some() || stmt.column_count() != 2 || !stmt.readonly() {
            return Err("select an ID and text in one query".into());
        }
        let mut rows = stmt.query([])?;
        let mut inputs = Vec::new();
        while let Some(row) = rows.next()? {
            if inputs.len() == 100 {
                return Err("limit each batch to 100 rows".into());
            }
            let item: Value = row.get(0)?;
            let text: String = row.get(1)?;
            if !matches!(item, Value::Text(_) | Value::Integer(_)) || text.chars().count() > 50000 {
                return Err("use integer or text IDs and text up to 50000 characters".into());
            }
            inputs.push((item, text))
        }
        Ok(inputs)
    })?;
    if let Some(message) = a.denied {
        return Err(message.into());
    }
    result.map_err(|e| stopped(e, deadline))
}

struct Parameter {
    name: Option<String>,
    value: rusqlite::types::Value,
}

fn parameters(db: &Connection, params: &str) -> Result<Vec<Parameter>> {
    use rusqlite::types::Value;
    let style: String = db.scalar("SELECT coalesce(json_type(?1),'array')", [params])?;
    if style != "array" && style != "object" {
        return Err("params must be a list, a tuple, or a dictionary".into());
    }
    let items: Vec<(Option<String>, String, Value, i64)> = db.tuples(
        "SELECT CASE json_type(?1) WHEN 'object' THEN je.key END, je.type, je.value, CASE WHEN je.type='object' THEN (SELECT count(*) FROM json_each(je.value)) ELSE 0 END
         FROM json_each(?1) je ORDER BY je.key",
        [params],
    )?;
    let mut out = Vec::with_capacity(items.len());
    for (name, kind, value, keys) in items {
        let label = name.clone().unwrap_or_else(|| out.len().to_string());
        let value = match kind.as_str() {
            "null" => Value::Null,
            "true" => Value::Integer(1),
            "false" => Value::Integer(0),
            "integer" if matches!(value, Value::Integer(_)) => value,
            "real" if matches!(value, Value::Real(n) if n.is_finite()) => value,
            "text" if matches!(value, Value::Text(_)) => value,
            "object" if keys == 1 => {
                let Value::Text(json) = &value else {
                    return Err(format!(
                        "parameter {label}: use an integer, a number, text, bytes, or null"
                    )
                    .into());
                };
                let text: Option<String> = db.scalar(
                    "SELECT CASE json_type(?1,'$.b') WHEN 'text' THEN json_extract(?1,'$.b') END",
                    [json],
                )?;
                Value::Blob(
                    STANDARD
                        .decode(text.ok_or_else(|| {
                            format!("parameter {label}: send bytes as {{\"b\": base64}}")
                        })?)
                        .map_err(|_| format!("parameter {label}: bytes must be base64 text"))?,
                )
            }
            "integer" | "real" => {
                return Err(
                    format!("parameter {label} is too large for SQLite. Pass it as text").into(),
                );
            }
            _ => {
                return Err(format!(
                    "parameter {label}: use an integer, a number, text, bytes, or null"
                )
                .into());
            }
        };
        out.push(Parameter { name, value });
    }
    Ok(out)
}

fn bind(stmt: &mut rusqlite::Statement<'_>, params: &[Parameter]) -> Result<()> {
    let count = stmt.parameter_count();
    let named = params.first().is_some_and(|p| p.name.is_some());
    if !named && params.len() != count {
        return Err(format!(
            "the statement has {count} parameters and params has {}",
            params.len()
        )
        .into());
    }
    let mut bound = vec![false; count + 1];
    for (position, p) in params.iter().enumerate() {
        let index = match &p.name {
            None => position + 1,
            Some(name) => {
                let mut found = None;
                for prefix in [":", "@", "$"] {
                    if let Some(index) = stmt.parameter_index(&format!("{prefix}{name}"))? {
                        found = Some(index);
                        break;
                    }
                }
                found.ok_or_else(|| format!("the statement has no parameter {name}"))?
            }
        };
        stmt.raw_bind_parameter(index, p.value.clone())?;
        bound[index] = true;
    }
    if named {
        for (index, is_bound) in bound.iter().enumerate().skip(1) {
            if !is_bound {
                return Err(match stmt.parameter_name(index) {
                    Some(name) => format!("params has no value for {name}").into(),
                    None => "the statement mixes ? and named parameters. Use one style".into(),
                });
            }
        }
    }
    Ok(())
}

fn over_budget(budget: usize) -> Box<dyn std::error::Error> {
    format!("the result needs more than {budget} bytes in Python memory, the limit of query_max_bytes. Use LIMIT with OFFSET, a narrower WHERE, or shorter columns. The owner can change the limit with walnut config query_max_bytes").into()
}

pub fn typed_query(db: &mut Connection, sql: &str, params: &str, budget: usize) -> Result<String> {
    use rusqlite::fallible_iterator::FallibleIterator;
    let params = parameters(db, params)?;
    let timeout = sql_timeout(db)?;
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or("invalid timeout")?;
    let (result, a) = guarded(
        db,
        Policy::read_only(1, 1, timeout),
        "\0",
        deadline,
        |db| -> Result<String> {
            let mut batch = rusqlite::Batch::new(db, sql);
            let Some(first) = batch.next()? else {
                return Err("walnut.query needs one SELECT statement".into());
            };
            if !first.readonly() {
                return Err(
                    "walnut.query reads only. Change the workspace with host('sql', {'code': SQL})"
                        .into(),
                );
            }
            drop(first);
            if batch.next()?.is_some() {
                return Err("use one statement in each walnut.query call".into());
            }
            let mut stmt = rusqlite::Batch::new(db, sql)
                .next()?
                .ok_or("walnut.query needs one SELECT statement")?;
            bind(&mut stmt, &params)?;
            let names: Vec<String> = stmt
                .column_names()
                .enumerate()
                .map(|(i, name)| match name.strip_prefix(&[':', '@', '$'][..]) {
                    Some(name) => name.to_string(),
                    None if name.starts_with('?') => format!("column{}", i + 1),
                    None => name.to_string(),
                })
                .collect();
            for (i, name) in names.iter().enumerate() {
                if names[..i].contains(name) {
                    return Err(format!(
                        "two columns are named {name}. Use AS to give each column a distinct name"
                    )
                    .into());
                }
            }
            let width = names.len();
            let mut out = String::from("{\"columns\":[");
            for (i, name) in names.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&deser_json::to_string(name)?);
            }
            out.push_str("],\"rows\":[");
            let mut used = 400 + 32 * width + names.iter().map(|n| n.len()).sum::<usize>();
            let mut rows = stmt.raw_query();
            let mut first = true;
            while let Some(row) = rows.next()? {
                out.push_str(if first { "[" } else { ",[" });
                first = false;
                used += 280 + 24 * width;
                for (i, name) in names.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    let start = out.len();
                    let cell = row.get_ref(i)?;
                    let heap = match cell {
                        ValueRef::Null => {
                            out.push_str("null");
                            8
                        }
                        ValueRef::Integer(value) => {
                            out.push_str(&value.to_string());
                            32
                        }
                        ValueRef::Real(value) => {
                            if !value.is_finite() {
                                return Err(format!("column {} holds an infinite or undefined number, and JSON cannot carry it. Use CAST({} AS TEXT) or filter the row", name, name).into());
                            }
                            out.push_str(&format!("{value:?}"));
                            24
                        }
                        ValueRef::Text(bytes) => {
                            if used + 4 * bytes.len() > budget {
                                return Err(over_budget(budget));
                            }
                            let text = std::str::from_utf8(bytes).map_err(|_| format!("column {} holds text that is not UTF-8. Select hex({}) or CAST({} AS BLOB)", name, name, name))?;
                            out.push_str(&deser_json::to_string(text)?);
                            72 + if bytes.is_ascii() {
                                bytes.len()
                            } else {
                                4 * text.chars().count()
                            }
                        }
                        ValueRef::Blob(bytes) => {
                            let size = bytes.len();
                            if used + 5 * size > budget {
                                return Err(over_budget(budget));
                            }
                            out.push_str("{\"b\":\"");
                            out.push_str(&STANDARD.encode(bytes));
                            out.push_str("\"}");
                            48 + size
                        }
                    };
                    used += 3 * (out.len() - start) + heap;
                    if used > budget {
                        return Err(over_budget(budget));
                    }
                }
                out.push(']');
            }
            out.push_str("]}");
            Ok(out)
        },
    )?;
    if let Some(message) = a.denied {
        return Err(message.into());
    }
    result.map_err(|e| stopped(e, deadline))
}
