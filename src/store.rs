use crate::Result;
use deser::Deserialize;
use rusqlite::{
    Connection, Params, Result as SqlResult, TransactionBehavior, params, types::FromSql,
};
use std::{
    env,
    path::Path,
    sync::{Mutex, MutexGuard},
    time::Duration,
};

pub trait Query {
    fn immediate(&mut self) -> SqlResult<rusqlite::Transaction<'_>>;
    fn tuples<T>(&self, sql: &str, params: impl Params) -> SqlResult<Vec<T>>
    where
        T: for<'a> TryFrom<&'a rusqlite::Row<'a>, Error = rusqlite::Error>;
    fn tuple<T>(&self, sql: &str, params: impl Params) -> SqlResult<T>
    where
        T: for<'a> TryFrom<&'a rusqlite::Row<'a>, Error = rusqlite::Error>;
    fn scalar<T: FromSql>(&self, sql: &str, params: impl Params) -> SqlResult<T>;
    fn column<T: FromSql>(&self, sql: &str, params: impl Params) -> SqlResult<Vec<T>>;
}

impl Query for Connection {
    fn immediate(&mut self) -> SqlResult<rusqlite::Transaction<'_>> {
        self.transaction_with_behavior(TransactionBehavior::Immediate)
    }

    fn tuples<T>(&self, sql: &str, params: impl Params) -> SqlResult<Vec<T>>
    where
        T: for<'a> TryFrom<&'a rusqlite::Row<'a>, Error = rusqlite::Error>,
    {
        self.prepare(sql)?
            .query_map(params, |row| row.try_into())?
            .collect()
    }

    fn tuple<T>(&self, sql: &str, params: impl Params) -> SqlResult<T>
    where
        T: for<'a> TryFrom<&'a rusqlite::Row<'a>, Error = rusqlite::Error>,
    {
        self.query_row(sql, params, |row| row.try_into())
    }

    fn scalar<T: FromSql>(&self, sql: &str, params: impl Params) -> SqlResult<T> {
        self.query_row(sql, params, |row| row.get(0))
    }

    fn column<T: FromSql>(&self, sql: &str, params: impl Params) -> SqlResult<Vec<T>> {
        self.prepare(sql)?
            .query_map(params, |row| row.get(0))?
            .collect()
    }
}

pub fn json_text(db: &Connection, json: &str, path: &str) -> SqlResult<Option<String>> {
    db.scalar(
        "SELECT CASE WHEN json_type(?1,?2)='text' THEN json_extract(?1,?2) END",
        [json, path],
    )
}

pub fn is_json_object(db: &Connection, text: &str) -> SqlResult<bool> {
    db.scalar("SELECT json_valid(?1) AND json_type(?1)='object'", [text])
}

pub fn token(db: &Connection) -> SqlResult<String> {
    db.scalar("SELECT lower(hex(randomblob(16)))", [])
}

pub fn in_savepoint<T>(
    tx: &mut rusqlite::Transaction<'_>,
    run: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    let point = tx.savepoint()?;
    let out = run(&point);
    if out.is_ok() {
        point.commit()?;
    } else {
        point.finish()?;
    }
    out
}

pub fn json_err(db: &Connection, text: &str) -> SqlResult<String> {
    db.scalar("SELECT json_object('error',?)", [text])
}

pub fn json_answer(db: &Connection, text: &str) -> SqlResult<String> {
    db.scalar("SELECT json_object('answer',?)", [text])
}

pub const CHAT_USER: &str =
    "kind='user' AND session NOT GLOB 'scheduled-*' AND session NOT GLOB 'agent-*'";
pub const LEASE_UNTIL: &str =
    "unixepoch('subsec')+coalesce((SELECT v FROM _config WHERE k='lease'),120)";

pub fn cfg(db: &Connection, key: &str, default: i64) -> Result<i64> {
    Ok(db.scalar(
        "SELECT coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k=?),?)",
        params![key, default],
    )?)
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub static SECRET: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"\{\{secret:(\w+)\}\}").unwrap());

pub fn secrets(text: &str, mut each: impl FnMut(&str) -> Result<String>) -> Result<String> {
    let mut filled = String::new();
    let mut pos = 0;
    for cap in SECRET.captures_iter(text) {
        let span = cap.get(0).unwrap();
        filled.push_str(&text[pos..span.start()]);
        filled.push_str(&each(&cap[1])?);
        pos = span.end();
    }
    filled.push_str(&text[pos..]);
    Ok(filled)
}

pub fn add_column(db: &Connection, table: &str, def: &str) -> Result<()> {
    let name = def.split(' ').next().unwrap_or_default();
    if !db.scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?) WHERE name=?)",
        [table, name],
    )? {
        db.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {def}"))?;
    }
    Ok(())
}

const SCHEMA: &str = include_str!("../sql/schema.sql");
pub const SCHEMA_VERSION: i64 = 34;

const RETIRED: [&str; 10] = [
    "_team_reviews",
    "_team_facts",
    "_team_ratings",
    "_team_rates",
    "_team_subscriptions",
    "_team_peers",
    "_team_policy",
    "_team_outbox",
    "_team_inbox",
    "_team_refusals",
];

#[derive(Deserialize)]
struct Seeds {
    soul: String,
    skills: Vec<(String, String, String)>,
    defaults: Vec<(String, String, bool)>,
}

static SEEDS: std::sync::OnceLock<Seeds> = std::sync::OnceLock::new();

fn seeds() -> Result<&'static Seeds> {
    if let Some(data) = SEEDS.get() {
        return Ok(data);
    }
    let parsed: Seeds = deser_json::from_str(include_str!("../sql/seeds.json"))?;
    Ok(SEEDS.get_or_init(|| parsed))
}

pub fn defaults() -> Result<&'static [(String, String, bool)]> {
    Ok(&seeds()?.defaults)
}

fn claim(db: &Connection, key: &str) -> Result<bool> {
    Ok(db.execute("INSERT OR IGNORE INTO _skill_seeds VALUES (?)", [key])? == 1)
}

fn seed(db: &Connection, data: &Seeds) -> Result<()> {
    let prior: Vec<(String, String, String)> =
        deser_json::from_str(include_str!("../sql/previous-defaults.json"))?;
    for (name, section, hash) in prior {
        if name.is_empty() {
            db.execute(
                "UPDATE soul SET text=?1 WHERE (SELECT count(*) FROM soul)=1 AND walnut_sha256(text)=?2",
                params![&data.soul, &hash],
            )?;
        } else if let Some((_, new_section, body)) =
            data.skills.iter().find(|(skill, _, _)| skill == &name)
        {
            db.execute(
                "UPDATE OR IGNORE skills SET section=?1,body=?2 WHERE skill=?3 AND section=?4 AND walnut_sha256(body)=?5",
                params![new_section, body, &name, &section, &hash],
            )?;
        }
    }
    for (skill, section, body) in &data.skills {
        if claim(db, skill)? {
            db.execute(
                "INSERT OR IGNORE INTO skills VALUES(?,?,?)",
                params![skill, section, body],
            )?;
        }
    }
    for (name, description, code) in [
        (
            "context_index",
            "List active result IDs and approximate token counts for this turn.",
            include_str!("../sql/context-index.sql"),
        ),
        (
            "recover_result",
            "Recover stored evidence after compaction. Append a result ID for the first 2000 characters.",
            include_str!("../sql/recover-result.sql"),
        ),
    ] {
        if claim(db, name)?
            && !db.scalar::<bool>("SELECT EXISTS(SELECT 1 FROM skills WHERE skill=?)", [name])?
        {
            db.execute(
                "INSERT INTO skills VALUES(?1,'description',?2),(?1,'reads',?3)",
                params![name, description, code],
            )?;
        }
    }
    db.execute(
        "INSERT INTO soul SELECT ? WHERE NOT EXISTS(SELECT 1 FROM soul)",
        [&data.soul],
    )?;
    Ok(())
}

pub fn expand(path: &str) -> Result<std::path::PathBuf> {
    Ok(match path.strip_prefix("~/") {
        Some(rest) => env::home_dir().ok_or("missing home directory")?.join(rest),
        None => path.into(),
    })
}

static SELECTED: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

pub fn select(path: &str) -> Result<()> {
    if path.is_empty() {
        return Err("--db requires a path".into());
    }
    SELECTED
        .set(expand(path)?)
        .map_err(|_| "specify --db only once".into())
}

pub fn location() -> Result<std::path::PathBuf> {
    if let Some(path) = SELECTED.get() {
        return Ok(path.clone());
    }
    expand(&env::var("WALNUT_DB").unwrap_or_else(|_| "~/.walnut.db".into()))
}

pub fn connect(path: &str) -> Result<Connection> {
    open_at(&expand(path)?)
}

pub fn private(file: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    for suffix in ["", "-wal", "-shm"] {
        let mut path = file.as_os_str().to_owned();
        path.push(suffix);
        match std::fs::set_permissions(&path, PermissionsExt::from_mode(0o600)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("cannot protect {}: {e}", path.display()).into());
            }
            _ => (),
        }
    }
    Ok(())
}

fn open_at(file: &Path) -> Result<Connection> {
    use std::os::unix::fs::OpenOptionsExt;
    if file != Path::new(":memory:") {
        let _ = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(file);
    }
    let db =
        Connection::open(file).map_err(|e| format!("cannot open workspace {:?}: {e}", file))?;
    explain(file, ready(db))
}

fn ready(mut db: Connection) -> Result<Connection> {
    functions(&db)?;
    let mut started = std::time::Instant::now();
    db.busy_handler(Some(move |retries: i32| {
        if retries == 0 {
            started = std::time::Instant::now();
        }
        if started.elapsed() >= Duration::from_secs(30) {
            return false;
        }
        let micros = match retries {
            0..=3 => 50,
            4..=7 => 100,
            8..=15 => 250,
            16..=31 => 500,
            32..=63 => 1_000,
            _ => 5_000,
        };
        std::thread::sleep(Duration::from_micros(micros));
        true
    }))?;
    needs_upgrade(&db)?;
    let mode: String = db.scalar("PRAGMA journal_mode", [])?;
    if !mode.eq_ignore_ascii_case("wal") {
        db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
    }
    db.execute_batch(
        "PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;",
    )?;
    Ok(db)
}

pub(crate) fn explain<T>(file: &std::path::Path, result: Result<T>) -> Result<T> {
    result.map_err(|e| {
        let code = e.downcast_ref::<rusqlite::Error>().and_then(|e| match e {
            rusqlite::Error::SqliteFailure(err, _) => Some(err.code),
            _ => None,
        });
        let step = match code {
            Some(rusqlite::ErrorCode::ReadOnly) => {
                ". The file or its folder is read only. Make it writable, or copy the workspace to a writable folder"
            }
            Some(rusqlite::ErrorCode::NotADatabase) => {
                ". The file is not a Walnut workspace. Check the path of --db and WALNUT_DB"
            }
            _ => return e,
        };
        format!("cannot open workspace {:?}{step}", file.display()).into()
    })
}

fn needs_upgrade(db: &Connection) -> Result<bool> {
    let version = db.scalar::<i64>("PRAGMA user_version", [])?;
    if version > SCHEMA_VERSION {
        return Err(format!("workspace version {version} requires a newer Walnut (supported version {SCHEMA_VERSION})").into());
    }
    Ok(version < SCHEMA_VERSION)
}

pub fn open() -> Result<Connection> {
    let file = location()?;
    let path = file.to_str().ok_or("invalid workspace path")?;
    if path.is_empty() {
        return Err("empty workspace path".into());
    }
    if path != ":memory:"
        && !file.try_exists()?
        && (SELECTED.get().is_some() || env::var_os("WALNUT_DB").is_some())
        && crate::workspace::interactive()
    {
        crate::workspace::confirm(&format!("Create workspace {}?", file.display()))?;
    }
    explain(&file, initialize(open_at(&file)?, Some(&file)))
}

pub fn initialize(mut db: Connection, file: Option<&std::path::Path>) -> Result<Connection> {
    if needs_upgrade(&db)? {
        let data = seeds()?;
        db.execute_batch("PRAGMA foreign_keys=OFF;")?;
        let migrated = (|| -> Result<Option<String>> {
            let tx = db.immediate()?;
            let mut notice = None;
            if needs_upgrade(&tx)? {
                if let Some(path) = file.filter(|p| *p != std::path::Path::new(":memory:")) {
                    let version = tx.scalar::<i64>("PRAGMA user_version", [])?;
                    notice = Some(
                        if version == 0
                            && !tx
                                .scalar::<bool>("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [])?
                        {
                            format!("Created workspace {}", path.display())
                        } else {
                            let backup = crate::workspace::managed_backup(path)?;
                            format!(
                                "Upgraded {} from schema {version} to {SCHEMA_VERSION} · backup {}",
                                path.display(),
                                backup.display()
                            )
                        },
                    );
                }
                let had_recall = tx.table_exists(None, "_recall")?;
                tx.execute_batch(
                    "DROP VIEW IF EXISTS _executions; DROP VIEW IF EXISTS _replay_examples; DROP VIEW IF EXISTS _verified_programs;
                    DROP VIEW IF EXISTS _team_board; DROP INDEX IF EXISTS _team_sources;",
                )?;
                if tx.scalar::<bool>(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='_team_tasks' AND instr(sql,'session TEXT UNIQUE')>0)",
                    [],
                )? {
                    add_column(&tx, "_team_tasks", "model TEXT")?;
                    let head = "CREATE TABLE IF NOT EXISTS _team_tasks ";
                    let start = SCHEMA.find(head).ok_or("missing _team_tasks schema")?;
                    let end = start + SCHEMA[start..].find(';').ok_or("missing _team_tasks schema")?;
                    let ddl = SCHEMA[start..end].replacen("_team_tasks (", "_new_team_tasks (", 1);
                    let cols = "id,budget,parent,depth,owner,agent,task,state,session,turn,result,error,attempts,created,finished,request_key,model";
                    tx.execute_batch(&format!(
                        "{ddl}; INSERT INTO _new_team_tasks({cols}) SELECT {cols} FROM _team_tasks; DROP TABLE _team_tasks; ALTER TABLE _new_team_tasks RENAME TO _team_tasks;"
                    ))?;
                }
                tx.execute_batch(SCHEMA)?;
                if !had_recall {
                    tx.execute_batch(&format!(
                        "INSERT INTO _recall(rowid,question,answer)
                    SELECT u.id,json_extract(u.body,'$'),json_extract(e.body,'$.answer')
                    FROM _log e JOIN _log u ON u.id=e.turn
                    WHERE e.kind='end' AND u.id IN (SELECT id FROM _log WHERE {CHAT_USER})"
                    ))?;
                }
                for (table, column) in [
                    ("outbox", "claim TEXT"),
                    ("outbox", "claimed_until REAL"),
                    ("_wasm_artifacts", "precompiled BLOB"),
                    ("_wasm_artifacts", "precompiled_key TEXT"),
                    ("_wasm_branches", "diff_summary TEXT"),
                    ("_wasm_branches", "path TEXT"),
                    ("_usage", "cache_write_tokens INT"),
                    ("_team_tasks", "model TEXT"),
                ] {
                    add_column(&tx, table, column)?;
                }
                constrain(
                    &tx,
                    "outbox",
                    "CHECK (status IN",
                    "status NOT IN ('pending','sent','failed','unknown') OR attempts<0 OR (claim IS NULL)<>(claimed_until IS NULL)",
                    "id,kind,payload,key,status,attempts,error,at,claim,claimed_until",
                    "id",
                    "have an unknown status or a partial claim",
                )?;
                constrain(
                    &tx,
                    "_wasm_effects",
                    "CHECK ((response IS NULL)",
                    "(response IS NULL)<>(ok IS NULL) OR ok NOT IN (0,1)",
                    "turn,call_id,seq,kind,request_hash,request,response,ok,fuel_used",
                    "turn||'/'||call_id||'/'||seq",
                    "have a response without a result flag, or the reverse",
                )?;
                for table in RETIRED {
                    if tx.table_exists(None, table)?
                        && !tx
                            .scalar::<bool>(&format!("SELECT EXISTS(SELECT 1 FROM {table})"), [])?
                    {
                        tx.execute_batch(&format!("DROP TABLE {table}"))?;
                    }
                }
                if !tx.table_exists(None, "_team_peers")? {
                    tx.execute_batch("DROP TABLE IF EXISTS _team_identity")?;
                }
                seed(&tx, data)?;
                tx.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION}"))?;
            }
            tx.commit()?;
            Ok(notice)
        })();
        let _ = db.execute_batch("PRAGMA foreign_keys=ON;");
        let notice = migrated?;
        if let Some(message) = notice {
            eprintln!("{message}");
        }
        crate::wasm::sync_registry(&db)?;
    }
    Ok(db)
}

fn constrain(
    tx: &Connection,
    table: &str,
    marker: &str,
    invalid: &str,
    columns: &str,
    label: &str,
    problem: &str,
) -> Result<()> {
    if tx.scalar::<bool>(
        "SELECT instr(sql,?2)>0 FROM sqlite_schema WHERE type='table' AND name=?1",
        [table, marker],
    )? {
        return Ok(());
    }
    let rows = tx.column::<String>(
        &format!("SELECT CAST({label} AS TEXT) FROM {table} WHERE {invalid} ORDER BY rowid"),
        [],
    )?;
    if !rows.is_empty() {
        eprintln!(
            "{table} rows {} {problem}. The table keeps its old definition without checks. Review these rows with walnut sql.",
            rows.join(", ")
        );
        return Ok(());
    }
    let head = format!("CREATE TABLE IF NOT EXISTS {table} ");
    let start = SCHEMA.find(&head).ok_or("missing table schema")?;
    let end = start + SCHEMA[start..].find(';').ok_or("missing table schema")?;
    let ddl = SCHEMA[start..end].replacen(&format!("{table} ("), "_checked_table (", 1);
    tx.execute_batch(&format!(
        "{ddl}; INSERT INTO _checked_table({columns}) SELECT {columns} FROM {table}; DROP TABLE {table}; ALTER TABLE _checked_table RENAME TO {table};"
    ))?;
    Ok(())
}

pub fn functions(db: &Connection) -> Result<()> {
    db.set_db_config(
        rusqlite::config::DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER,
        false,
    )?;
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8
        | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_scalar_function("py_json", 2, flags, |ctx| {
        crate::local::dumps(&ctx.get::<String>(0)?, ctx.get::<bool>(1)?, false)
            .map_err(|e| rusqlite::Error::UserFunctionError(e.to_string().into()))
    })?;
    db.create_scalar_function("py_repr", 1, flags, |ctx| {
        crate::local::dumps(&ctx.get::<String>(0)?, false, true)
            .map_err(|e| rusqlite::Error::UserFunctionError(e.to_string().into()))
    })?;
    db.create_scalar_function(
        "walnut_sha256",
        1,
        flags | rusqlite::functions::FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| Ok(crate::sha256(ctx.get::<String>(0)?)),
    )?;
    let registry = crate::wasm::attach_registry(db);
    crate::wasm::udf::register(db, registry)?;
    crate::wasm::sync_registry(db)?;
    Ok(())
}
