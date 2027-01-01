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

pub const SCHEMA_VERSION: i64 = 35;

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

pub fn shipped_skills() -> Result<String> {
    let names: Vec<&str> = seeds()?
        .skills
        .iter()
        .map(|(skill, _, _)| skill.as_str())
        .collect();
    Ok(deser_json::to_string(&names)?)
}

fn seed(db: &Connection) -> Result<()> {
    let data = seeds()?;
    for (skill, section, body) in &data.skills {
        db.execute(
            "INSERT INTO skills VALUES(?,?,?)",
            params![skill, section, body],
        )?;
    }
    db.execute("INSERT INTO soul VALUES(?)", [&data.soul])?;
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

pub fn is_nut(db: &Connection) -> Result<bool> {
    if db.scalar::<i64>("PRAGMA application_id", [])? != 0x4e555431 {
        return Ok(false);
    }
    if !db.table_exists(None, "_nut")?
        || !db.scalar::<bool>("SELECT count(*)=1 AND min(format)=1 FROM _nut", [])?
    {
        return Err("unsupported Nut format".into());
    }
    Ok(true)
}

fn ready(mut db: Connection) -> Result<Connection> {
    is_new(&db)?;
    if is_nut(&db)? {
        db.execute_batch("PRAGMA secure_delete=ON")?;
    }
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

pub fn is_new(db: &Connection) -> Result<bool> {
    match db.scalar::<i64>("PRAGMA user_version", [])? {
        0 => Ok(true),
        SCHEMA_VERSION => Ok(false),
        version => Err(format!("the workspace has schema {version}, and this Walnut reads only schema {SCHEMA_VERSION}. Open it with the Walnut that made it, or run walnut --fresh to save a backup and start again").into()),
    }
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

pub fn initialize(mut db: Connection, file: Option<&Path>) -> Result<Connection> {
    if is_new(&db)? {
        let tx = db.immediate()?;
        if is_new(&tx)? {
            let used = tx.scalar::<bool>("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [])?;
            tx.execute_batch(include_str!("../sql/schema.sql"))
                .map_err(|e| match e {
                    rusqlite::Error::SqlInputError { msg, .. } => {
                        format!("cannot add Walnut to this database: {msg}").into()
                    }
                    e => Box::<dyn std::error::Error>::from(e),
                })?;
            seed(&tx)?;
            let notice = match file.filter(|p| *p != Path::new(":memory:")) {
                Some(path) if used => Some(format!(
                    "Added Walnut to {} · backup {}",
                    path.display(),
                    crate::workspace::managed_backup(path)?.display()
                )),
                Some(path) => Some(format!("Created workspace {}", path.display())),
                None => None,
            };
            tx.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION}"))?;
            tx.commit()?;
            if let Some(message) = notice {
                eprintln!("{message}");
            }
        }
    }
    Ok(db)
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
    db.create_scalar_function(
        "walnut_image_url",
        2,
        flags | rusqlite::functions::FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| {
            let format: String = ctx.get(0)?;
            let bytes: Vec<u8> = ctx.get(1)?;
            let mime = match format.to_ascii_lowercase().as_str() {
                "png" => "image/png",
                "webp" => "image/webp",
                "gif" => "image/gif",
                _ => "image/jpeg",
            };
            let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
            Ok(format!("data:{mime};base64,{encoded}"))
        },
    )?;
    let registry = crate::wasm::attach_registry(db);
    crate::wasm::udf::register(db, registry)?;
    crate::wasm::sync_registry(db)?;
    Ok(())
}
