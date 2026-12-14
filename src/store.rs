use crate::Result;
use deser::Deserialize;
use rusqlite::{
    Connection, OptionalExtension, Params, Result as SqlResult, TransactionBehavior, params,
    types::FromSql,
};
use std::{env, time::Duration};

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

const SCHEMA_VERSION: i64 = 11;

#[derive(Deserialize)]
pub struct Seeds {
    soul: String,
    previous_soul: String,
    skills: Vec<(String, String, String)>,
    before_monty: std::collections::BTreeMap<String, (String, String)>,
    previous: Vec<(String, String, String)>,
    pub defaults: Vec<(String, String, bool)>,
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

fn digest(db: &Connection, skill: &str, section: &str) -> Result<Option<String>> {
    Ok(db
        .scalar::<String>(
            "SELECT body FROM skills WHERE skill=? AND section=?",
            [skill, section],
        )
        .optional()?
        .map(crate::sha256))
}

fn seed(db: &Connection, data: &Seeds) -> Result<()> {
    if claim(db, "_general_skills_v2")? {
        for (skill, section, old) in &data.previous {
            if digest(db, skill, section)?.as_ref() == Some(old) {
                db.execute(
                    "DELETE FROM skills WHERE skill=? AND section=?",
                    [skill, section],
                )?;
                db.execute("DELETE FROM _skill_seeds WHERE skill=?", [skill])?;
            }
        }
    }
    if claim(db, "_legacy_python_v1")? {
        crate::migration::saved(db)?;
    }
    let direct = claim(db, "_python_host_v1")?;
    let migrate = claim(db, "_monty_v1")?;
    let team = claim(db, "_team_defaults_v3")?;
    let replay = claim(db, "_replay_defaults_v1")?;
    let replay_mcp = claim(db, "_replay_defaults_v2")?;
    let workspace = claim(db, "_workspace_defaults_v2")?;
    let luna = claim(db, "_luna_defaults_v2")?;
    let cpython_py = claim(db, "_cpython_python_v2")?;
    let team_v4 = claim(db, "_team_defaults_v4")?;
    let artifacts = claim(db, "_artifacts_defaults_v1")?;
    for (skill, section, body) in &data.skills {
        let hashes: &[&str] = match skill.as_str() {
            "specialize" if replay || replay_mcp => &[
                "efe04831452a8f91baabeb9d2903fce5815effb8670e5c759d525145a9f3cef7",
                "b6a5492e77c6388c6797937bf7a347af386a2d8e770b65bb754e5873640b4d32",
            ],
            "workspace" if workspace => {
                &["d623d98817a0f8a88eb0d501d31c478efdd26dcfb7e11746e93866d4377e6720"]
            }
            "python" if direct || cpython_py => &[
                "7f5a447f84fe6282ec568f67451d76c0823e65a8215cf91dffb05398baaf403e",
                "02b0a66346dd4f6d611157f2fcf85abeda3d0022825ecf6695e1e8882f97034d",
                "10773c5aae9871a8418bf92c6ade2d14afb227f2b4c33d69406f97a5237c56c4",
            ],
            "team" if team || team_v4 => &[
                "a6d06cdf863757298aed96cbda707515f0ee6a4b744afd8613fbc8f6dda65ee2",
                "9112c70342abba84a46cf0b2d1f6f6732a869bef90427fbbb8786649c70a5ea7",
                "eede3bceff14d3854536c45e0b6b24c1870442ec9c7f0789435fb0405fd31928",
            ],
            "artifacts" if artifacts => {
                &["a08abd563af4d6daea6e1e8159c8d966872cd9f3d0a663558480b02c95ec8019"]
            }
            "luna" if luna => &["92ed6e5c7eabc5d0ec3bd52ee772e07809b253e0e025b8aa7814d89075e9426b"],
            _ => &[],
        };
        if !hashes.is_empty()
            && digest(db, skill, section)?.is_some_and(|s| hashes.contains(&s.as_str()))
        {
            db.execute(
                "UPDATE skills SET body=? WHERE skill=? AND section=?",
                [body, skill, section],
            )?;
        }
        let prior = if skill == "python" { "lua" } else { skill };
        if migrate
            && let Some((old_section, hash)) = data.before_monty.get(prior)
            && digest(db, prior, old_section)?.as_ref() == Some(hash)
        {
            db.execute(
                "UPDATE OR IGNORE skills SET skill=?,section=?,body=? WHERE skill=? AND section=?",
                params![skill, section, body, prior, old_section],
            )?;
        }
        if claim(db, skill)? {
            db.execute(
                "INSERT OR IGNORE INTO skills VALUES(?,?,?)",
                params![skill, section, body],
            )?;
        }
    }
    if claim(db, "_soul_v2")? {
        db.execute(
            "UPDATE soul SET text=?1 WHERE text=?2 AND (SELECT count(*) FROM soul)=1",
            [&data.soul, &data.previous_soul],
        )?;
    }
    db.execute(
        "INSERT INTO soul SELECT ? WHERE NOT EXISTS(SELECT 1 FROM soul)",
        [&data.soul],
    )?;
    Ok(())
}

fn expand(path: &str) -> Result<std::path::PathBuf> {
    Ok(match path.strip_prefix("~/") {
        Some(rest) => env::home_dir().ok_or("missing home directory")?.join(rest),
        None => path.into(),
    })
}

pub fn location() -> Result<std::path::PathBuf> {
    expand(&env::var("WALNUT_DB").unwrap_or_else(|_| "~/.walnut.db".into()))
}

pub fn open() -> Result<Connection> {
    open_path(&location()?.to_string_lossy())
}

pub fn connect(path: &str) -> Result<Connection> {
    let mut db = Connection::open(expand(path)?)?;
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

pub fn open_path(path: &str) -> Result<Connection> {
    let mut db = connect(path)?;
    if db.scalar::<i64>("PRAGMA user_version", [])? < SCHEMA_VERSION {
        let data = seeds()?;
        let tx = db.immediate()?;
        if tx.scalar::<i64>("PRAGMA user_version", [])? < SCHEMA_VERSION {
            tx.execute_batch(include_str!("../sql/schema.sql"))?;
            tx.execute_batch(include_str!("../sql/workspace.sql"))?;
            if !tx.table_exists(None, "_recall")? {
                tx.execute_batch("CREATE VIRTUAL TABLE _recall USING fts5(question, answer, tokenize='porter unicode61');
                INSERT INTO _recall(rowid,question,answer)
                SELECT u.id,json_extract(u.body,'$'),json_extract(e.body,'$.answer')
                FROM _log e JOIN _log u ON u.id=e.turn
                WHERE e.kind='end' AND u.kind='user' AND u.session NOT GLOB 'agent-*' AND u.session NOT GLOB 'scheduled-*'")?;
            }
            for (table, column) in [
                ("outbox", "claim TEXT"),
                ("outbox", "claimed_until REAL"),
                ("_wasm_artifacts", "precompiled BLOB"),
                ("_wasm_artifacts", "precompiled_key TEXT"),
                ("_wasm_branches", "diff_summary TEXT"),
                ("_wasm_branches", "path TEXT"),
            ] {
                let name = column.split(' ').next().unwrap_or_default();
                if !tx.scalar::<bool>(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?) WHERE name=?)",
                    [table, name],
                )? {
                    tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column}"))?;
                }
            }
            seed(&tx, data)?;
            tx.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION}"))?;
        }
        tx.commit()?;
    }
    crate::wasm::sync_registry(&db)?;
    Ok(db)
}

pub fn functions(db: &Connection) -> Result<()> {
    db.set_db_config(
        rusqlite::config::DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER,
        false,
    )?;
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8
        | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_scalar_function("walnut_retry", 3, flags, |ctx| {
        Ok(crate::retry::pending(ctx.get(0)?, ctx.get(1)?, ctx.get(2)?))
    })?;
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
