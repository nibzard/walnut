use crate::{
    Result, runtime,
    store::{self, Query},
    undo,
};
use rusqlite::{Connection, params};
use std::path::Path;

#[derive(deser::Deserialize)]
#[deser(tag = "op", rename_all = "snake_case")]
enum Change {
    RenameChat {
        chat: String,
        title: String,
    },
    DeleteChat {
        chat: String,
    },
    RetryMessage {
        chat: String,
        message: String,
        target: String,
        text: Option<String>,
    },
    EndTurn {
        chat: String,
    },
    EditFact {
        fact: String,
        text: String,
    },
    ForgetFact {
        fact: String,
    },
    SetAppearance {
        value: String,
    },
    Separate {
        name: String,
    },
}

pub const TITLE: &str = "chat_title:";

pub fn edit_nut(path: &Path, edit: &str) -> Result<()> {
    let edit: Change = deser_json::from_str(edit)?;
    let mut db = store::connect(path.to_str().ok_or("invalid Nut path")?)?;
    if !store::is_nut(&db)? {
        return Err("file is not a Nut".into());
    }
    match edit {
        Change::RenameChat { chat, title } => {
            let key = format!("{TITLE}{chat}");
            let title = title.trim();
            if title.is_empty() {
                db.execute("DELETE FROM _config WHERE k=?", [key])?;
            } else {
                db.execute(
                    "INSERT OR REPLACE INTO _config(k,v) VALUES(?,substr(?,1,80))",
                    [&key, title],
                )?;
            }
        }
        Change::DeleteChat { chat } => delete_chat(&mut db, &chat)?,
        Change::RetryMessage {
            chat,
            message,
            target,
            text,
        } => retry_message(&mut db, &chat, message.parse()?, &target, text.as_deref())?,
        Change::EndTurn { chat } => end_turn(&mut db, &chat)?,
        Change::EditFact { fact, text } => {
            let text = text.trim();
            if text.is_empty() {
                return Err("write something to remember".into());
            }
            if fact != text
                && db.scalar(
                    "SELECT EXISTS(SELECT 1 FROM walnut_memory WHERE fact=?)",
                    [text],
                )?
            {
                return Err("this is already saved".into());
            }
            one(db.execute(
                "UPDATE walnut_memory SET fact=? WHERE fact=?",
                [text, &fact],
            )?)?;
        }
        Change::ForgetFact { fact } => {
            one(db.execute("DELETE FROM walnut_memory WHERE fact=?", [&fact])?)?;
        }
        Change::SetAppearance { value } => {
            if value.len() != 32 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("invalid appearance".into());
            }
            db.execute("UPDATE _nut SET appearance=?", [value.to_ascii_lowercase()])?;
        }
        Change::Separate { name } => {
            let tx = db.immediate()?;
            let old: String = tx.scalar("SELECT name FROM _nut", [])?;
            tx.execute(
                "UPDATE _nut SET id=?,name=?",
                params![uuid::Uuid::new_v4().to_string(), name],
            )?;
            tx.execute(
                "UPDATE soul SET text=? WHERE text=?",
                [
                    crate::workspace::nut_soul(&name),
                    crate::workspace::nut_soul(&old),
                ],
            )?;
            tx.commit()?;
        }
    }
    db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(())
}

fn one(changed: usize) -> Result<()> {
    if changed == 0 {
        return Err("this is no longer saved".into());
    }
    Ok(())
}

fn idle(db: &Connection, chat: &str) -> Result<()> {
    if db.scalar(
        "SELECT EXISTS(SELECT 1 FROM _runs WHERE session=? AND until>unixepoch('subsec'))",
        [chat],
    )? {
        return Err("wait for the reply to finish first".into());
    }
    Ok(())
}

pub(crate) fn end_turn(db: &mut Connection, chat: &str) -> Result<()> {
    db.execute_batch("BEGIN IMMEDIATE")?;
    idle(db, chat)?;
    if let Some(turn) = runtime::open_turn(db, chat)? {
        runtime::finish_in(db, chat, turn, "Stopped.")?;
    }
    db.execute_batch("COMMIT")?;
    Ok(())
}

fn retry_message(
    db: &mut Connection,
    chat: &str,
    message: i64,
    target: &str,
    text: Option<&str>,
) -> Result<()> {
    let tx = db.immediate()?;
    idle(&tx, chat)?;
    if !runtime::is_chat(chat)
        || !target.starts_with("pocket-")
        || target.trim() != target
        || tx.scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM _log WHERE session=?)",
            [target],
        )?
    {
        return Err("choose a new chat for the retry".into());
    }
    let request: Option<i64> = tx.scalar(
        "SELECT max(id) FROM _log WHERE session=?1 AND id<=?2 AND kind IN ('user','clarification')
         AND turn=(SELECT turn FROM _log WHERE session=?1 AND id=?2 AND kind IN ('user','clarification','question','end'))",
        params![chat, message],
    )?;
    let request = request.ok_or("this message is no longer available")?;
    let text = text.map(str::trim);
    if text.is_some() && (request != message || text == Some("")) {
        return Err("edit a message you sent and include some text".into());
    }
    tx.execute(
        include_str!("../sql/retry-message.sql"),
        params![chat, request, text],
    )?;
    tx.execute(
        "INSERT INTO _log(id,session,turn,kind,body,at)
         SELECT id,?1,turn,kind,body,at FROM temp._retry ORDER BY id",
        [target],
    )?;
    tx.execute(
        concat!(
            include_str!("../sql/message-photos.sql"),
            "INSERT INTO _artifacts(session,turn_id,name,format,content,digest,source_url)
         SELECT ?1,r.id,a.name,a.format,a.content,a.digest,a.source_url
         FROM temp._retry r JOIN message_photos a ON a.message=r.original
         WHERE r.kind='user' ORDER BY a.id"
        ),
        [target],
    )?;
    let label = if text.is_some() { "Edited" } else { "Retry" };
    tx.execute(
        "INSERT INTO _config(k,v) SELECT ?1,?3||' · '||substr(json_extract(body,'$'),1,71)
         FROM temp._retry WHERE original=?2",
        params![format!("{TITLE}{target}"), request, label],
    )?;
    tx.execute_batch("DROP TABLE temp._retry")?;
    tx.commit()?;
    Ok(())
}

fn delete_chat(db: &mut Connection, chat: &str) -> Result<()> {
    let tx = db.immediate()?;
    idle(&tx, chat)?;
    tx.execute_batch(
        "CREATE TEMP TABLE _gone_sessions(session TEXT PRIMARY KEY);
         CREATE TEMP TABLE _kept_artifacts(id INTEGER PRIMARY KEY);",
    )?;
    tx.execute("INSERT INTO temp._gone_sessions VALUES(?)", [chat])?;
    let used = tx.tuples::<(String, String)>(
        "SELECT t.name,c.name FROM sqlite_schema t JOIN pragma_table_info(t.name) c
         WHERE t.type='table' AND t.name NOT GLOB '_*' AND t.name NOT GLOB 'sqlite_*'
           AND lower(c.name) GLOB '*artifact_id'",
        [],
    )?;
    for (table, column) in used {
        tx.execute(
            &format!(
                "INSERT OR IGNORE INTO temp._kept_artifacts SELECT {column} FROM {table} WHERE typeof({column})='integer'",
                column = undo::ident(&column),
                table = undo::ident(&table)
            ),
            [],
        )?;
    }
    tx.execute_batch(include_str!("../sql/delete-chat.sql"))?;
    tx.commit()?;
    Ok(())
}
