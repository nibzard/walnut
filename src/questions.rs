// ABOUTME: Keep clarification requests with the turn that needs an answer.
// ABOUTME: Wake that turn once when the owner replies.
use crate::{Result, runtime, store::Query, terminal::Output};
use rusqlite::{Connection, OptionalExtension, params};

const WAIT: i64 = i64::MAX;
const PENDING: &str = "SELECT 'Q'||l.id AS id,l.session,l.turn,json_extract(l.body,'$') AS question
    FROM _wakeups w JOIN _log l ON l.turn=w.turn_id AND l.kind='question'
    WHERE w.due_at=9223372036854775807 AND l.id=(SELECT max(id) FROM _log WHERE turn=w.turn_id AND kind='question')";

pub fn ask(db: &Connection, session: &str, turn: i64, args: &str) -> Result<String> {
    let question = crate::store::json_text(db, args, "$.question")?
        .filter(|s| !s.trim().is_empty() && s.len() <= 2000)
        .ok_or("give one question of up to 2000 bytes")?;
    let saved = db.execute(
        "INSERT INTO _wakeups VALUES(?,?) ON CONFLICT(turn_id) DO UPDATE
         SET due_at=excluded.due_at WHERE _wakeups.due_at<=unixepoch()",
        [turn, WAIT],
    )?;
    if saved == 0 {
        return Err("this turn is already waiting".into());
    }
    let id = runtime::log(
        db,
        session,
        turn,
        "question",
        &deser_json::to_string(&question)?,
    )?;
    Ok(format!("Q{id} {question}"))
}

pub fn list(db: &Connection) -> Result<()> {
    Output::Table.show(db, PENDING, [])?;
    Ok(())
}

pub fn pending(db: &Connection, turn: i64) -> Result<Option<String>> {
    Ok(db
        .scalar(
            &format!("SELECT id||' '||question FROM ({PENDING}) WHERE turn=?"),
            [turn],
        )
        .optional()?)
}

pub fn answer(db: &mut Connection, id: &str, text: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err("give an answer".into());
    }
    if !id.starts_with('Q') {
        return crate::routine::command(db, &["answer", id, text]);
    }
    let tx = db.immediate()?;
    let (session, _) = answer_in(&tx, id, text)?;
    tx.commit()?;
    println!("Queued {session}. Run walnut worker --once.");
    Ok(())
}

pub fn answer_in(tx: &Connection, id: &str, text: &str) -> Result<(String, i64)> {
    let (session, turn): (String, i64) = tx
        .tuple(
            &format!("SELECT session,turn FROM ({PENDING}) WHERE id=?"),
            [id],
        )
        .optional()?
        .ok_or("no such pending question")?;
    let message = runtime::log(
        tx,
        &session,
        turn,
        "clarification",
        &deser_json::to_string(&format!("Answer to {id}: {text}"))?,
    )?;
    tx.execute(
        "UPDATE _wakeups SET due_at=unixepoch() WHERE turn_id=?",
        params![turn],
    )?;
    Ok((session, message))
}
