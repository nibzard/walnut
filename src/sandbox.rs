use crate::store::Query;
use crate::{Result, undo};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rusqlite::{
    Connection,
    hooks::{AuthAction, AuthAction::*, AuthContext, Authorization},
    types::{Value, ValueRef},
};
use std::{
    cell::Cell,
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
    pub(crate) fn read_only(max_rows: usize, max_chars: usize, timeout: Duration) -> Self {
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
    plan: Plan,
    write: bool,
    outbox: bool,
    ddl: Vec<String>,
    denied: Option<String>,
    stepping: bool,
    pragma: bool,
}

#[derive(Clone, Default)]
struct Plan {
    tables: Vec<String>,
    edits: Vec<String>,
    inserts: Vec<String>,
    drops: Vec<String>,
    keeps: Vec<(String, String)>,
    alters: Vec<String>,
    virtual_drops: Vec<String>,
}

struct Virtual {
    name: String,
    content: undo::Content,
    direct: bool,
    top: i64,
    snap: Option<String>,
}

impl Virtual {
    fn lost(name: &str) -> Self {
        Self {
            name: name.to_string(),
            content: undo::Content::External,
            direct: false,
            top: 0,
            snap: None,
        }
    }
}

fn vchange(db: &Connection, name: &str, plan: &Plan, again: bool) -> Result<Virtual> {
    let content = undo::content(db, name)?;
    let direct = undo::keyed(db, name)?
        && !again
        && matches!(
            content,
            undo::Content::Regular | undo::Content::Contentless(true)
        )
        && plan
            .tables
            .first()
            .is_some_and(|first| first.as_str() == name)
        && plan.inserts.iter().any(|t| t == name)
        && !plan.edits.iter().any(|t| t == name);
    let top = if direct {
        db.scalar(
            &format!(
                "SELECT coalesce(max(rowid),0) FROM main.{}",
                undo::ident(name)
            ),
            [],
        )?
    } else {
        0
    };
    Ok(Virtual {
        name: name.to_string(),
        content,
        direct,
        top,
        snap: if direct || content != undo::Content::Regular {
            None
        } else {
            undo::snapshot(db, name)?
        },
    })
}

fn once(list: &mut Vec<String>) -> Vec<String> {
    let mut items = std::mem::take(list);
    items.sort();
    items.dedup();
    items
}

fn authorize(ctx: AuthContext, p: Policy, prefix: &str, a: &mut Actions) -> Authorization {
    if allowed(ctx, p, prefix, a) {
        return Authorization::Allow;
    }
    let message = match ctx.action {
        Read {table_name,..} if table_name.eq_ignore_ascii_case("_artifacts") && crate::model::pocket_host() =>
            "cannot read _artifacts in SQL. The app shows the photo of a saved record above your reply when the user asks for it. Read the record by name".into(),
        Read {table_name,..} if table_name.eq_ignore_ascii_case("_artifacts") =>
            "cannot read _artifacts in this SQL scope. List the artifacts with request('list_artifacts', {}) or host('list_artifacts', {})".into(),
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
        _ if p.reads => "operation unavailable in read mode. Use a permitted SELECT query".into(),
        Transaction {..} | Savepoint {..} =>
            "cannot open or change a transaction in workspace SQL. Walnut commits each effect as one transaction".into(),
        CreateTrigger {trigger_name,..} =>
            format!("cannot create trigger {trigger_name}. A trigger is not available in workspace SQL"),
        Analyze {..} | Reindex {..} =>
            "cannot run ANALYZE or REINDEX in workspace SQL. The owner can run it with walnut sql".into(),
        DropVtable { table_name, .. } if public(table_name) => format!(
            "cannot drop the virtual table {table_name}. The drop has no undo. Start a new turn with --allow-destructive"
        ),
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
        Read { .. } if a.stepping && a.pragma => true,
        Read { table_name, .. } if p.replay => {
            public(table_name)
                && !table_name.eq_ignore_ascii_case("skills")
                && !(table_name.len() >= 7
                    && table_name.as_bytes()[..7].eq_ignore_ascii_case(b"sqlite_"))
        }
        Read { table_name, .. } => {
            table_name.starts_with("_nut_base_")
                || table_name.starts_with("_nut_incoming_")
                || !table_name.starts_with('_')
                || matches!(
                    table_name,
                    "_log"
                        | "_usage"
                        | "_config"
                        | "_routine_attempts"
                        | "_routine_events"
                        | "_routines"
                        | "_schedules"
                        | "_reminders"
                        | "_jobs"
                        | "_inputs"
                        | "_decisions"
                        | "_skill_runs"
                        | "_skill_inputs"
                        | "_usage_turns"
                        | "_proposals"
                        | "_proposal_states"
                        | "_replay_schema"
                        | "_replay_examples"
                        | "_executions"
                        | "_bindings"
                        | "_wasm_artifacts"
                        | "_wasm_branches"
                        | "_team_evidence"
                        | "_team_agents"
                        | "_team_tasks"
                        | "_team_budgets"
                        | "_team_dependencies"
                        | "_team_messages"
                        | "_team_board"
                        | "_team_events"
                        | "_mcp_servers"
                        | "_mcp_tools"
                        | "_mcp_resources"
                        | "_mcp_chats"
                        | "_mcp_delegates"
                        | "_mcp_prompts"
                )
        }
        Function { function_name } => !function_name.eq_ignore_ascii_case("load_extension"),
        Pragma {
            pragma_name: "quick_check",
            pragma_value: Some(table),
        } if !p.replay && a.stepping => a.plan.alters.iter().any(|name| name == table),
        Pragma { pragma_name, .. } if !p.replay => {
            let ok = matches!(
                pragma_name,
                "table_info"
                    | "table_xinfo"
                    | "table_list"
                    | "index_list"
                    | "index_info"
                    | "index_xinfo"
                    | "foreign_key_list"
                    | "data_version"
            );
            a.pragma |= ok && pragma_name == "table_list";
            ok
        }
        _ if p.reads => false,
        Insert { table_name } => {
            a.plan.tables.push(table_name.to_string());
            a.plan.inserts.push(table_name.to_string());
            a.write = true;
            let outbox = table_name.eq_ignore_ascii_case("outbox");
            a.outbox |= outbox;
            public(table_name) || p.delivery && outbox
        }
        Update { table_name, .. } | Delete { table_name } => {
            if table_name != "sqlite_master" && table_name != "sqlite_schema" {
                a.plan.tables.push(table_name.to_string());
                a.plan.edits.push(table_name.to_string());
                a.write = true;
            }
            public(table_name)
        }
        CreateVtable {
            table_name,
            module_name,
        } => {
            let ok = public(table_name)
                && module_name.eq_ignore_ascii_case("fts5")
                && create("TABLE", table_name);
            a.virtual_ddl = true;
            ok
        }
        DropVtable { table_name, .. } => {
            if !p.destructive || !public(table_name) {
                return false;
            }
            a.lost.push(table_name.into());
            a.plan.virtual_drops.push(table_name.to_string());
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
            a.ddl.push(table_name.to_ascii_lowercase());
            if let DropTable { .. } = ctx.action {
                a.plan.drops.push(table_name.to_string());
            } else {
                a.plan.alters.push(table_name.to_string());
            }
            public(table_name)
        }
        DropView { view_name } => {
            a.plan.keeps.push(("view".into(), view_name.to_string()));
            public(view_name)
        }
        DropIndex {
            index_name,
            table_name,
        } => {
            a.plan.keeps.push(("index".into(), index_name.to_string()));
            public(index_name) && public(table_name)
        }
        DropTrigger {
            trigger_name,
            table_name,
        } => {
            a.plan
                .keeps
                .push(("trigger".into(), trigger_name.to_string()));
            public(trigger_name) && public(table_name)
        }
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
    Typed(TypedOutput),
}

pub const MAX_TYPED_ROWS: usize = 100_000;
pub const MAX_TYPED_BYTES: usize = 8 << 20;

#[derive(Debug)]
pub struct Usage(pub String);

impl std::fmt::Display for Usage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Usage {}

fn usage<T>(text: impl Into<String>) -> Result<T> {
    Err(Box::new(Usage(text.into())))
}

const CONSTRAINTS: [&str; 5] = [
    "UNIQUE constraint failed",
    "NOT NULL constraint failed",
    "FOREIGN KEY constraint failed",
    "CHECK constraint failed",
    "PRIMARY KEY must be unique",
];

pub fn error_response(error: &(dyn std::error::Error + 'static)) -> Result<String> {
    let text = error.to_string();
    let class = if error.is::<Usage>() {
        "ProgrammingError"
    } else if CONSTRAINTS.iter().any(|m| text.contains(m)) {
        "IntegrityError"
    } else {
        "OperationalError"
    };
    Ok(format!(
        "{{\"error\":{},\"class\":\"{class}\"}}",
        deser_json::to_string(&text)?
    ))
}

pub struct Typed {
    pub sql: String,
    pub readonly: bool,
    pub many: bool,
    pub rows: Vec<Vec<(Option<String>, Value)>>,
}

#[derive(Default)]
pub struct TypedOutput {
    pub columns: Vec<String>,
    pub rows: Vec<String>,
    pub rowcount: i64,
    pub lastrowid: Option<i64>,
    pub warnings: Vec<String>,
}

impl TypedOutput {
    pub fn response(&self) -> Result<String> {
        let list = |items: &[String]| -> Result<String> {
            let items = items
                .iter()
                .map(deser_json::to_string)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(items.join(","))
        };
        Ok(format!(
            "{{\"columns\":[{}],\"rows\":[{}],\"rowcount\":{},\"lastrowid\":{},\"warnings\":[{}]}}",
            list(&self.columns)?,
            self.rows.join(","),
            self.rowcount,
            self.lastrowid.map_or("null".into(), |id| id.to_string()),
            list(&self.warnings)?
        ))
    }
}

#[derive(Clone, Copy)]
pub enum Binding<'a> {
    Integer(i64),
    Json(&'a str),
    Typed(&'a Typed),
}

pub fn typed(db: &mut Connection, args: &str) -> Result<Typed> {
    use rusqlite::fallible_iterator::FallibleIterator;
    crate::wasm::sync_registry(db)?;
    let sql: String = crate::store::json_text(db, args, "$.sql")?.ok_or("missing sql")?;
    let many: bool = db.scalar("SELECT coalesce(?1->>'many',0)", [args])?;
    let params: String = db.scalar("SELECT coalesce(?1->'params','[]')", [args])?;
    const HINT: &str =
        "bind null, a number, text or bytes. Use json.dumps(value) for a list or a dictionary";
    let mut rows = Vec::new();
    let mut named: Option<bool> = None;
    for (kind, row) in
        db.tuples::<(String, Value)>("SELECT type, value FROM json_each(?1)", [params])?
    {
        let is_named = match (kind.as_str(), &row) {
            ("array", Value::Text(_)) => false,
            ("object", Value::Text(_)) => true,
            _ => return usage("pass a list, a tuple or a dictionary for the parameters"),
        };
        if rows.len() == MAX_TYPED_ROWS {
            return usage(format!(
                "executemany takes at most {MAX_TYPED_ROWS} rows in one call. Split the rows into batches"
            ));
        }
        if named.is_some_and(|named| named != is_named) {
            return usage("pass the same form of parameters for each row");
        }
        named = Some(is_named);
        let mut cells = Vec::new();
        for (key, kind, cell) in db.tuples::<(Option<String>, String, Value)>(
            "SELECT CASE WHEN json_type(?1)='object' THEN key END, type, value FROM json_each(?1)",
            [&row],
        )? {
            let cell = match (kind.as_str(), cell) {
                ("null", _) => Value::Null,
                ("integer", Value::Integer(n)) => Value::Integer(n),
                ("real", Value::Real(f)) => Value::Real(f),
                ("true", _) => Value::Integer(1),
                ("false", _) => Value::Integer(0),
                ("text", Value::Text(text)) => Value::Text(text),
                ("object", Value::Text(object)) => {
                    let path = "$.\"$blob\"";
                    let blob: Option<String> = db.scalar(
                        "SELECT CASE WHEN (SELECT group_concat(key) FROM json_each(?1))=?2 AND json_type(?1,?3)='text' THEN json_extract(?1,?3) END",
                        rusqlite::params![object, "$blob", path],
                    )?;
                    Value::Blob(match blob {
                        Some(text) => {
                            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, text)
                                .map_err(|_| Usage("a $blob value must hold base64 text".into()))?
                        }
                        None => return usage(HINT),
                    })
                }
                _ => return usage(HINT),
            };
            cells.push((key, cell));
        }
        rows.push(cells);
    }
    let mut batch = rusqlite::Batch::new(db, &sql);
    let first = batch.next()?;
    let readonly = match &first {
        Some(stmt) => stmt.readonly(),
        None => return usage("cannot execute an empty statement"),
    };
    let more = batch.next()?.is_some();
    drop(first);
    if more {
        return usage("execute takes one statement. Use executescript(sql) for several statements");
    }
    if !many && rows.is_empty() {
        rows.push(Vec::new());
    }
    Ok(Typed {
        sql,
        readonly,
        many,
        rows,
    })
}

fn bind_row(stmt: &mut rusqlite::Statement<'_>, params: &[(Option<String>, Value)]) -> Result<()> {
    let count = stmt.parameter_count();
    if let Some((None, _)) = params.first() {
        if params.len() != count {
            return usage(format!(
                "Incorrect number of bindings supplied. The current statement uses {count}, and there are {} supplied",
                params.len()
            ));
        }
        for (i, (_, value)) in params.iter().enumerate() {
            stmt.raw_bind_parameter(i + 1, value)?;
        }
        return Ok(());
    }
    for (name, value) in params {
        let Some(name) = name.as_deref().filter(|name| !name.is_empty()) else {
            return usage("use text keys for named parameters");
        };
        let Some(index) = stmt.parameter_index(&format!(":{name}"))? else {
            return usage(format!("the statement has no parameter :{name}"));
        };
        stmt.raw_bind_parameter(index, value)?;
    }
    for i in 1..=count {
        if let Some(name) = stmt.parameter_name(i)
            && !params
                .iter()
                .any(|(param, _)| param.as_deref() == Some(&name[1..]))
        {
            return usage(format!(
                "You did not supply a value for binding parameter {name}."
            ));
        }
    }
    Ok(())
}

fn json_cell(value: ValueRef) -> String {
    match value {
        ValueRef::Null => "null".into(),
        ValueRef::Integer(n) => n.to_string(),
        ValueRef::Real(n) if n.is_finite() => format!("{n:?}"),
        ValueRef::Real(n) => format!(
            "{{\"$inf\":{}}}",
            if n > 0.0 {
                1
            } else if n < 0.0 {
                -1
            } else {
                0
            }
        ),
        ValueRef::Text(s) => {
            deser_json::to_string(&String::from_utf8_lossy(s)).unwrap_or_else(|_| "\"\"".into())
        }
        ValueRef::Blob(b) => format!(
            "{{\"$blob\":\"{}\"}}",
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b)
        ),
    }
}

fn typed_statement(
    db: &mut Connection,
    typed: &Typed,
    between: &mut dyn FnMut(&mut Connection) -> Result<()>,
    step: &dyn Fn(),
) -> Result<StatementOutput> {
    use rusqlite::fallible_iterator::FallibleIterator;
    if typed.many && typed.readonly {
        return usage("executemany takes only INSERT, UPDATE, DELETE or REPLACE");
    }
    let mut stmt = rusqlite::Batch::new(db, &typed.sql)
        .next()?
        .ok_or("cannot execute an empty statement")?;
    if !typed.readonly {
        drop(stmt);
        between(db)?;
        stmt = rusqlite::Batch::new(db, &typed.sql)
            .next()?
            .ok_or("cannot execute an empty statement")?;
    }
    step();
    let n = stmt.column_count();
    let returning = n > 0 && !typed.many;
    let mut out = TypedOutput {
        columns: if returning || typed.readonly {
            stmt.column_names().map(|name| name.to_string()).collect()
        } else {
            Vec::new()
        },
        ..TypedOutput::default()
    };
    for params in &typed.rows {
        stmt.clear_bindings();
        bind_row(&mut stmt, params)?;
        if !typed.readonly && !returning {
            let changed = if n == 0 {
                stmt.raw_execute()? as u64
            } else {
                let mut rows = stmt.raw_query();
                while rows.next()?.is_some() {}
                db.changes()
            };
            out.rowcount += i64::try_from(changed)?;
            continue;
        }
        let mut rows = stmt.raw_query();
        let mut bytes = 0;
        while let Some(row) = rows.next()? {
            if out.rows.len() == MAX_TYPED_ROWS {
                return Err(format!(
                    "the statement returns more than {MAX_TYPED_ROWS} rows. Add LIMIT and OFFSET, or aggregate"
                )
                .into());
            }
            let mut json = String::with_capacity(2 + 8 * n);
            json.push('[');
            for i in 0..n {
                if i != 0 {
                    json.push(',');
                }
                json.push_str(&json_cell(row.get_ref(i)?));
            }
            json.push(']');
            bytes += json.len();
            if bytes > MAX_TYPED_BYTES {
                return Err(format!(
                    "the statement returns more than {} MiB. Select fewer columns or shorter text",
                    MAX_TYPED_BYTES >> 20
                )
                .into());
            }
            out.rows.push(json);
        }
        if !typed.readonly {
            out.rowcount += i64::try_from(db.changes())?;
        }
    }
    Ok(StatementOutput::Typed(out))
}

fn query(
    turn: i64,
    db: &mut Connection,
    sql: &str,
    p: Policy,
    input: Option<Binding<'_>>,
    bound: &mut bool,
    verify: bool,
    between: &mut dyn FnMut(&mut Connection) -> Result<()>,
    step: &dyn Fn(),
) -> Result<StatementOutput> {
    use rusqlite::fallible_iterator::FallibleIterator;
    if let Some(Binding::Typed(typed)) = input {
        return typed_statement(db, typed, between, step);
    }
    let mut stmt = rusqlite::Batch::new(db, sql).next()?;
    if !p.reads && stmt.is_some() {
        drop(stmt);
        between(db)?;
        stmt = rusqlite::Batch::new(db, sql).next()?;
    }
    let Some(mut stmt) = stmt else {
        return Ok(StatementOutput::Empty);
    };
    let n = stmt.column_count();
    let mut out = stmt.column_names().collect::<Vec<_>>().join("\t");
    let count = stmt.parameter_count();
    let first = stmt.parameter_name(1);
    step();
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

type Column = (String, String, i64, Option<String>, i64);

#[derive(PartialEq)]
struct Object {
    virtual_table: bool,
    columns: Vec<Column>,
}

type Objects = std::collections::BTreeMap<String, Object>;

fn objects(db: &Connection) -> Result<Objects> {
    let mut out = Objects::new();
    for (name, kind) in db.tuples::<(String, String)>(
        "SELECT name,type FROM pragma_table_list WHERE schema='main' AND type IN ('table','view','virtual') AND name NOT GLOB '_*' AND name NOT GLOB 'sqlite_*' ORDER BY name",
        [],
    )? {
        let columns = db.tuples(
            "SELECT name,type,\"notnull\",dflt_value,pk FROM pragma_table_info(?)",
            [&name],
        )?;
        out.insert(
            name,
            Object {
                virtual_table: kind == "virtual",
                columns,
            },
        );
    }
    Ok(out)
}

fn same_column(a: &Column, b: &Column) -> bool {
    a.1 == b.1 && a.2 == b.2 && a.3 == b.3 && a.4 == b.4
}

fn altered(
    db: &Connection,
    turn: i64,
    name: &str,
    before: &Objects,
    granted: bool,
    lost: &mut Vec<String>,
) -> Result<()> {
    let after = objects(db)?;
    let Some(old) = before.get(name) else {
        return Ok(());
    };
    let mut added = None;
    let mut column = None;
    if let Some(now) = after.get(name) {
        if now.columns.len() == old.columns.len() + 1
            && now.columns[..old.columns.len()] == old.columns[..]
        {
            added = Some(format!(
                "ALTER TABLE {} DROP COLUMN {}",
                undo::ident(name),
                undo::ident(&now.columns[old.columns.len()].0)
            ));
        } else if now.columns.len() == old.columns.len() {
            let moved: Vec<usize> = now
                .columns
                .iter()
                .zip(&old.columns)
                .enumerate()
                .filter(|(_, (a, b))| a.0 != b.0)
                .map(|(i, _)| i)
                .collect();
            if let [i] = moved[..]
                && same_column(&now.columns[i], &old.columns[i])
            {
                column = Some(format!(
                    "ALTER TABLE {} RENAME COLUMN {} TO {}",
                    undo::ident(name),
                    undo::ident(&now.columns[i].0),
                    undo::ident(&old.columns[i].0)
                ));
            }
        }
    }
    let fresh: Vec<&String> = after
        .keys()
        .filter(|key| !before.contains_key(*key))
        .collect();
    let table = (!after.contains_key(name) && fresh.len() == 1).then(|| {
        format!(
            "ALTER TABLE {} RENAME TO {}",
            undo::ident(fresh[0]),
            undo::ident(name)
        )
    });
    let inverse = if old.virtual_table { None } else { added }
        .or(column)
        .or(table);
    if let Some(inverse) = inverse {
        return undo::record(db, turn, &inverse);
    }
    if granted {
        lost.push(name.to_string());
        return Ok(());
    }
    if old.virtual_table {
        return Err(format!(
            "cannot alter the virtual table {name}. Start a new turn with --allow-destructive"
        )
        .into());
    }
    Err(format!(
        "cannot drop a column from {name}. The column data has no undo. Copy the other columns into a new table, or start a new turn with --allow-destructive"
    )
    .into())
}

fn virtual_ddl(action: AuthAction<'_>) -> bool {
    matches!(action, DropVtable { .. })
}

pub fn irreversible(db: &mut Connection, sql: &str) -> Result<bool> {
    use rusqlite::fallible_iterator::FallibleIterator;
    let found = Arc::new(Mutex::new(false));
    let seen = found.clone();
    db.authorizer(Some(move |ctx: AuthContext<'_>| {
        if virtual_ddl(ctx.action) {
            *seen.lock().unwrap() = true;
        }
        Authorization::Allow
    }))?;
    let mut batch = rusqlite::Batch::new(db, sql);
    while let Ok(Some(statement)) = batch.next() {
        drop(statement);
    }
    db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    Ok(std::mem::take(&mut *found.lock().unwrap()))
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

const DIRTY: &str = "SELECT count(*) FROM outbox WHERE NOT (status='pending' AND attempts=0 AND error IS NULL AND claim IS NULL AND claimed_until IS NULL)";

fn run_sql(
    db: &mut Connection,
    turn: i64,
    sql: &str,
    p: Policy,
    input: Option<Binding<'_>>,
    verify: bool,
) -> Result<String> {
    crate::wasm::sync_registry(db)?;
    let branch = crate::wasm::branch::is_branch(db);
    let p = Policy {
        delivery: p.delivery && !branch,
        ..p
    };
    let mut attempt = Attempt {
        turn,
        p,
        input,
        verify,
        branch,
        deadline: Instant::now()
            .checked_add(p.timeout)
            .ok_or("invalid timeout")?,
        undo: if p.reads {
            None
        } else {
            Some(undo::Undo::new(db, turn)?)
        },
        bound: false,
        warnings: Vec::new(),
    };
    if p.reads && !p.replay {
        attempt.p.max_chars = p.max_chars.saturating_sub("[1] ".len());
    }
    let mut size = 0;
    let mut start = 0;
    let mut outputs = Vec::new();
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
        let Some(Outcome::Text(output)) = attempt.statement(db, part)? else {
            continue;
        };
        if verify && !outputs.is_empty() {
            return Err("verification requires one query".into());
        }
        if p.reads {
            let item = format!("[{}] {output}", outputs.len() + 1);
            size += item.chars().count();
            outputs.push(item);
            if size > p.max_chars {
                return Err("combined output too large, narrow the queries or use LIMIT".into());
            }
        } else {
            outputs.clear();
            outputs.push(output)
        }
    }
    if matches!(input, Some(Binding::Json(_))) && !attempt.bound {
        return Err("use :input for the JSON argument".into());
    }
    if input.is_some() && !attempt.bound {
        return Err("only reads skills with :value accept an integer".into());
    }
    if outputs.is_empty() {
        return Err("empty SQL".into());
    }
    if !attempt.warnings.is_empty() {
        outputs.push(format!("(not undoable: {})", attempt.warnings.join(", ")))
    }
    Ok(outputs.join("\n"))
}

enum Outcome {
    Text(String),
    Typed(TypedOutput),
}

struct Attempt<'a> {
    turn: i64,
    p: Policy,
    input: Option<Binding<'a>>,
    verify: bool,
    branch: bool,
    deadline: Instant,
    undo: Option<undo::Undo>,
    bound: bool,
    warnings: Vec<String>,
}

impl Attempt<'_> {
    fn statement(&mut self, db: &mut Connection, part: &str) -> Result<Option<Outcome>> {
        if crate::runtime::interrupted() {
            return Err("interrupted".into());
        }
        if Instant::now() >= self.deadline {
            return Err("SQL timeout".into());
        }
        let (turn, p, branch, deadline) = (self.turn, self.p, self.branch, self.deadline);
        let (input, verify) = (self.input, self.verify);
        let (undo, bound, warnings) = (&mut self.undo, &mut self.bound, &mut self.warnings);
        let version = |db: &Connection| db.scalar::<i64>("PRAGMA schema_version", []);
        let before = if p.reads { 0 } else { version(db)? };
        let dirty = if p.delivery {
            db.scalar::<i64>(DIRTY, [])?
        } else {
            0
        };
        let created = |db: &Connection, table: &str| -> Result<bool> {
            db.scalar(
                "SELECT EXISTS(SELECT 1 FROM _undo WHERE turn=?1 AND sql=?2 COLLATE NOCASE)",
                rusqlite::params![turn, format!("DROP TABLE IF EXISTS {}", undo::ident(table))],
            )
            .map_err(Into::into)
        };
        let mut shapes = Vec::new();
        let mut virtuals = Vec::new();
        let mut plan = Plan::default();
        let mut undoable = Vec::new();
        let base = Cell::new(0);
        let mut again = false;
        let (output, rows, lastrowid, mut a) = 'attempt: loop {
            shapes.clear();
            virtuals.clear();
            undoable.clear();
            base.set(db.total_changes());
            let trusted = undo
                .as_ref()
                .map_or_else(|| "\0".to_string(), |u| u.prefix().to_string());
            let (result, a) = guarded(db, p, &trusted, deadline, |db, seen| {
                db.set_db_config(TRIGGERS, true)?;
                let result = query(
                    turn,
                    db,
                    part,
                    p,
                    input,
                    bound,
                    verify,
                    &mut |db: &mut Connection| {
                        plan = seen.snapshot();
                        let undo = undo.as_mut();
                        seen.plain(db, |db| {
                            if !branch {
                                for name in &plan.drops {
                                    undo::restore(db, name)?;
                                }
                                for (kind, name) in &plan.keeps {
                                    undo::keep(db, turn, kind, name, &plan.drops)?;
                                }
                                for name in &plan.alters {
                                    shapes.push((name.clone(), objects(db)?));
                                }
                                for name in &plan.tables {
                                    if !undo::virtual_table(db, name)?
                                        || created(db, name.as_str())?
                                        || plan.virtual_drops.iter().any(|d| d == name)
                                        || virtuals.iter().any(|v: &Virtual| v.name == *name)
                                    {
                                        continue;
                                    }
                                    virtuals.push(vchange(db, name, &plan, again)?);
                                }
                                if virtuals.iter().any(|v| v.direct || v.snap.is_some()) {
                                    db.execute_batch("SAVEPOINT walnut_rows")?;
                                }
                            } else {
                                for name in &plan.tables {
                                    if undo::virtual_table(db, name)? {
                                        virtuals.push(Virtual::lost(name));
                                    }
                                }
                            }
                            let out = match undo {
                                Some(undo) if plan.alters.is_empty() => {
                                    undo.cover(db, &plan.tables)
                                }
                                Some(undo) => undo.reset(db),
                                None => Ok(()),
                            };
                            base.set(db.total_changes());
                            out
                        })
                    },
                    &|| seen.step(),
                );
                db.set_db_config(TRIGGERS, false)?;
                result
            })?;
            if branch && a.outbox && result.is_err() {
                return Err("a branch cannot queue deliveries; queue them in the main workspace after the merge".into());
            }
            if result.is_err() && !branch && !plan.drops.is_empty() {
                let _ = undo::discard(db);
            }
            if let Some(message) = &a.denied {
                return Err(message.clone().into());
            }
            let output = result.map_err(|e| stopped(e, deadline))?;
            if p.delivery && a.outbox && db.scalar::<i64>(DIRTY, [])? != dirty {
                return Err(
                    "new outbox rows must be pending with no attempts, error or claim".into(),
                );
            }
            let rows = db.changes();
            let lastrowid = (!plan.inserts.is_empty() && rows > 0).then(|| db.last_insert_rowid());
            let changes = i64::try_from(rows)?;
            let mut retry = false;
            for v in &virtuals {
                if v.direct {
                    let fresh: i64 = db.scalar(
                        &format!(
                            "SELECT count(rowid) FROM main.{} WHERE rowid>{}",
                            undo::ident(&v.name),
                            v.top
                        ),
                        [],
                    )?;
                    if changes > 0 && fresh == changes {
                        undo::record(
                            db,
                            turn,
                            &format!("DELETE FROM {} WHERE rowid>{}", undo::ident(&v.name), v.top),
                        )?;
                        undoable.push(v.name.clone());
                    } else if v.content == undo::Content::Regular {
                        retry = true;
                    }
                } else if let Some(snap) = &v.snap {
                    if undo::virtual_table(db, &v.name)? {
                        for sql in undo::rediff(db, &v.name, snap)? {
                            undo::record(db, turn, &sql)?;
                        }
                        undoable.push(v.name.clone());
                    }
                    db.execute_batch(&format!("DROP TABLE temp.{}", undo::ident(snap)))?;
                }
            }
            if retry {
                db.execute_batch("ROLLBACK TO SAVEPOINT walnut_rows")?;
                again = true;
                continue 'attempt;
            }
            if virtuals.iter().any(|v| v.direct || v.snap.is_some()) {
                db.execute_batch("RELEASE SAVEPOINT walnut_rows")?;
            }
            if !branch {
                if !plan.drops.is_empty() {
                    undo::flush(db, turn)?;
                }
                for name in &plan.virtual_drops {
                    undo::forget(db, turn, name)?;
                }
            }
            break (output, rows, lastrowid, a);
        };
        let changed = base.get() != db.total_changes();
        let dropped = !plan.drops.is_empty() || !plan.virtual_drops.is_empty();
        let tracked = |table: &str| {
            undo.as_ref().is_some_and(|u| u.covers(table))
                || dropped && table.eq_ignore_ascii_case("sqlite_sequence")
        };
        if changed {
            let mut untracked = Vec::new();
            for table in plan
                .edits
                .iter()
                .chain(virtuals.iter().map(|v| &v.name))
                .filter(|table| !tracked(table) && !undoable.iter().any(|u| u == *table))
            {
                if !created(db, table)? {
                    untracked.push(table.clone());
                }
            }
            for table in untracked {
                if !p.destructive {
                    return Err(format!(
                        "cannot change rows of {table}: the change has no undo. Start a new turn with --allow-destructive"
                    )
                    .into());
                }
                a.lost.push(table);
            }
        }
        if !p.reads && before != version(db)? {
            for (name, shape) in &shapes {
                altered(db, turn, name, shape, p.destructive, &mut a.lost)?;
            }
            for inverse in once(&mut a.created) {
                undo::record(db, turn, &inverse)?;
            }
            if branch {
                warnings.extend(once(&mut plan.drops));
                warnings.extend(once(&mut plan.alters));
            }
            if let Some(undo) = undo.as_mut() {
                undo.reset(db)?;
            }
        }
        warnings.extend(once(&mut a.lost));
        let changed = if a.write && changed && !dropped {
            rows
        } else {
            0
        };
        let output = match output {
            StatementOutput::Empty => return Ok(None),
            StatementOutput::Typed(mut typed) => {
                typed.rowcount = if a.write { typed.rowcount } else { -1 };
                typed.lastrowid = lastrowid;
                Outcome::Typed(typed)
            }
            StatementOutput::Rows(text) => Outcome::Text(text),
            StatementOutput::Mutation => Outcome::Text(format!("ok, {changed} rows changed")),
        };
        Ok(Some(output))
    }
}

pub fn run_typed(db: &mut Connection, turn: i64, typed: &Typed, p: Policy) -> Result<TypedOutput> {
    crate::wasm::sync_registry(db)?;
    let branch = crate::wasm::branch::is_branch(db);
    let p = Policy {
        destructive: p.destructive && !typed.readonly,
        delivery: p.delivery && !typed.readonly && !branch,
        reads: typed.readonly,
        ..p
    };
    let mut attempt = Attempt {
        turn,
        p,
        input: Some(Binding::Typed(typed)),
        verify: false,
        branch,
        deadline: Instant::now()
            .checked_add(p.timeout)
            .ok_or("invalid timeout")?,
        undo: if typed.readonly {
            None
        } else {
            Some(undo::Undo::new(db, turn)?)
        },
        bound: false,
        warnings: Vec::new(),
    };
    match attempt.statement(db, &typed.sql)? {
        Some(Outcome::Typed(mut output)) => {
            output.warnings = attempt.warnings;
            Ok(output)
        }
        _ => usage("cannot execute an empty statement"),
    }
}

#[derive(Clone)]
struct Guard {
    p: Policy,
    trusted: String,
    actions: Arc<Mutex<Actions>>,
}

impl Guard {
    fn snapshot(&self) -> Plan {
        self.actions.lock().unwrap().plan.clone()
    }

    fn step(&self) {
        self.actions.lock().unwrap().stepping = true;
    }

    fn arm(&self, db: &mut Connection) -> rusqlite::Result<()> {
        let (p, trusted, seen) = (self.p, self.trusted.clone(), self.actions.clone());
        db.authorizer(Some(move |ctx: AuthContext<'_>| {
            authorize(ctx, p, &trusted, &mut seen.lock().unwrap())
        }))
    }

    fn plain(
        &self,
        db: &mut Connection,
        run: impl FnOnce(&Connection) -> Result<()>,
    ) -> Result<()> {
        db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
        let out = run(db);
        self.arm(db)?;
        out
    }
}

fn guarded<T>(
    db: &mut Connection,
    p: Policy,
    trusted: &str,
    deadline: Instant,
    run: impl FnOnce(&mut Connection, &Guard) -> Result<T>,
) -> Result<(Result<T>, Actions)> {
    let guard = Guard {
        p,
        trusted: trusted.to_string(),
        actions: Arc::new(Mutex::new(Actions::default())),
    };
    guard.arm(db)?;
    db.progress_handler(
        10000,
        Some(move || crate::runtime::interrupted() || Instant::now() >= deadline),
    )?;
    let result = run(db, &guard);
    db.progress_handler(0, None::<fn() -> bool>)?;
    db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    let actions = guard.actions.lock().unwrap();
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
    let (result, a) = guarded(db, policy, "\0", deadline, |db, _| {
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
    let timeout = sql_timeout(db)?;
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or("invalid timeout")?;
    typed_query_with(
        db,
        sql,
        params,
        budget,
        Policy::read_only(1, 1, timeout),
        deadline,
    )
}

pub fn typed_query_replay(
    db: &mut Connection,
    sql: &str,
    params: &str,
    budget: usize,
    p: Policy,
    deadline: Instant,
) -> Result<String> {
    let timeout = p
        .timeout
        .min(deadline.saturating_duration_since(Instant::now()));
    typed_query_with(
        db,
        sql,
        params,
        budget,
        Policy {
            reads: true,
            replay: true,
            timeout,
            ..p
        },
        deadline,
    )
}

fn typed_query_with(
    db: &mut Connection,
    sql: &str,
    params: &str,
    budget: usize,
    policy: Policy,
    deadline: Instant,
) -> Result<String> {
    use rusqlite::fallible_iterator::FallibleIterator;
    let params = parameters(db, params)?;
    let (result, a) = guarded(db, policy, "\0", deadline, |db, _| -> Result<String> {
        let mut batch = rusqlite::Batch::new(db, sql);
        let Some(first) = batch.next()? else {
            return Err("walnut.query needs one SELECT statement".into());
        };
        if !first.readonly() {
            return Err(
                    "walnut.query reads only. Change the workspace with sqlite3.connect() in Python, or host('sql', {'code': SQL})"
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
    })?;
    if let Some(message) = a.denied {
        return Err(message.into());
    }
    result.map_err(|e| stopped(e, deadline))
}
