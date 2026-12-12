use crate::{
    Result,
    artifact::{self, Artifact},
    local, runtime,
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
    if let Ok(json) = &value {
        let call = Local {
            session,
            turn,
            owner,
            id,
        };
        let local = match db.query_row(
            "SELECT json_type(?1)='array' AND EXISTS(SELECT 1 FROM json_each(?1) WHERE json_type(value,'$.operation') IS NOT NULL),?1->>'operation'",
            [json],
            |r| Ok((r.get::<_, bool>(0)?, r.get::<_, Option<String>>(1)?)),
        )? {
            (true, _) => Some(call.read_many(db, json)),
            (_, Some(op)) if LOCAL.contains(&op.as_str()) => {
                let args: String = db.query_row("SELECT ?->'arguments'", [json], |r| r.get(0))?;
                Some(call.run(db, &op, &args, None))
            }
            _ => None,
        };
        let local = match (
            local,
            db.query_row("SELECT ?->>'operation'", [json], |r| {
                r.get::<_, Option<String>>(0)
            })?
            .as_deref(),
        ) {
            (None, Some("search_sources")) => {
                let query = db
                    .query_row("SELECT CASE WHEN json_type(?1,'$.arguments.query')='text' THEN ?1->>'$.arguments.query' END", [json], |r| r.get::<_, Option<String>>(0))?
                    .ok_or_else(|| "give a text query".into());
                let found: Result<_> = query.and_then(|q| crate::sources::search(db, &q));
                let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                runtime::renew(&tx, session, owner)?;
                let result = match found {
                    Ok((result, response, model, seconds)) => {
                        crate::model::usage(
                            &tx, session, turn, "search", &model, &response, seconds,
                        )?;
                        Ok(result)
                    }
                    Err(e) => Err(e),
                };
                record(&tx, session, turn, id, result, started)?;
                tx.commit()?;
                return Ok(());
            }
            (None, Some("fetch_source")) => {
                let url = db
                    .query_row("SELECT CASE WHEN json_type(?1,'$.arguments.url')='text' THEN ?1->>'$.arguments.url' END", [json], |r| r.get::<_, Option<String>>(0))?
                    .ok_or_else(|| "give a text URL".into());
                let fetched: Result<_> = url.and_then(|u| crate::sources::fetch(&u));
                let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                runtime::renew(&tx, session, owner)?;
                tx.execute_batch("SAVEPOINT work_tool")?;
                let result = fetched.and_then(|(url, content)| {
                    let id = Artifact {
                        name: local::clip(&url, 200),
                        format: "txt",
                        content: content.as_bytes(),
                        source: Some(&url),
                        inputs: &[],
                    }
                    .save(&tx, Some(session), Some(turn))?;
                    Ok(format!(
                        "Source artifact {id}\nURL: {url}\n{}",
                        local::clip(&content, 6000)
                    ))
                });
                if result.is_err() {
                    tx.execute_batch("ROLLBACK TO work_tool")?;
                }
                tx.execute_batch("RELEASE work_tool")?;
                record(&tx, session, turn, id, result, started)?;
                tx.commit()?;
                return Ok(());
            }
            (local, _) => local,
        };
        if let Some(result) = local {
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

const LOCAL: [&str; 4] = ["read_local", "search_local", "edit_local", "command"];

struct Local<'a> {
    session: &'a str,
    turn: i64,
    owner: &'a str,
    id: &'a str,
}

fn fields(db: &Connection, args: &str, required: &[&str], optional: &[&str]) -> Result<()> {
    if !db.query_row("SELECT json_type(?)='object'", [args], |r| {
        r.get::<_, bool>(0)
    })? {
        return Err("give an arguments table".into());
    }
    let keys = db
        .prepare("SELECT key FROM json_each(?)")?
        .query_map([args], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if let Some(key) = keys
        .iter()
        .find(|k| !required.contains(&k.as_str()) && !optional.contains(&k.as_str()))
    {
        return Err(format!("unexpected argument {key}").into());
    }
    if let Some(key) = required.iter().find(|k| !keys.iter().any(|s| s == *k)) {
        return Err(format!("missing argument {key}").into());
    }
    Ok(())
}

fn field<T: rusqlite::types::FromSql>(
    db: &Connection,
    args: &str,
    key: &str,
    kind: &str,
) -> Result<Option<T>> {
    let path = format!("$.\"{key}\"");
    let (found, value): (Option<String>, Option<T>) = db.query_row(
        "SELECT json_type(?1,?2),json_extract(?1,?2)",
        params![args, path],
        |r| Ok((r.get(0)?, r.get(1).ok().flatten())),
    )?;
    match found {
        None => Ok(None),
        Some(found) if found == kind => Ok(value),
        Some(_) => Err(format!("use {kind} for {key}").into()),
    }
}

impl Local<'_> {
    fn owned(&self, db: &mut Connection, kind: &str, body: &str) -> Result<()> {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        runtime::renew(&tx, self.session, self.owner)?;
        runtime::log(&tx, self.session, self.turn, kind, body)?;
        tx.commit()?;
        Ok(())
    }

    fn allow_reads(&self) -> bool {
        let (has, ask, approve, declined) = local::with(|a| {
            (
                a.permissions.contains("local"),
                a.ask_local,
                a.approve,
                a.declined,
            )
        });
        if has {
            return true;
        }
        let Some(approve) = approve.filter(|_| ask && !declined) else {
            return false;
        };
        let cwd = std::env::current_dir().unwrap_or_default();
        let granted = approve(&format!(
            "Allow reads under {cwd:?} for this chat and its directly delegated researchers? File excerpts go to the model and journal."
        ));
        local::with(|a| {
            if granted {
                a.permissions.insert("local".into());
            } else {
                a.declined = true;
            }
        });
        granted
    }

    fn run(
        &self,
        db: &mut Connection,
        name: &str,
        args: &str,
        limit: Option<usize>,
    ) -> Result<String> {
        let grants = local::grants(db, self.session, self.turn)?;
        if !grants.contains("local") && !grants.contains("ask") {
            return local::denied("start chat with walnut-rs --allow-local");
        }
        if local::with(|a| a.declined) {
            return local::denied("local access declined for this turn");
        }
        if name != "command" && !local::with(|a| a.permissions.contains("local")) {
            if !self.allow_reads() {
                return local::denied("local access declined for this turn");
            }
            let granted: Vec<String> = local::with(|a| a.permissions.iter().cloned().collect());
            self.owned(db, "permissions", &deser_json::to_string(&granted)?)?;
        }
        let max_chars = || -> Result<usize> {
            Ok(db.query_row("SELECT coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='max_chars'),8000)", [], |r| r.get::<_, i64>(0))? as usize)
        };
        match name {
            "read_local" => {
                fields(db, args, &["path"], &["offset"])?;
                let path: String =
                    field(db, args, "path", "text")?.ok_or("missing argument path")?;
                let offset: i64 = field(db, args, "offset", "integer")?.unwrap_or(0);
                return local::read_local(&path, offset, limit.map_or_else(max_chars, Ok)?);
            }
            "search_local" => {
                fields(db, args, &["query"], &["path", "context"])?;
                let query: String =
                    field(db, args, "query", "text")?.ok_or("missing argument query")?;
                let path: String = field(db, args, "path", "text")?.unwrap_or_else(|| ".".into());
                let context: i64 = field(db, args, "context", "integer")?.unwrap_or(0);
                return local::search_local(
                    &query,
                    &path,
                    context,
                    limit.map_or_else(max_chars, Ok)?,
                );
            }
            _ => (),
        }
        let approved: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM _log WHERE session=? AND turn=? AND kind='approved' AND json_extract(body,'$')=?)",
            params![self.session, self.turn, self.id],
            |r| r.get(0),
        )?;
        if approved {
            return local::denied(
                "interrupted after approval, verify the outcome before requesting another action",
            );
        }
        let auto = grants.contains("yolo");
        let approver = local::with(|a| a.approve);
        if !auto && (approver.is_none() || !(grants.contains("review") || grants.contains("ask"))) {
            return local::denied("use interactive walnut-rs --review and approve each action");
        }
        let body = deser_json::to_string(self.id)?;
        let token: String = db.query_row("SELECT lower(hex(randomblob(12)))", [], |r| r.get(0))?;
        let edit = if name == "edit_local" {
            fields(db, args, &["path", "old", "new"], &[])?;
            let text = |key| -> Result<String> {
                field(db, args, key, "text")?
                    .ok_or_else(|| "give a visible filename and text".into())
            };
            Some((text("path")?, text("old")?, text("new")?))
        } else {
            None
        };
        let argv = if name == "command" {
            fields(db, args, &["argv"], &[])?;
            let argv = db
                .prepare("SELECT json_type(?1,'$.argv')='array' AND NOT EXISTS(SELECT 1 FROM json_each(?1,'$.argv') WHERE type!='text')")?
                .query_row([args], |r| r.get::<_, bool>(0))?
                .then(|| {
                    db.prepare("SELECT value FROM json_each(?,'$.argv') ORDER BY key")?
                        .query_map([args], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .transpose()?
                .ok_or("give a list of command arguments")?;
            Some(argv)
        } else {
            None
        };
        let mut approve = |description: &str| -> Result<bool> {
            if !auto && !approver.is_some_and(|f| f(description)) {
                return Ok(false);
            }
            self.owned(db, "approved", &body)?;
            Ok(true)
        };
        match (edit, argv) {
            (Some((path, old, new)), _) => {
                local::edit_local(&mut approve, &path, &old, &new, &token)
            }
            (_, Some(argv)) => local::command(&mut approve, &argv),
            _ => Err(format!("unknown tool {name}").into()),
        }
    }

    fn read_many(&self, db: &mut Connection, json: &str) -> Result<String> {
        let valid: bool = db.query_row(
            "SELECT json_array_length(?1)<=8 AND NOT EXISTS(SELECT 1 FROM json_each(?1) WHERE json_type(value)!='object'
            OR coalesce(value->>'operation','') NOT IN ('read_local','search_local','read_artifact','list_artifacts')
            OR coalesce(json_type(value,'$.arguments'),'')!='object')",
            [json],
            |r| r.get(0),
        )?;
        if !valid {
            return Err("use up to eight file or artifact reads per list".into());
        }
        let requests = db
            .prepare("SELECT value->>'operation',value->'arguments',value FROM json_each(?) ORDER BY key")?
            .query_map([json], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let max_chars: i64 = db.query_row(
            "SELECT coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='max_chars'),8000)",
            [],
            |r| r.get(0),
        )?;
        let limit = (max_chars - 2).div_euclid(requests.len() as i64) - 4;
        let mut outputs = Vec::new();
        for (name, args, request) in requests {
            let result = if name.ends_with("_local") {
                self.run(db, &name, &args, Some(limit.max(0) as usize))
            } else {
                apply(db, self.session, self.turn, &request)
            };
            let mut out = match result {
                Err(e) if e.is::<local::Denied>() => return Err(e),
                Err(e) => format!("error: {e}"),
                Ok(out) => out,
            };
            if local::json_len(&out) as i64 > limit {
                if limit < 20 {
                    return Err("too many reads for max_chars".into());
                }
                let mut size = (limit - 16) as usize;
                while local::json_len(local::clip(&out, size)) as i64 > limit - 12 {
                    size /= 2;
                }
                out = format!("{} [truncated]", local::clip(&out, size));
            }
            outputs.push(out);
        }
        Ok(deser_json::to_string(&outputs)?)
    }
}
