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

#[derive(Deserialize)]
pub struct Seeds {
    soul: String,
    skills: Vec<(String, String, String)>,
    before_monty: std::collections::BTreeMap<String, (String, String)>,
    previous: Vec<(String, String, String)>,
    pub defaults: Vec<(String, String, bool)>,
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
    let workspace = claim(db, "_workspace_defaults_v2")?;
    let luna = claim(db, "_luna_defaults_v2")?;
    for (skill, section, body) in &data.skills {
        let hashes: &[&str] = match skill.as_str() {
            "specialize" if replay => {
                &["efe04831452a8f91baabeb9d2903fce5815effb8670e5c759d525145a9f3cef7"]
            }
            "workspace" if workspace => {
                &["d623d98817a0f8a88eb0d501d31c478efdd26dcfb7e11746e93866d4377e6720"]
            }
            "python" if direct => {
                &["7f5a447f84fe6282ec568f67451d76c0823e65a8215cf91dffb05398baaf403e"]
            }
            "team" if team => &[
                "a6d06cdf863757298aed96cbda707515f0ee6a4b744afd8613fbc8f6dda65ee2",
                "9112c70342abba84a46cf0b2d1f6f6732a869bef90427fbbb8786649c70a5ea7",
            ],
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

pub fn open() -> Result<(Connection, Seeds)> {
    open_path(&location()?.to_string_lossy())
}

pub fn connect(path: &str) -> Result<Connection> {
    let db = Connection::open(expand(path)?)?;
    functions(&db)?;
    db.busy_timeout(Duration::from_secs(30))?;
    db.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
    db.execute_batch(
        "PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;",
    )?;
    Ok(db)
}

pub fn open_path(path: &str) -> Result<(Connection, Seeds)> {
    let mut db = connect(path)?;
    let data = deser_json::from_str(include_str!("../sql/seeds.json"))?;
    let tx = db.immediate()?;
    tx.execute_batch(include_str!("../sql/schema.sql"))?;
    if !tx.table_exists(None, "_recall")? {
        tx.execute_batch("CREATE VIRTUAL TABLE _recall USING fts5(question, answer, tokenize='porter unicode61');
        INSERT INTO _recall(rowid,question,answer)
        SELECT u.id,json_extract(u.body,'$'),json_extract(e.body,'$.answer')
        FROM _log e JOIN _log u ON u.id=e.turn
        WHERE e.kind='end' AND u.kind='user' AND u.session NOT GLOB 'agent-*' AND u.session NOT GLOB 'scheduled-*'")?;
    }
    for column in ["claim TEXT", "claimed_until REAL"] {
        let name = column.split(' ').next().unwrap_or_default();
        if !tx.scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('outbox') WHERE name=?)",
            [name],
        )? {
            tx.execute_batch(&format!("ALTER TABLE outbox ADD COLUMN {column}"))?;
        }
    }
    seed(&tx, &data)?;
    tx.commit()?;
    Ok((db, data))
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
    Ok(())
}
