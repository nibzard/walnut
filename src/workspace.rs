use crate::{
    Result,
    store::{self, CHAT_USER, Query},
};
use rusqlite::{
    Connection, OpenFlags,
    backup::{Backup, NO_PROGRESS, StepResult},
};
use std::{
    fs,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
};

pub fn interactive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

pub fn confirm(question: &str) -> Result<()> {
    if !interactive() {
        return Err("workspace change requires interactive confirmation".into());
    }
    eprint!("{question} [y/N] ");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    match answer.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => Ok(()),
        _ => Err("cancelled".into()),
    }
}

fn read(path: &Path) -> Result<Connection> {
    if !path.is_file() {
        return Err(format!("no workspace file at {}", path.display()).into());
    }
    Ok(Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}

fn directory(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".backups");
    name.into()
}

fn backups(path: &Path) -> Result<Vec<PathBuf>> {
    let dir = directory(path);
    let mut files = Vec::new();
    if dir.try_exists()? {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_file()
                && entry.path().extension().is_some_and(|ext| ext == "db")
            {
                files.push(entry.path());
            }
        }
        files.sort();
    }
    Ok(files)
}

fn destination(path: &Path) -> PathBuf {
    let id = jiff::Timestamp::now()
        .strftime("%Y%m%d-%H%M%S-%9f")
        .to_string();
    directory(path).join(format!("{id}.db"))
}

pub fn staged(
    target: &Path,
    write: impl FnOnce(&mut tempfile::NamedTempFile) -> Result<()>,
) -> Result<(tempfile::NamedTempFile, &Path)> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    write(&mut file)?;
    file.as_file().sync_all()?;
    Ok((file, parent))
}

fn save(db: &Connection, target: &Path) -> Result<()> {
    let (file, parent) = staged(target, |file| {
        Ok(db.backup("main", file.path(), NO_PROGRESS)?)
    })?;
    file.persist_noclobber(target).map_err(|e| e.error)?;
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

fn managed(db: &Connection, path: &Path, target: &Path) -> Result<()> {
    fs::create_dir_all(directory(path)).map_err(|e| {
        format!(
            "cannot create backup directory {}: {e}",
            directory(path).display()
        )
    })?;
    save(db, target).map_err(|e| format!("cannot save backup {}: {e}", target.display()).into())
}

pub fn managed_backup(path: &Path) -> Result<PathBuf> {
    let target = destination(path);
    managed(&read(path)?, path, &target)?;
    Ok(target)
}

pub fn info(path: &Path) -> Result<()> {
    let db = read(path)?;
    let version = db.scalar::<i64>("PRAGMA user_version", [])?;
    println!("Workspace       {}", path.display());
    println!(
        "Schema          {version} (supported {})",
        store::SCHEMA_VERSION
    );
    println!(
        "Size            {} bytes",
        db.scalar::<i64>(
            "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
            []
        )?
    );
    if version == store::SCHEMA_VERSION {
        let chats = format!("SELECT count(DISTINCT session) FROM _log WHERE {CHAT_USER}");
        let custom = format!(
            "SELECT count(DISTINCT skill) FROM skills WHERE skill NOT IN (SELECT value FROM json_each('{}'))",
            store::shipped_skills()?
        );
        for (label, sql) in [
            ("Conversations", chats.as_str()),
            ("Custom skills", custom.as_str()),
            ("Memories", "SELECT count(*) FROM walnut_memory"),
            ("Imports", "SELECT count(*) FROM _artifacts"),
            ("Files", "SELECT count(*) FROM fs_entries WHERE kind='file'"),
            (
                "Schedules",
                "SELECT count(*) FROM _schedules WHERE due_at IS NOT NULL",
            ),
        ] {
            let count = db.scalar::<i64>(sql, [])?;
            println!("{label:16}{count}");
        }
    }
    match backups(path) {
        Ok(files) => match files.last() {
            Some(file) => println!("Last backup     {}", file.display()),
            None => println!("Last backup     none"),
        },
        Err(e) => eprintln!("Cannot list backups in {}: {e}", directory(path).display()),
    }
    Ok(())
}

fn validate(db: &Connection) -> Result<()> {
    if !db.table_exists(None, "_log")? || !db.table_exists(None, "skills")? {
        return Err("expected a Walnut workspace".into());
    }
    Ok(())
}

pub fn replace(path: &Path, restore: Option<&str>) -> Result<()> {
    let target = destination(path);
    let exists = path.try_exists()?;
    let source = if let Some(id) = restore {
        let file = backups(path)?
            .into_iter()
            .find(|f| f.file_stem().is_some_and(|s| s == id))
            .map_or_else(|| store::expand(id), Ok)?;
        let db = read(&file)?;
        if exists && file.canonicalize()? == path.canonicalize()? {
            return Err("choose a different file to restore".into());
        }
        db.execute_batch("BEGIN")?;
        validate(&db)?;
        store::is_new(&db)?;
        if db.scalar::<String>("PRAGMA quick_check", [])? != "ok" {
            return Err("backup failed SQLite checks".into());
        }
        eprintln!(
            "Restore {} including saved schedules and pending work.",
            file.display()
        );
        db
    } else {
        eprintln!(
            "Start from defaults without previous chats, memory, custom skills, files or schedules."
        );
        store::initialize(store::connect(":memory:")?, None)?
    };
    if exists {
        eprintln!("Save {} as {}", path.display(), target.display());
    }
    confirm(&format!(
        "{} workspace {}?",
        if exists { "Replace" } else { "Create" },
        path.display()
    ))?;
    if !exists {
        return save(&source, path);
    }
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(std::time::Duration::ZERO)?;
    db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;")
        .map_err(|e| {
            format!(
                "cannot lock {} ({e}). Close other chats and workers first",
                path.display()
            )
        })?;
    validate(&db)?;
    managed(&db, path, &target)?;
    eprintln!("Saved {}", target.display());
    if !matches!(Backup::new(&source, &mut db)?.step(-1)?, StepResult::Done) {
        return Err("workspace replacement did not complete".into());
    }
    Ok(())
}

pub fn command(cmd: &str, args: &[String], grants: &[String]) -> Result<()> {
    let path = store::location()?;
    match (cmd, args) {
        ("info", []) => store::explain(&path, info(&path)),
        ("backup", []) => {
            let file = managed_backup(&path)?;
            println!("{}", file.display());
            Ok(())
        }
        ("backup", [file]) => save(&read(&path)?, &store::expand(file)?),
        ("backups", []) => {
            let files = backups(&path)?;
            if files.is_empty() {
                println!("No managed backups for {}", path.display());
            }
            for file in files.iter().rev() {
                println!(
                    "{}  {}",
                    file.file_stem().unwrap().to_string_lossy(),
                    file.display()
                );
            }
            Ok(())
        }
        ("restore", [id]) => {
            replace(&path, Some(id))?;
            eprintln!("Restored {}", path.display());
            Ok(())
        }
        ("--fresh", []) => {
            replace(&path, None)?;
            crate::chat::chat(&[], grants)
        }
        _ => Err("usage: walnut [--db PATH] info | backup [PATH] | backups | restore ID_OR_PATH | --fresh".into()),
    }
}

pub fn portable(path: &str, profile: &str, items: &[String]) -> Result<()> {
    let source = store::open()?;
    let _snapshot = source.unchecked_transaction()?;
    let target = store::expand(path)?;
    if items.is_empty() {
        return Err("select skill:NAME, soul or, with --share, file:ID or schedule:ID".into());
    }
    let (file, parent) = staged(&target, |file| {
        let mut dest = store::initialize(
            store::connect(file.path().to_str().ok_or("invalid path")?)?,
            None,
        )?;
        let tx = dest.immediate()?;
        for item in items {
            if item == "soul" {
                let text: String = source.scalar("SELECT text FROM soul", [])?;
                tx.execute("UPDATE soul SET text=?", [text])?;
            } else if let Some(name) = item.strip_prefix("skill:") {
                let rows = source.tuples::<(String, String)>(
                    "SELECT section,body FROM skills WHERE skill=?",
                    [name],
                )?;
                if rows.is_empty() {
                    return Err(format!("unknown skill {name}").into());
                }
                tx.execute("DELETE FROM skills WHERE skill=?", [name])?;
                for (section, body) in rows {
                    tx.execute("INSERT INTO skills VALUES(?,?,?)", [name, &section, &body])?;
                }
            } else if let Some(id) = item.strip_prefix("schedule:")
                && profile == "--share"
            {
                let (prompt,repeat,cadence,zone,wall):(String,Option<i64>,Option<String>,Option<String>,Option<String>)=source.tuple("SELECT prompt,repeat_seconds,cadence,zone,wall FROM _schedules WHERE id=? AND id NOT IN (SELECT schedule FROM _team_schedules)",[id.parse::<i64>()?])?;
                tx.execute("INSERT INTO _schedules(prompt,repeat_seconds,cadence,zone,wall) VALUES(?,?,?,?,?)",rusqlite::params![prompt,repeat,cadence,zone,wall])?;
                if crate::schedule::is_reminder(&source, id.parse()?)? {
                    crate::schedule::mark_reminder(&tx, tx.last_insert_rowid())?;
                }
            } else if let Some(id) = item.strip_prefix("file:")
                && profile == "--share"
            {
                crate::artifact::copy_selected(&source, &tx, id.parse()?)?;
            } else {
                return Err(
                    "select skill:NAME, soul or, with --share, file:ID or schedule:ID".into(),
                );
            }
        }
        tx.commit()?;
        dest.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
        Ok(())
    })?;
    file.persist_noclobber(&target).map_err(|e| e.error)?;
    fs::File::open(parent)?.sync_all()?;
    eprintln!("Review selected content for private text before sharing.");
    Ok(())
}

fn read_nut(path: &Path) -> Result<Connection> {
    let db = read(path)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; BEGIN")?;
    validate(&db)?;
    if store::is_new(&db)? || !store::is_nut(&db)? {
        return Err("expected a Nut with a supported format".into());
    }
    Ok(db)
}

fn transfer(source: &Connection, path: &Path) -> Result<()> {
    if source.scalar::<bool>(
        &format!(
            "SELECT EXISTS({})
        OR EXISTS(SELECT 1 FROM outbox WHERE status IN ('pending','unknown'))
        OR EXISTS(SELECT 1 FROM _schedules WHERE due_at IS NOT NULL)
        OR EXISTS(SELECT 1 FROM _jobs WHERE done=0)",
            crate::runtime::OPEN
        ),
        [],
    )? {
        return Err("resolve pending work and pause schedules before export".into());
    }
    let scratch = tempfile::NamedTempFile::new()?;
    source.backup("main", scratch.path(), NO_PROGRESS)?;
    let db = Connection::open(scratch.path())?;
    store::functions(&db)?;
    db.execute_batch(
        "PRAGMA journal_mode=DELETE;
        PRAGMA foreign_keys=ON;
        PRAGMA secure_delete=ON;
        BEGIN;
        DELETE FROM _secrets;
        DELETE FROM _providers;
        DELETE FROM _mcp_servers;
        DELETE FROM _runs;
        COMMIT;",
    )?;
    if db.scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM _secrets)
        OR EXISTS(SELECT 1 FROM _mcp_oauth)
        OR EXISTS(SELECT 1 FROM _mcp_servers)
        OR EXISTS(SELECT 1 FROM _providers)",
        [],
    )? {
        return Err("could not remove credentials".into());
    }
    db.backup("main", path, NO_PROGRESS)?;
    Ok(())
}

pub struct NutIdentity {
    pub id: String,
    pub name: String,
    pub format: i64,
    pub schema: i64,
    pub born: jiff::Timestamp,
}

pub fn hatch_nut(path: &Path) -> Result<()> {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("missing Nut name")?;
    let (file, parent) = staged(path, |file| {
        let db = store::initialize(Connection::open(file.path())?, None)?;
        db.execute_batch(
            "PRAGMA application_id=0x4e555431;
            CREATE TABLE _nut (
            format INTEGER PRIMARY KEY CHECK(format=1), id TEXT NOT NULL,
            name TEXT NOT NULL, born INTEGER NOT NULL, appearance TEXT NOT NULL
        ) STRICT;",
        )?;
        db.execute(
            "INSERT INTO _nut VALUES(1,?,?,unixepoch(),lower(hex(randomblob(16))))",
            rusqlite::params![uuid::Uuid::new_v4().to_string(), name],
        )?;
        checked(file.path())
    })?;
    land(file, path, parent)
}

pub fn inspect_nut(path: &Path) -> Result<NutIdentity> {
    let db = read_nut(path)?;
    let (id, name, format, born): (String, String, i64, i64) =
        db.tuple("SELECT id,name,format,born FROM _nut", [])?;
    Ok(NutIdentity {
        id,
        name,
        format,
        schema: store::SCHEMA_VERSION,
        born: jiff::Timestamp::from_second(born)?,
    })
}

pub fn export_nut(source: &Path, target: &Path) -> Result<()> {
    let (file, parent) = staged(target, |file| {
        transfer(&read_nut(source)?, file.path())?;
        checked(file.path())
    })?;
    land(file, target, parent)
}

fn checked(path: &Path) -> Result<()> {
    let check = read_nut(path)?;
    store::functions(&check)?;
    if check.scalar::<String>("PRAGMA integrity_check", [])? != "ok" {
        return Err("Nut failed SQLite checks".into());
    }
    Ok(())
}

fn land(file: tempfile::NamedTempFile, target: &Path, parent: &Path) -> Result<()> {
    file.persist_noclobber(target).map_err(|e| e.error)?;
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

pub fn nut(cmd: &str, args: &[String]) -> Result<()> {
    let (target, source) = match (cmd, args) {
        ("hatch" | "inspect", [path]) => (path, None),
        ("export", [from, to]) => (to, Some(from)),
        _ => {
            return Err(
                "use walnut hatch NAME.nut, inspect PATH.nut or export SOURCE.nut COPY.nut".into(),
            );
        }
    };
    let target = store::expand(target)?;
    if target.extension().is_none_or(|ext| ext != "nut") {
        return Err("use a .nut file name".into());
    }
    if cmd == "inspect" {
        let nut = inspect_nut(&target)?;
        println!(
            "Name  {:?}\nBorn  {} UTC\nSchema  {}\nID  {}",
            nut.name,
            nut.born.strftime("%Y-%m-%d %H:%M:%S"),
            nut.schema,
            nut.id
        );
        return Ok(());
    }
    if let Some(from) = source {
        export_nut(&store::expand(from)?, &target)?;
        eprintln!("Private copy. Chats, files and code can contain sensitive data.");
    } else {
        hatch_nut(&target)?;
    }
    println!("{}", target.display());
    Ok(())
}
