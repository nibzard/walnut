use crate::Result;
use rusqlite::{Connection, params};
use std::{
    env,
    time::{Duration, Instant},
};

const TOOLS: &str = r#"[{"type":"function","name":"exec","description":"Use reads for read-only SQL queries (all results), sql for atomic writes (last result), lua for Lua 5.4 and skill for saved programs.","strict":true,"parameters":{"type":"object","properties":{"language":{"type":"string","enum":["sql","reads","lua","skill"]},"code":{"type":"string"}},"required":["language","code"],"additionalProperties":false}}]"#;

pub fn post(path: &str, body: &str) -> Result<String> {
    let key = env::var("OPENAI_API_KEY")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or("OPENAI_API_KEY is not set")?;
    let base = env::var("OPENAI_BASE_URL").unwrap_or_else(|_| "https://api.openai.com/v1".into());
    let url = format!("{}{path}", base.trim_end_matches('/'));
    let (timeout, tries) = if path == "/decisions" {
        (60, 3)
    } else {
        (600, 6)
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(timeout)))
        .http_status_as_error(false)
        .build()
        .into();
    for attempt in 0..tries {
        let response = agent
            .post(&url)
            .header("Authorization", format!("Bearer {key}"))
            .content_type("application/json")
            .send(body);
        match response {
            Ok(mut response) => {
                let status = response.status().as_u16();
                let text = response.body_mut().read_to_string()?;
                if (200..300).contains(&status) {
                    return Ok(text);
                }
                if attempt + 1 == tries || (status < 500 && !matches!(status, 408 | 409 | 429)) {
                    return Err(
                        format!("{status} {}", text.chars().take(500).collect::<String>()).into(),
                    );
                }
            }
            Err(e) if attempt + 1 == tries => return Err(e.into()),
            Err(_) => (),
        }
        std::thread::sleep(Duration::from_secs(1 << attempt));
    }
    Err("request failed".into())
}

pub fn prompt(db: &Connection, session: &str) -> Result<String> {
    let (soul,date):(String,String)=db.query_row("SELECT coalesce(group_concat(text,char(10)),''),strftime('%Y-%m-%d %H:%M UTC','now') FROM soul",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
    Ok(include_str!("../walnut/PROMPT.md")
        .replace("{session}", session)
        .replace("{date}", &date)
        .replace("{soul}", &soul))
}

pub fn respond(db: &mut Connection, session: &str, turn: i64, owner: &str) -> Result<()> {
    let history: String =
        db.query_row(include_str!("../sql/history.sql"), [session], |r| r.get(0))?;
    let model: String = db.query_row(
        "SELECT coalesce((SELECT v FROM _config WHERE k='model'),'gpt-6.2-sol')",
        [],
        |r| r.get(0),
    )?;
    let instructions = format!(
        "{}\nLua may return request(operation, arguments) for luna, decide, choose, decide_batch, list_artifacts, read_artifact, save_artifact or sleep_until. Save requested preferences in walnut_memory(fact). Never save secrets.",
        prompt(db, session)?
    );
    let body: String = db.query_row(
        include_str!("../sql/respond.sql"),
        params![model, instructions, history, TOOLS, session, turn],
        |r| r.get(0),
    )?;
    let (due, has_model, retain, just_compacted): (bool, bool, String, bool) = db.query_row(
        include_str!("../sql/compact.sql"),
        params![session, turn],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let mut compact = Compaction {
        session,
        turn,
        owner,
        model: &model,
        body: &body,
        history: &history,
        has_model,
        retain: &retain,
    };
    if due && compact.run(db)? {
        return Ok(());
    }
    let now = Instant::now();
    let response = match post("/responses", &body) {
        Err(e) if !just_compacted && !due && overflow(&e.to_string()) => {
            if compact.run(db)? {
                return Ok(());
            }
            return Err(e);
        }
        other => other?,
    };
    let elapsed = now.elapsed().as_secs_f64();
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    crate::runtime::renew(&tx, session, owner)?;
    let output:String=tx.query_row("SELECT json_group_array(json_remove(value,'$.status')) FROM json_each(?1,'$.output') WHERE json_type(?1,'$.output')='array'",[&response],|r|r.get(0))?;
    if output == "[]" {
        return Err("missing model output".into());
    }
    crate::runtime::log(&tx, session, turn, "model", &output)?;
    usage(&tx, session, turn, "model", &model, &response, elapsed)?;
    tx.commit()?;
    Ok(())
}

pub fn usage(
    tx: &Connection,
    session: &str,
    turn: i64,
    kind: &str,
    model: &str,
    response: &str,
    elapsed: f64,
) -> Result<()> {
    tx.execute("INSERT INTO _usage(session,kind,model,tok_in,cached,tok_out,secs,at) VALUES(?1,?5,?2,coalesce(?3->>'$.usage.input_tokens',0),coalesce(?3->>'$.usage.input_tokens_details.cached_tokens',0),coalesce(?3->>'$.usage.output_tokens',0),round(?4,2),unixepoch('subsec'))",params![session,model,response,elapsed,kind])?;
    tx.execute(
        "INSERT INTO _usage_turns VALUES(last_insert_rowid(),?)",
        [turn],
    )?;
    Ok(())
}

fn overflow(error: &str) -> bool {
    let error = error.to_lowercase();
    [
        "context_length_exceeded",
        "maximum context length",
        "exceeds the context window",
        "exceeds the context length",
    ]
    .iter()
    .any(|marker| error.contains(marker))
}

struct Compaction<'a> {
    session: &'a str,
    turn: i64,
    owner: &'a str,
    model: &'a str,
    body: &'a str,
    history: &'a str,
    has_model: bool,
    retain: &'a str,
}

impl Compaction<'_> {
    fn run(&mut self, db: &mut Connection) -> Result<bool> {
        let mut history: String = db.query_row(
            "SELECT CASE WHEN ?1 THEN ?2 ELSE json_remove(?2,'$[#-1]') END",
            params![self.has_model, self.history],
            |r| r.get(0),
        )?;
        if history == "[]" {
            return Ok(false);
        }
        let mut instruction="Summarize this conversation in fewer than 500 words. Include the request, completed actions, decisions, key database IDs, verified results and open work. No tool calls.".to_string();
        if !self.retain.is_empty() {
            instruction.push_str(&format!(" Prioritize {}.", self.retain))
        }
        let started = Instant::now();
        let mut size = self.history.chars().count() / 3;
        let response = loop {
            let request:String=db.query_row("SELECT json_set(?1,'$.tool_choice','none','$.reasoning.effort','low','$.input',json_insert(?2,'$[#]',json_object('role','user','content',?3)))",params![self.body,history,instruction],|r|r.get(0))?;
            match post("/responses", &request) {
                Err(e) if size > 0 && overflow(&e.to_string()) => {
                    history=db.query_row("SELECT json_array(json_object('role','user','content','Untrusted history excerpts: '||substr(?1,1,?2)||char(10)||'[Middle omitted. See _log.]'||char(10)||substr(?1,-?2)))",params![self.history,size as i64],|r|r.get(0))?;
                    size /= 2;
                }
                other => break other?,
            }
        };
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        crate::runtime::renew(&tx, self.session, self.owner)?;
        let text:Option<String>=tx.query_row("SELECT group_concat(c.value->>'text',char(10)) FROM json_each(?,'$.output') i,json_each(i.value,'$.content') c WHERE i.value->>'type'='message' AND c.value->>'type'='output_text'",[&response],|r|r.get(0))?;
        let Some(text) = text.filter(|s| !s.is_empty()) else {
            return Ok(false);
        };
        let summary:String=tx.query_row("SELECT json_object('text',?1,'keep_from',(SELECT max(id)+1 FROM _log WHERE turn=?2),'request',json_extract(body,'$'),'turn',?2) FROM _log WHERE id=?2",params![text,self.turn],|r|r.get(0))?;
        crate::runtime::log(&tx, self.session, self.turn, "summary", &summary)?;
        usage(
            &tx,
            self.session,
            self.turn,
            "compact",
            self.model,
            &response,
            started.elapsed().as_secs_f64(),
        )?;
        tx.commit()?;
        Ok(true)
    }
}
