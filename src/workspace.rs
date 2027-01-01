use crate::nut_edit::TITLE;
use crate::{
    Result,
    store::{self, CHAT_USER, Query},
};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension,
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

fn export_blocked(source: &Connection) -> Result<bool> {
    Ok(source.scalar(
        &format!(
            "SELECT EXISTS({})
        OR EXISTS(SELECT 1 FROM outbox WHERE status IN ('pending','unknown'))
        OR EXISTS(SELECT 1 FROM _schedules WHERE due_at IS NOT NULL)
        OR EXISTS(SELECT 1 FROM _jobs WHERE done=0)",
            crate::runtime::OPEN
        ),
        [],
    )?)
}

fn transfer(source: &Connection, path: &Path) -> Result<()> {
    if export_blocked(source)? {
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
        DELETE FROM _wasm_branches;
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
    pub appearance: String,
}

#[derive(deser::Serialize)]
pub struct NutMessage {
    pub id: i64,
    pub role: String,
    pub text: String,
    pub at: i64,
    pub image_ids: Vec<i64>,
    pub layout: Option<crate::reply::Layout>,
    pub view: Option<NutView>,
}

#[derive(deser::Serialize)]
pub struct NutView {
    pub id: i64,
    pub blocks: String,
}

#[derive(deser::Serialize)]
pub struct NutCollection {
    pub name: String,
    pub rows: i64,
}

#[derive(deser::Serialize)]
pub struct NutSession {
    pub id: String,
    pub title: String,
    pub messages: i64,
    pub updated_at: i64,
}

#[derive(deser::Serialize)]
pub struct NutOverview {
    pub id: String,
    pub name: String,
    pub format: i64,
    pub schema: i64,
    pub born: i64,
    pub appearance: String,
    pub bytes: i64,
    pub conversations: i64,
    pub custom_skills: i64,
    pub files: i64,
    pub export_ready: bool,
    pub model: String,
    pub effort: String,
    pub active_session: String,
    pub memories: Vec<String>,
    pub skill_names: Vec<String>,
    pub collections: Vec<NutCollection>,
    pub sessions: Vec<NutSession>,
    pub messages: Vec<NutMessage>,
    pub unfinished: bool,
    pub pending_question: bool,
}

pub fn nut_soul(name: &str) -> String {
    format!(
        "You are {name}, a personal AI bot living inside a portable Walnut (.nut) file. One SQLite file carries your identity, conversations, memories, saved tables, files, and learned skills across devices—iPhone, Mac, and Linux. Answer concisely, clearly, and warmly with quiet wit; substance always comes first. Claim only work, memories, and results actually recorded in your workspace."
    )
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
        db.execute("UPDATE soul SET text=?", [nut_soul(name)])?;
        db.execute(
            "INSERT OR REPLACE INTO _config(k,v) VALUES('effort_mode','fixed'),('effort','low')",
            [],
        )?;
        checked(file.path())
    })?;
    land(file, path, parent)
}

pub fn inspect_nut(path: &Path) -> Result<NutIdentity> {
    let db = read_nut(path)?;
    let (id, name, format, born, appearance): (String, String, i64, i64, String) =
        db.tuple("SELECT id,name,format,born,appearance FROM _nut", [])?;
    Ok(NutIdentity {
        id,
        name,
        format,
        schema: store::SCHEMA_VERSION,
        born: jiff::Timestamp::from_second(born)?,
        appearance,
    })
}

pub fn nut_overview(path: &Path) -> Result<NutOverview> {
    nut_overview_session(path, None)
}

pub fn nut_overview_session(path: &Path, requested_session: Option<&str>) -> Result<NutOverview> {
    let db = read_nut(path)?;
    let (id, name, format, born, appearance): (String, String, i64, i64, String) =
        db.tuple("SELECT id,name,format,born,appearance FROM _nut", [])?;
    let bytes: i64 = db.scalar(
        "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
        [],
    )?;
    let conversations: i64 = db.scalar(
        &format!("SELECT count(DISTINCT session) FROM _log WHERE {CHAT_USER}"),
        [],
    )?;
    let shipped = store::shipped_skills()?;
    let skill_names: Vec<String> = db.column(
        "SELECT DISTINCT skill FROM skills WHERE skill NOT IN (SELECT value FROM json_each(?)) ORDER BY skill LIMIT 30",
        [shipped],
    )?;
    let custom_skills = skill_names.len() as i64;
    let table_names: Vec<String> = db.column(
        "SELECT name FROM sqlite_schema
         WHERE type='table' AND name NOT GLOB '_*' AND name NOT GLOB 'sqlite_*'
           AND name NOT GLOB 'recall*'
           AND name NOT IN ('outbox','skills','soul','walnut_memory','fs_blobs','fs_entries')
         ORDER BY name LIMIT 30",
        [],
    )?;
    let mut collections = Vec::new();
    for table in table_names {
        let quoted = format!("\"{}\"", table.replace('"', "\"\""));
        if let Ok(rows) = db.scalar::<i64>(&format!("SELECT count(*) FROM {quoted}"), []) {
            collections.push(NutCollection { name: table, rows });
        }
    }
    let files: i64 = db.scalar(
        "SELECT (SELECT count(*) FROM _artifacts) + (SELECT count(*) FROM fs_entries WHERE kind='file')",
        [],
    )?;
    let memories: Vec<String> = db.column(
        "SELECT fact FROM walnut_memory ORDER BY id DESC LIMIT 50",
        [],
    )?;
    let export_ready = !export_blocked(&db)?;
    let model = crate::model::configured(&db)?;
    let effort_mode: String = db
        .scalar(
            "SELECT coalesce((SELECT v FROM _config WHERE k='effort_mode'),'auto')",
            [],
        )
        .unwrap_or_else(|_| "auto".into());
    let raw_effort: String = db
        .scalar(
            "SELECT coalesce((SELECT v FROM _config WHERE k='effort'),'low')",
            [],
        )
        .unwrap_or_else(|_| "low".into());
    let effort = if effort_mode == "fixed" {
        match raw_effort.as_str() {
            "low" | "medium" | "high" => raw_effort,
            _ => "low".into(),
        }
    } else {
        "low".into()
    };
    let sessions: Vec<NutSession> = db
        .tuples::<(String, String, i64, i64)>(
            &format!(
                "SELECT session,
                    coalesce((SELECT v FROM _config WHERE k='{TITLE}'||l.session),
                             (SELECT substr(json_extract(u.body,'$'),1,80) FROM _log u
                              WHERE u.session=l.session AND u.kind='user' AND json_type(u.body,'$') IS 'text'
                              ORDER BY u.id ASC LIMIT 1), 'Chat') AS title,
                    count(*) FILTER (WHERE kind='user' OR (kind='end' AND json_type(body,'$.answer') IS 'text')) AS messages,
                    coalesce(CAST(max(at) AS INTEGER), 0) AS updated_at
                 FROM _log l
                 WHERE session IN (SELECT DISTINCT session FROM _log WHERE {CHAT_USER})
                 GROUP BY session
                 ORDER BY max(id) DESC
                 LIMIT 200"
            ),
            [],
        )?
        .into_iter()
        .map(|(id, title, messages, updated_at)| NutSession {
            id,
            title,
            messages,
            updated_at,
        })
        .collect();
    let latest_session: Option<String> = sessions.first().map(|s| s.id.clone());
    let active_session = match requested_session.filter(|s| !s.trim().is_empty()) {
        Some(selected) => selected.to_owned(),
        None => latest_session.unwrap_or_else(|| "pocket".into()),
    };
    let raw_messages = db.tuples::<(i64, i64, String, String, i64, Option<String>, Option<i64>, Option<String>)>(
        "SELECT m.id, m.turn, role, text, m.at, layout, v.id, v.body->'view' FROM (
            SELECT id, turn, 'user' AS role, json_extract(body, '$') AS text, coalesce(CAST(at AS INTEGER), 0) AS at, NULL AS layout
            FROM _log
            WHERE session = ?1 AND kind = 'user' AND json_type(body, '$') IS 'text'
            UNION ALL
            SELECT id, turn, 'assistant' AS role, json_extract(body, '$.answer') AS text, coalesce(CAST(at AS INTEGER), 0) AS at,
                (SELECT l.body FROM _log l WHERE l.turn = _log.turn AND l.kind = 'layout' ORDER BY l.id DESC LIMIT 1)
            FROM _log
            WHERE session = ?1 AND kind = 'end' AND json_type(body, '$.answer') IS 'text'
            UNION ALL
            SELECT id, turn, 'assistant', json_extract(body, '$'), coalesce(CAST(at AS INTEGER), 0), NULL
            FROM _log WHERE session = ?1 AND kind = 'question'
            UNION ALL
            SELECT id, turn, 'user', substr(json_extract(body, '$'), instr(json_extract(body, '$'), ': ') + 2),
                coalesce(CAST(at AS INTEGER), 0), NULL
            FROM _log WHERE session = ?1 AND kind = 'clarification'
            ORDER BY id DESC LIMIT 1000
        ) m LEFT JOIN _log v ON role = 'assistant' AND v.id = (
            SELECT max(l.id) FROM _log l WHERE l.turn = m.turn AND l.kind = 'view' AND l.id < m.id
        ) ORDER BY m.id ASC",
        [&active_session],
    )?;
    let mut messages = Vec::with_capacity(raw_messages.len());
    for (msg_id, turn_id, role, text, at, layout, view, blocks) in raw_messages {
        let image_ids = if role == "user" {
            db.column::<i64>(
                concat!(
                    include_str!("../sql/message-photos.sql"),
                    "SELECT id FROM message_photos WHERE turn_id=? AND message=? ORDER BY id"
                ),
                [turn_id, msg_id],
            )?
        } else {
            Vec::new()
        };
        messages.push(NutMessage {
            id: msg_id,
            role,
            text,
            at,
            image_ids,
            layout: layout.and_then(|body| deser_json::from_str(&body).ok()),
            view: view.zip(blocks).map(|(id, blocks)| NutView { id, blocks }),
        });
    }
    let open = crate::runtime::open_turn(&db, &active_session)?;
    let pending_question = match open {
        Some(turn) => crate::questions::pending(&db, turn)?.is_some(),
        None => false,
    };
    Ok(NutOverview {
        id,
        name,
        format,
        schema: store::SCHEMA_VERSION,
        born,
        appearance,
        bytes,
        conversations,
        custom_skills,
        files,
        export_ready,
        model,
        effort,
        active_session,
        memories,
        skill_names,
        collections,
        sessions,
        messages,
        unfinished: open.is_some() && !pending_question,
        pending_question,
    })
}

pub fn nut_overview_json(path: &Path) -> Result<String> {
    Ok(deser_json::to_string(&nut_overview(path)?)?)
}

pub fn nut_overview_json_for_session(path: &Path, session: Option<&str>) -> Result<String> {
    Ok(deser_json::to_string(&nut_overview_session(
        path, session,
    )?)?)
}

pub fn set_nut_settings(path: &Path, model: Option<&str>, effort: Option<&str>) -> Result<()> {
    let text_path = path.to_str().ok_or("invalid Nut path")?;
    let mut db = store::connect(text_path)?;
    if !store::is_nut(&db)? {
        return Err("file is not a Nut".into());
    }
    let tx = db.immediate()?;
    if let Some(model) = model.map(str::trim).filter(|m| !m.is_empty()) {
        tx.execute(
            "INSERT OR REPLACE INTO _config(k,v) VALUES('model',?)",
            [model],
        )?;
    }
    if let Some(effort) = effort.map(str::trim).filter(|e| !e.is_empty()) {
        if !matches!(effort, "low" | "medium" | "high") {
            return Err("effort must be low, medium, or high".into());
        }
        tx.execute(
            "INSERT OR REPLACE INTO _config(k,v) VALUES('effort_mode','fixed'),('effort',?)",
            [effort],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn read_nut_artifact(path: &Path, artifact_id: i64) -> Result<Vec<u8>> {
    let db = read_nut(path)?;
    let bytes: Vec<u8> = db.scalar("SELECT content FROM _artifacts WHERE id = ?", [artifact_id])?;
    Ok(bytes)
}

pub fn calculate_nut(path: &Path, skill: &str, value: i64) -> Result<String> {
    crate::reply::calculate(&mut read_nut(path)?, skill, value)
}

pub fn redraw_nut(path: &Path, view: i64, input: &str) -> Result<String> {
    crate::reply::redraw(&mut read_nut(path)?, view, input)
}

pub fn chat_nut(path: &Path, message: &str, api_key: &str) -> Result<String> {
    chat_nut_with_options(path, None, message, api_key, &[])
}

pub fn chat_nut_with_images_json(
    path: &Path,
    requested_session: Option<&str>,
    message: &str,
    api_key: &str,
    image_paths_json: Option<&str>,
) -> Result<String> {
    let owned: Vec<std::path::PathBuf> = match image_paths_json.filter(|s| !s.trim().is_empty()) {
        Some(raw) => deser_json::from_str::<Vec<String>>(raw)?
            .into_iter()
            .map(std::path::PathBuf::from)
            .collect(),
        None => Vec::new(),
    };
    let refs: Vec<&Path> = owned.iter().map(Path::new).collect();
    chat_nut_with_options(path, requested_session, message, api_key, &refs)
}

fn prepare_message(
    db: &mut Connection,
    session: &str,
    message: &str,
    image_paths: &[&Path],
) -> Result<i64> {
    let images = image_paths
        .iter()
        .map(fs::read)
        .collect::<std::io::Result<Vec<_>>>()?;
    let mut clarification = None;
    if let Some(turn) = crate::runtime::open_turn(db, session)? {
        if let Some(question) = crate::questions::pending(db, turn)? {
            clarification = Some((turn, question));
        } else {
            let (id, text): (i64, String) = db.tuple(
                "SELECT id,CASE kind WHEN 'user' THEN json_extract(body, '$')
                    ELSE substr(json_extract(body, '$'), instr(json_extract(body, '$'), ': ') + 2) END
                 FROM _log WHERE turn=? AND kind IN ('user','clarification') ORDER BY id DESC LIMIT 1",
                [turn],
            )?;
            if text == message {
                if images.is_empty() {
                    return Ok(turn);
                }
                let saved = db.column::<String>(
                    concat!(
                        include_str!("../sql/message-photos.sql"),
                        "SELECT digest FROM message_photos WHERE turn_id=? AND message=? ORDER BY id"
                    ),
                    [turn, id],
                )?;
                if saved.into_iter().eq(images.iter().map(crate::sha256)) {
                    return Ok(turn);
                }
            }
            crate::nut_edit::end_turn(db, session)?;
        }
    }
    let tx = db.immediate()?;
    let (turn, message_id) = if let Some((turn, question)) = clarification {
        let id = question.split(' ').next().unwrap_or_default();
        let (_, id) = crate::questions::answer_in(&tx, id, message)?;
        (turn, id)
    } else {
        let id = crate::runtime::start_in(&tx, session, message, &[])?;
        (id, id)
    };
    for (idx, (img_path, bytes)) in image_paths.iter().zip(images).enumerate() {
        let name = img_path
            .file_name()
            .and_then(|s| s.to_str())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("photo-{}.jpg", idx + 1));
        let ext = img_path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .filter(|s| matches!(s.as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif"))
            .unwrap_or_else(|| "jpg".into());
        let artifact = crate::artifact::Artifact {
            name: &name,
            format: &ext,
            content: &bytes,
            source: None,
            inputs: &[],
        }
        .save(&tx, Some(session), Some(turn))?;
        if message_id != turn {
            crate::runtime::log(
                &tx,
                session,
                turn,
                "photo",
                &format!(r#"{{"message":{message_id},"artifact":{artifact}}}"#),
            )?;
        }
    }
    tx.commit()?;
    Ok(turn)
}

pub fn chat_nut_with_options(
    path: &Path,
    requested_session: Option<&str>,
    message: &str,
    api_key: &str,
    image_paths: &[&Path],
) -> Result<String> {
    let trimmed = message.trim();
    let message = if trimmed.is_empty() {
        if image_paths.is_empty() {
            return Err("message is empty".into());
        }
        "Please examine this photo."
    } else {
        trimmed
    };
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err("API key is not set".into());
    }
    let text_path = path.to_str().ok_or("invalid Nut path")?;
    let mut db = store::connect(text_path)?;
    if !store::is_nut(&db)? {
        return Err("file is not a Nut".into());
    }
    crate::local::configure(&[], None);
    let has_effort: bool = db.scalar(
        "SELECT EXISTS(SELECT 1 FROM _config WHERE k='effort_mode')",
        [],
    )?;
    if !has_effort {
        db.execute(
            "INSERT OR REPLACE INTO _config(k,v) VALUES('effort_mode','fixed'),('effort','low')",
            [],
        )?;
    }
    let session: String = match requested_session.map(str::trim).filter(|s| !s.is_empty()) {
        Some(selected) => selected.to_owned(),
        None => db
            .scalar(
                &format!("SELECT session FROM _log WHERE {CHAT_USER} ORDER BY id DESC LIMIT 1"),
                [],
            )
            .optional()?
            .unwrap_or_else(|| "pocket".into()),
    };
    crate::provider::with_host_openai(api_key, || {
        let turn = prepare_message(&mut db, &session, message, image_paths)?;
        if let Some(answer) = crate::runtime::run(&mut db, &session, turn)? {
            return Ok(answer);
        }
        Ok(match crate::questions::pending(&db, turn)? {
            Some(question) => question.split_once(' ').map_or("", |(_, text)| text).into(),
            None => "Turn paused waiting for approval or input.".into(),
        })
    })
}

pub fn export_nut(source: &Path, target: &Path) -> Result<()> {
    copy_nut(source, target, |_| Ok(()))
}

pub fn share_nut(source: &Path, target: &Path) -> Result<bool> {
    let mut kept = false;
    copy_nut(source, target, |copy| {
        kept = keep_base(source, copy)?;
        Ok(())
    })?;
    Ok(kept)
}

fn copy_nut(source: &Path, target: &Path, extra: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let (file, parent) = staged(target, |file| {
        transfer(&read_nut(source)?, file.path())?;
        extra(file.path())?;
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
        ("export" | "share", [from, to]) => (to, Some(from)),
        _ => {
            return Err(
                "use walnut hatch NAME.nut, inspect PATH.nut, share SOURCE.nut COPY.nut or export SOURCE.nut COPY.nut".into(),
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
            nut.id.escape_debug()
        );
        return Ok(());
    }
    if let Some(from) = source {
        let from = store::expand(from)?;
        if cmd == "export" {
            export_nut(&from, &target)?;
        } else if !share_nut(&from, &target)? {
            eprintln!("The collections are too large to keep for a later reconcile.");
        }
        eprintln!("Private copy. Chats, files and code can contain sensitive data.");
    } else {
        hatch_nut(&target)?;
    }
    println!("{}", target.display());
    Ok(())
}

pub fn prefetch_nut(path: &Path, session: &str) -> Result<()> {
    use rusqlite::{Connection, OpenFlags};
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(std::time::Duration::ZERO)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    db.progress_handler(10_000, Some(|| true))?;
    if !store::is_nut(&db)? {
        return Err("file is not a Nut".into());
    }
    for (sql, args) in [
        (
            "SELECT fact FROM walnut_memory ORDER BY id DESC LIMIT 32",
            &[][..],
        ),
        ("SELECT skill FROM skills ORDER BY skill LIMIT 64", &[][..]),
        (
            "SELECT body FROM _log INDEXED BY _log_session WHERE session=? ORDER BY id DESC LIMIT 16",
            &[session][..],
        ),
    ] {
        let mut stmt = db.prepare(sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(args))?;
        while rows.next()?.is_some() {}
    }
    Ok(())
}

const KEPT_BASES: i64 = 8;
const BASE_LIMIT: u64 = 16 << 20;

fn collections(db: &Connection) -> Result<Vec<String>> {
    Ok(db.column(
        "SELECT name FROM pragma_table_list l
         WHERE schema='main' AND type='table' AND name NOT GLOB '_*' AND name NOT GLOB 'sqlite_*'
           AND name NOT GLOB 'recall*'
           AND name NOT IN ('outbox','skills','soul','walnut_memory','fs_blobs','fs_entries')
           AND NOT EXISTS(SELECT 1 FROM pragma_table_xinfo(l.name) WHERE hidden<>0)
         ORDER BY name",
        [],
    )?)
}

fn copy_rows(source: &Connection, from: &str, target: &Connection, to: &str) -> Result<()> {
    use crate::undo::ident;
    let mut stmt = source.prepare(&format!("SELECT * FROM main.{}", ident(from)))?;
    let columns = stmt.column_names().map(ident).collect::<Vec<_>>();
    let to = ident(to);
    target.execute_batch(&format!("CREATE TABLE {to}({})", columns.join(",")))?;
    let slots = vec!["?"; columns.len()].join(",");
    let mut insert = target.prepare(&format!("INSERT INTO {to} VALUES({slots})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        for i in 0..columns.len() {
            insert.raw_bind_parameter(i + 1, row.get_ref(i)?)?;
        }
        insert.raw_execute()?;
    }
    Ok(())
}

const SHARE_TABLE: &str = "CREATE TABLE IF NOT EXISTS _nut_shares(
    seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, base BLOB NOT NULL) STRICT";

fn keep_base(source: &Path, copy: &Path) -> Result<bool> {
    let copy = Connection::open(copy)?;
    copy.execute_batch("PRAGMA secure_delete=ON")?;
    copy.execute_batch(SHARE_TABLE)?;
    copy.execute("UPDATE _nut_shares SET base=x'00' WHERE base<>x'00'", [])?;
    let file = tempfile::NamedTempFile::new()?;
    let base = Connection::open(file.path())?;
    base.execute_batch("BEGIN")?;
    for name in collections(&copy)? {
        copy_rows(&copy, &name, &base, &name)?;
    }
    base.execute_batch("COMMIT")?;
    drop(base);
    if fs::metadata(file.path())?.len() > BASE_LIMIT {
        return Ok(false);
    }
    let bytes = fs::read(file.path())?;
    let source = store::connect(source.to_str().ok_or("invalid Nut path")?)?;
    let tx = source.unchecked_transaction()?;
    tx.execute_batch(SHARE_TABLE)?;
    tx.execute(
        "INSERT INTO _nut_shares(id,base) SELECT ?1,?2 WHERE ?2 IS NOT
         (SELECT base FROM _nut_shares ORDER BY seq DESC LIMIT 1)",
        rusqlite::params![uuid::Uuid::new_v4().to_string(), bytes],
    )?;
    let id: String = tx.scalar("SELECT id FROM _nut_shares ORDER BY seq DESC LIMIT 1", [])?;
    copy.execute(
        "INSERT INTO _nut_shares(id,base) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET base=excluded.base",
        rusqlite::params![id, bytes],
    )?;
    for db in [&*tx, &copy] {
        db.execute(
            "DELETE FROM _nut_shares WHERE seq NOT IN
             (SELECT seq FROM _nut_shares ORDER BY seq DESC LIMIT ?)",
            [KEPT_BASES],
        )?;
    }
    tx.commit()?;
    Ok(true)
}

fn untrusted(path: &Path) -> Result<Connection> {
    use rusqlite::limits::Limit;
    let mut db = read(path)?;
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, BASE_LIMIT as i32)?;
    let start = std::time::Instant::now();
    db.progress_handler(1000, Some(move || start.elapsed().as_secs() >= 10))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; BEGIN")?;
    Ok(db)
}

fn share_ids(db: &Connection, require_base: bool) -> Result<Vec<String>> {
    if !db.scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_list WHERE schema='main' AND type='table' AND name='_nut_shares')",
        [],
    )? {
        return Ok(Vec::new());
    }
    Ok(db.column(
        "SELECT id FROM _nut_shares WHERE NOT ? OR base<>x'00' ORDER BY seq DESC LIMIT 100",
        [require_base],
    )?)
}

fn stage(
    base: &Connection,
    incoming: &Connection,
    review: &Connection,
    asked: &[String],
) -> Result<Vec<String>> {
    use crate::undo::ident;
    let (before, after) = (collections(base)?, collections(incoming)?);
    if let Some(name) = asked.iter().find(|name| !after.contains(name)) {
        return Err(format!("{name} is not a collection in the returned Nut").into());
    }
    let mut staged = Vec::new();
    for name in if asked.is_empty() { &after } else { asked } {
        let [old, new] = ["base", "incoming"].map(|side| format!("_nut_{side}_{name}"));
        copy_rows(incoming, name, review, &new)?;
        if before.contains(name) {
            copy_rows(base, name, review, &old)?;
        } else {
            review.execute_batch(&format!(
                "CREATE TABLE {} AS SELECT * FROM {} WHERE 0",
                ident(&old),
                ident(&new)
            ))?;
        }
        let columns = "SELECT group_concat(quote(name) ORDER BY cid) FROM pragma_table_info(?)";
        let (old_sql, new_sql) = (ident(&old), ident(&new));
        let same = before.contains(name)
            && review.scalar::<String>(columns, [&old])?
                == review.scalar::<String>(columns, [&new])?
            && !review.scalar::<bool>(
                &format!(
                    "SELECT EXISTS(SELECT rowid,* FROM {old_sql} EXCEPT SELECT rowid,* FROM {new_sql})
                     OR EXISTS(SELECT rowid,* FROM {new_sql} EXCEPT SELECT rowid,* FROM {old_sql})"
                ),
                [],
            )?;
        if same && asked.is_empty() {
            review.execute_batch(&format!("DROP TABLE {old_sql}; DROP TABLE {new_sql}"))?;
        } else {
            staged.push(name.clone());
        }
    }
    if staged.is_empty() {
        return Err("no collection changed in the returned Nut".into());
    }
    Ok(staged)
}

pub fn reconcile(args: &[String]) -> Result<()> {
    use crate::wasm::branch;
    let [path, asked @ ..] = args else {
        return Err("use walnut --db LOCAL.nut reconcile RETURN.nut [TABLE...]".into());
    };
    let local = read_nut(&store::location()?)?;
    let incoming = untrusted(&store::expand(path)?)?;
    if store::is_new(&incoming)? || !store::is_nut(&incoming)? {
        return Err("expected a Nut with a supported format".into());
    }
    let returned = share_ids(&incoming, false)?;
    let share = share_ids(&local, true)?
        .into_iter()
        .find(|id| returned.contains(id))
        .ok_or("these Nuts have no shared base. Keep both copies, and use walnut share for the next one")?;
    let file = tempfile::NamedTempFile::new()?;
    fs::write(
        file.path(),
        local.scalar::<Vec<u8>>("SELECT base FROM _nut_shares WHERE id=?", [&share])?,
    )?;
    drop(local);
    let base = untrusted(file.path())?;
    let db = store::open()?;
    let prepared = branch::prepare_with(&db, |review| {
        review.execute_batch(
            "PRAGMA foreign_keys=ON;
            PRAGMA secure_delete=ON;
            DELETE FROM _wasm_branches;
            DELETE FROM _mcp_servers;
            DELETE FROM _secrets WHERE name NOT IN (SELECT secret FROM _providers WHERE secret IS NOT NULL);",
        )?;
        review.execute(
            "INSERT OR IGNORE INTO skills VALUES('reconcile','Reconcile a returned Nut',?)",
            [include_str!("../sql/reconcile.md")],
        )?;
        Ok(())
    })?;
    let staged = || -> Result<Vec<String>> {
        let mut review = Connection::open(&prepared.path)?;
        review.execute_batch("PRAGMA max_page_count=65536")?;
        let tx = review.transaction()?;
        let names = stage(&base, &incoming, &tx, asked)?;
        tx.commit()?;
        branch::register(
            &db,
            &prepared,
            "reconcile",
            0,
            &format!("reconcile {share}"),
        )?;
        Ok(names)
    };
    match staged() {
        Ok(names) => println!(
            "Changed {}\nReview {}\n{}",
            names.join(", "),
            prepared.path.display(),
            prepared.id
        ),
        Err(e) => {
            branch::abandon(prepared);
            return Err(e);
        }
    }
    Ok(())
}
