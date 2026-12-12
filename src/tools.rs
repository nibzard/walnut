use crate::{
    Result,
    artifact::{self, Artifact},
    runtime,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::time::Instant;

pub fn program(
    db: &Connection,
    session: &str,
    turn: i64,
    id: &str,
    name: &str,
) -> Result<(String, String)> {
    if let Some(saved) = db
        .query_row(
            "SELECT language,code FROM _skill_runs WHERE turn=? AND call_id=?",
            params![turn, id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
    {
        return Ok(saved);
    }
    let mut programs = db
        .prepare(
            "SELECT section,body FROM skills WHERE skill=? AND section IN ('sql','reads','lua')",
        )?
        .query_map([name], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if programs.len() != 1 {
        return Err(
            "the skill needs exactly one executable section named sql, reads or lua".into(),
        );
    }
    let (language, code) = programs.remove(0);
    let version: String = Sha256::digest(format!("{language}\0{code}"))
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    db.execute("INSERT INTO _skill_runs(turn,call_id,skill,language,code,version,usage_id) VALUES(?,?,?,?,?,?,(SELECT max(id) FROM _usage WHERE session=? AND kind='model'))",params![turn,id,name,language,code,version,session])?;
    Ok((language, code))
}

pub fn record(
    db: &Connection,
    session: &str,
    turn: i64,
    id: &str,
    result: Result<String>,
    started: Instant,
) -> Result<()> {
    let ok = result.is_ok();
    let output = result.unwrap_or_else(|e| format!("error: {e}"));
    let body:String=db.query_row("SELECT json_object('type','function_call_output','call_id',?,'output',substr(?,1,coalesce((SELECT v FROM _config WHERE k='max_chars'),8000)))",params![id,output],|r|r.get(0))?;
    let row = runtime::log(db, session, turn, "result", &body)?;
    db.execute(
        "UPDATE _skill_runs SET result_id=?,ok=?,seconds=? WHERE turn=? AND call_id=?",
        params![row, ok, started.elapsed().as_secs_f64(), turn, id],
    )?;
    Ok(())
}

fn apply(db: &Connection, session: &str, turn: i64, json: &str) -> Result<String> {
    let op: Option<String> = db.query_row("SELECT ?->>'operation'", [json], |r| r.get(0))?;
    let Some(op) = op else { return Ok(json.into()) };
    let args: String = db.query_row("SELECT ?->'arguments'", [json], |r| r.get(0))?;
    match op.as_str(){
        "list_artifacts"=>Ok(db.query_row("SELECT json_group_array(json_array(id,name,format,source_url)) FROM (SELECT * FROM _artifacts ORDER BY id DESC LIMIT 50)",[],|r|r.get(0))?),
        "read_artifact"=>{
            let (id,offset):(i64,u32)=db.query_row("SELECT ?1->>'artifact_id',coalesce(?1->>'offset',0)",[args],|r|Ok((r.get(0)?,r.get(1)?)))?;
            Ok(String::from_utf8_lossy(&artifact::read(db,id)?).chars().skip(offset as usize).take(6000).collect())
        }
        "save_artifact"=>{
            let (name,format,content):(String,String,String)=db.query_row("SELECT ?1->>'name',?1->>'format',?1->>'content'",[&args],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
            if !matches!(format.as_str(),"md"|"txt"|"csv"|"json"|"svg"|"html"){return Err("unsupported artifact format".into())}
            if format=="json" && !db.query_row("SELECT json_valid(?)",[&content],|r|r.get::<_,bool>(0))?{return Err("invalid JSON".into())}
            let inputs=db.prepare("SELECT value FROM json_each(?,'$.inputs')")?.query_map([args],|r|r.get::<_,i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            let id=Artifact{name:&name,format:&format,content:content.as_bytes(),source:None,inputs:&inputs}.save(db,Some(session),Some(turn))?;
            Ok(format!("Saved artifact {id}"))
        }
        "sleep_until"=>{
            let (when,after):(Option<String>,Option<i64>)=db.query_row("SELECT ?1->>'when',?1->>'after'",[args],|r|Ok((r.get(0)?,r.get(1)?)))?;
            let due=match (when,after){
                (Some(when),None)=>when.parse::<jiff::Timestamp>()?.as_second(),
                (None,Some(seconds)) if seconds>0=>db.query_row("SELECT CAST(at AS INTEGER) FROM _log WHERE id=?",[turn],|r|r.get::<_,i64>(0))?.checked_add(seconds).ok_or("time overflow")?,
                _=>return Err("choose a wake time or positive delay".into())
            };
            let stamp=jiff::Timestamp::from_second(due)?;
            if stamp<=jiff::Timestamp::now(){return Err("choose a future wake time".into())}
            db.execute("INSERT INTO _wakeups VALUES(?,?) ON CONFLICT(turn_id) DO UPDATE SET due_at=excluded.due_at",[turn,due])?;
            Ok(format!("Paused until {stamp}"))
        }
        _=>Err(format!("unknown tool {op}").into())
    }
}

pub fn execute(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    id: &str,
    code: &str,
) -> Result<()> {
    let started = Instant::now();
    let value = crate::lua::evaluate(code);
    if let Ok(json) = &value {
        let (mode, args): (Option<String>, Option<String>) =
            db.query_row("SELECT ?1->>'operation',?1->'arguments'", [json], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if let (Some(mode), Some(args)) = (mode, args)
            && matches!(mode.as_str(), "luna" | "decide" | "choose" | "decide_batch")
        {
            let call = crate::decisions::Call {
                session,
                turn,
                owner,
                id,
                mode: &mode,
            };
            let result = call.run(db, &args);
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            runtime::renew(&tx, session, owner)?;
            record(&tx, session, turn, id, result, started)?;
            tx.commit()?;
            return Ok(());
        }
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    runtime::renew(&tx, session, owner)?;
    tx.execute_batch("SAVEPOINT work_tool")?;
    let result = value.and_then(|json| apply(&tx, session, turn, &json));
    if result.is_err() {
        tx.execute_batch("ROLLBACK TO work_tool")?;
    }
    tx.execute_batch("RELEASE work_tool")?;
    record(&tx, session, turn, id, result, started)?;
    tx.commit()?;
    Ok(())
}
