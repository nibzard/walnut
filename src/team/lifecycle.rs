use super::{Stop, address, notify, parent_task};
use crate::store::Query;
use crate::{Result, local, runtime};
use rusqlite::{Connection, OptionalExtension, params};

pub fn terminal(db: &Connection, task: i64, state: &str, result: &str) -> Result<()> {
    let Some((session, turn, name, owner)) = db
        .tuple::<(String, Option<i64>, String, String)>("UPDATE _team_tasks SET state=?1,result=?2,error=CASE WHEN ?1='done' THEN NULL ELSE error END,finished=unixepoch() WHERE id=? AND state IN ('queued','running') RETURNING session,turn,agent,owner",
            params![state, result, task])
        .optional()?
    else {
        return Ok(());
    };
    if state != "done" {
        db.execute(
            "UPDATE _wasm_branches SET state='discarded',finished=unixepoch(),diff_summary=?2
             WHERE state='active' AND id=(SELECT branch FROM _team_branches WHERE task=?1)",
            params![task, format!("task {task} {state}")],
        )?;
    }
    if state != "done"
        && let Some(turn) = turn
    {
        db.execute("DELETE FROM _runs WHERE session=?", [&session])?;
        db.execute("DELETE FROM _wakeups WHERE turn_id=?", [turn])?;
        db.execute("DELETE FROM _team_waits WHERE turn=?", [turn])?;
        let end: String = db.scalar("SELECT json_object('answer',?)", [result])?;
        runtime::log(db, &session, turn, "end", &end)?;
    }
    db.execute(
        "UPDATE _team_agents SET active=0 WHERE name=? AND kind='temporary'",
        [&name],
    )?;
    db.execute(
        "INSERT INTO _team_messages(sender,recipient,kind,body) VALUES (?,?,'result',?)",
        params![
            name,
            address(db, &owner)?,
            format!("Task {task} {state}: {}", local::clip(result, 3000))
        ],
    )?;
    if let Some((_, rest)) = owner.split_once(':') {
        let peer: Option<String> = db
            .scalar(
                "SELECT p.peer FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget
                JOIN _team_peers p ON b.scope LIKE p.peer||'/%' JOIN _team_policy k ON k.peer=p.peer
                WHERE t.id=? AND t.parent IS NULL AND k.reply=1",
                [task],
            )
            .optional()?;
        if let Some(peer) = peer {
            db.execute(
                "INSERT INTO _team_outbox(id,peer,sender,recipient,kind,body) VALUES (lower(hex(randomblob(16))),?,?,?,'message',?)",
                params![peer, name, rest, format!("Task {task} {state}: {}", local::clip(result, 10000))],
            )?;
        }
    }
    let body = format!(
        "{{\"task\": {task}, \"answer\": {}}}",
        local::py(local::clip(result, 1500))
    );
    let parent = parent_task(db, &session)?;
    notify(
        db,
        &name,
        &format!("task.{state}"),
        &body,
        parent.as_ref(),
        None,
        None,
    )?;
    Ok(())
}

pub fn cancel(db: &Connection, task: i64, reason: &str) -> Result<()> {
    if !db.scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM _team_tasks WHERE id=?)",
        [task],
    )? {
        return Err("unknown task".into());
    }
    let tree = db
        .column::<i64>("WITH RECURSIVE tree(id) AS (SELECT ?1 UNION SELECT t.id FROM _team_tasks t JOIN tree ON t.parent=tree.id
            UNION SELECT d.task FROM _team_dependencies d JOIN tree ON d.needs=tree.id) SELECT id FROM tree ORDER BY id DESC", [task])?;
    for item in tree {
        terminal(db, item, "cancelled", reason)?;
    }
    Ok(())
}

pub fn blocked(db: &Connection, turn: i64) -> Result<bool> {
    Ok(db.scalar("SELECT EXISTS(SELECT 1 FROM _team_waits w JOIN _team_tasks t ON t.id=w.task WHERE w.turn=? AND state IN ('queued','running'))",
        [turn])?)
}

pub fn ready(db: &mut Connection, budget: Option<i64>) -> Result<Vec<i64>> {
    if !db.scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM _team_tasks WHERE state IN ('queued','running'))",
        [],
    )? {
        return Ok(Vec::new());
    }
    const FAILED: &str = "SELECT t.id,CASE WHEN b.deadline<=unixepoch() THEN 'deadline reached' WHEN b.tokens>=b.max_tokens THEN 'token budget exhausted' ELSE 'dependency failed' END
        FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget WHERE t.state IN ('queued','running')
        AND ((b.tokens>=b.max_tokens AND NOT EXISTS(SELECT 1 FROM _runs r WHERE r.session=t.session AND r.until>unixepoch('subsec')) AND (t.state='queued' OR
            (SELECT kind FROM _log WHERE turn=t.turn AND kind!='decision' ORDER BY id DESC LIMIT 1) IS NOT 'model'))
            OR b.deadline<=unixepoch() OR EXISTS (
            SELECT 1 FROM _team_dependencies d JOIN _team_tasks p ON p.id=d.needs WHERE d.task=t.id AND p.state IN ('cancelled','failed')))";
    if !db.tuples::<(i64, String)>(FAILED, [])?.is_empty() {
        let tx = db.immediate()?;
        for (task, reason) in tx.tuples::<(i64, String)>(FAILED, [])? {
            cancel(&tx, task, &reason)?;
        }
        tx.commit()?;
    }
    Ok(db
        .column::<i64>("SELECT t.id FROM _team_tasks t WHERE t.state IN ('queued','running') AND (?1 IS NULL OR t.budget=?1)
            AND NOT EXISTS (SELECT 1 FROM _runs r WHERE r.session=t.session AND r.until>unixepoch('subsec'))
            AND NOT EXISTS (SELECT 1 FROM _wakeups w WHERE w.turn_id=t.turn AND w.due_at>unixepoch('subsec'))
            AND NOT EXISTS (SELECT 1 FROM _team_dependencies d JOIN _team_tasks p ON p.id=d.needs WHERE d.task=t.id AND p.state!='done')
            AND NOT EXISTS (SELECT 1 FROM _team_waits w JOIN _team_tasks p ON p.id=w.task WHERE w.turn=t.turn AND p.state IN ('queued','running'))
            ORDER BY t.id LIMIT 64", [budget])?)
}

#[derive(PartialEq)]
pub enum Phase {
    Work,
    Review,
    Finish,
}

pub fn check(db: &Connection, turn: i64, phase: Phase) -> Result<()> {
    let row = db
        .tuple::<(String, Option<bool>, i64, Option<i64>)>("SELECT t.state,b.deadline<=unixepoch('subsec'),b.tokens,b.max_tokens FROM _team_tasks t JOIN _team_budgets b ON t.budget=b.id WHERE t.turn=?",
            [turn])
        .optional()?;
    let Some((_, late, tokens, max)) = row.filter(|r| r.0 == "running") else {
        return Err(Box::new(Stop("task stopped".into())));
    };
    if late == Some(true) {
        return Err(Box::new(Stop("deadline reached".into())));
    }
    if phase == Phase::Finish && max.is_some_and(|limit| tokens > limit) {
        db.execute("INSERT INTO _team_events(topic,sender,body) SELECT 'budget.overrun',agent,? FROM _team_tasks WHERE turn=?",params![format!("turn {turn} completed with {tokens} shared tokens"),turn])?;
    }
    if let Some(max) = max
        && phase != Phase::Finish
        && tokens >= max
    {
        if phase == Phase::Review {
            return Err(Box::new(Stop(format!(
                "budget exhausted before required review; unverified draft in journal turn {turn}"
            ))));
        }
        return Err(Box::new(Stop(format!(
            "shared token budget exhausted ({tokens} of {max} tokens used)"
        ))));
    }
    Ok(())
}
