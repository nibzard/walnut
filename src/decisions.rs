use crate::store::Query;
use crate::{Result, model, runtime, sandbox};
use rusqlite::{Connection, OptionalExtension, params, types::Value};
use std::time::Instant;

fn question(db: &Connection, key: &str, spec: &str, mode: &str) -> Result<String> {
    if key.trim().is_empty() {
        return Err("use nonempty question names".into());
    }
    let (text, options, levels): (Option<String>, Option<String>, Option<String>) = db.tuple("SELECT CASE WHEN json_type(?1,'$.question') IS NULL THEN NULL
         WHEN json_type(?1,'$.question')='text' THEN ?1->>'question' ELSE '' END,?1->'options',?1->'levels'",
        [spec])?;
    let text = text.unwrap_or_else(|| {
        if options.is_some() {
            "Choose the best match.".into()
        } else {
            String::new()
        }
    });
    if text.trim().is_empty() {
        return Err("supply a question".into());
    }
    if let Some(levels) = levels {
        let valid:bool=db.scalar("SELECT json_type(?1)='array' AND count(*) BETWEEN 2 AND 10 AND count(DISTINCT value->>'label')=count(*) AND count(*) FILTER(WHERE json_type(value,'$.label')='text' AND json_type(value,'$.description')='text' AND trim(value->>'label')<>'' AND trim(value->>'description')<>'')=count(*) FROM json_each(?1)",[&levels])?;
        if !valid || options.is_some() {
            return Err("use 2 to 10 distinct levels with descriptions and no options".into());
        }
        return Ok(db.scalar("SELECT json_object('name',?1,'type','score','instructions',?2,'levels',json_group_array(json_object('label',value->>'label','description',value->>'description'))) FROM json_each(?3)",params![key,text,levels])?);
    }
    if mode == "choose" || (mode != "decide" && options.is_some()) {
        let options = options.ok_or("supply choices")?;
        let valid:bool=db.scalar("SELECT json_type(?1)='array' AND count(*)>=2 AND count(DISTINCT value)=count(*) AND count(*) FILTER(WHERE type='text' AND trim(value)<>'')=count(*) FROM json_each(?1)",[&options])?;
        if !valid {
            return Err("use at least two distinct text options".into());
        }
        return Ok(db.scalar("SELECT json_object('name',?1,'type','choice','instructions',?2,'choices',json_group_array(json_object('value',value,'description',value))) FROM json_each(?3)",params![key,text,options])?);
    }
    Ok(db.scalar(
        "SELECT json_object('name',?,'type','predicate','instructions',?)",
        params![key, text],
    )?)
}

fn questions(db: &Connection, mode: &str, args: &str) -> Result<String> {
    if matches!(mode, "route" | "review" | "recheck" | "layout")
        || mode.starts_with("progress-")
        || mode.starts_with("direct-")
    {
        return Ok(db.scalar("SELECT ?->'questions'", [args])?);
    }
    if mode != "luna" {
        return question(db, "q", args, mode);
    }
    let items = db.tuples::<(String, Option<String>)>("SELECT key,CASE type WHEN 'text' THEN json_object('question',value) WHEN 'object' THEN value END FROM json_each(?1,'$.questions') WHERE json_type(?1,'$.questions')='object' ORDER BY key LIMIT 401", [args])?;
    let mut specs = Vec::new();
    for (key, spec) in items {
        specs.push(question(
            db,
            &key,
            &spec.ok_or("each question must be text or an object")?,
            mode,
        )?);
    }
    if !(1..=400).contains(&specs.len()) {
        return Err("use one to 400 named questions".into());
    }
    Ok(format!("[{}]", specs.join(",")))
}

struct Group {
    model: String,
    question: String,
    input: String,
    body: String,
    endpoint: crate::provider::Endpoint,
}

fn extract(db: &Connection, mode: &str, response: &str, spec: &str) -> Result<String> {
    let multi = spec.trim_start().starts_with('[');
    let list = if multi {
        spec.to_owned()
    } else {
        format!("[{spec}]")
    };
    let rows = db.tuples::<(String, String, Option<String>)>("SELECT q.value->>'name',q.value->>'type',a.value FROM json_each(?1) q LEFT JOIN json_each(?2,'$.answers') a ON a.value->>'name'=q.value->>'name' ORDER BY q.key", [list.as_str(), response])?;
    let mut answers = Vec::new();
    for (name, kind, answer) in rows {
        let Some(answer) = answer else {
            if mode == "route" {
                continue;
            }
            return Err(format!("missing Luna answer for {name}").into());
        };
        let field = if kind == "predicate" {
            "probability"
        } else {
            &kind
        };
        let clean: Option<String> = db.scalar(
            "SELECT CASE
               WHEN ?1->>'type'='refusal' THEN json_object('type','refusal')
               WHEN ?2='probability' THEN CASE
                 WHEN json_type(?1,'$.probability') IN ('integer','real')
                  AND json_extract(?1,'$.probability') BETWEEN 0.0 AND 1.0
                 THEN json_object('probability',json(?1->'probability'))
               END
               WHEN json_type(?1,'$.'||?2) IS NOT NULL
                AND (json_type(?1,'$.confidence') IS NULL
                  OR (json_type(?1,'$.confidence') IN ('integer','real')
                    AND json_extract(?1,'$.confidence') BETWEEN 0.0 AND 1.0))
               THEN json_patch(
                 json_object(?2,json(?1->?2)),
                 json_patch('{}',json_object('confidence',json(?1->'confidence'),'probabilities',json(?1->'probabilities')))
               )
             END",
            params![answer, field],
        )?;
        let Some(clean) = clean else {
            return Err(format!("invalid Luna answer for {name}").into());
        };
        if !multi {
            return Ok(clean);
        }
        answers.push(format!("{}:{clean}", deser_json::to_string(&name)?));
    }
    Ok(format!("{{{}}}", answers.join(",")))
}

pub fn probe(db: &Connection, model: &str) -> Result<()> {
    let (endpoint, name) = crate::provider::resolve(db, model)?;
    let spec: String = db.scalar(
        "SELECT json_array(json_object('name','q','type','predicate','instructions','Is this text a greeting?'))",
        [],
    )?;
    let body: String = db.scalar(
        "SELECT json_object('model',?1,'input','Hello','questions',json(?2))",
        [name, &spec],
    )?;
    let response = model::post_within(&endpoint, "/decisions", &body, (15, 1))?;
    extract(db, "probe", &response, &spec).map(|_| ())
}

pub struct Call<'a> {
    pub session: &'a str,
    pub turn: i64,
    pub owner: &'a str,
    pub id: &'a str,
    pub mode: &'a str,
}

impl Call<'_> {
    fn prepare(&self, db: &mut Connection, args: &str) -> Result<()> {
        let exists: bool = db.scalar(
            "SELECT EXISTS(SELECT 1 FROM _decisions WHERE turn=? AND call_id=?)",
            params![self.turn, self.id],
        )?;
        if exists {
            return Ok(());
        }
        let spec = questions(db, self.mode, args)?;
        let inputs = if self.mode == "decide_batch" {
            let sql: String = db.scalar("SELECT ?->>'query'", [args])?;
            sandbox::decision_inputs(db, &sql)?
        } else {
            let text: String = db.scalar("SELECT ?->>'text'", [args])?;
            if text.chars().count() > 50000 {
                return Err("text exceeds 50000 characters".into());
            }
            vec![(Value::Integer(0), text)]
        };
        let tx = runtime::owned(db, self.session, self.owner)?;
        for (item, text) in inputs {
            tx.execute("INSERT INTO _decisions(turn,call_id,item,model,question,input) VALUES(?,?,?,coalesce((SELECT v FROM _config WHERE k='luna'),'gpt-6-luna'),?,?)",params![self.turn,self.id,item,spec,text])?;
        }
        tx.commit()?;
        Ok(())
    }

    fn usage(&self, db: &Connection, g: &Group, response: &str, elapsed: f64) -> Result<()> {
        let kind = if self.mode == "luna" {
            "questions"
        } else {
            self.mode
        };
        model::usage(
            db,
            self.session,
            self.turn,
            &format!("luna:{kind}"),
            &g.model,
            response,
            elapsed,
        )
    }

    fn save(
        &self,
        db: &mut Connection,
        g: &Group,
        cached: Option<String>,
        response: &str,
        elapsed: f64,
    ) -> Result<()> {
        let answer = match cached.as_ref() {
            Some(s) => s.clone(),
            None => match extract(db, self.mode, response, &g.question) {
                Ok(answer) => answer,
                Err(e) => {
                    let tx = runtime::owned(db, self.session, self.owner)?;
                    self.usage(&tx, g, response, elapsed)?;
                    tx.commit()?;
                    return Err(e);
                }
            },
        };
        let tx = runtime::owned(db, self.session, self.owner)?;
        if cached.is_none() {
            self.usage(&tx, g, response, elapsed)?;
        }
        let items=tx.column::<Value>("UPDATE _decisions SET answer=? WHERE turn=? AND call_id=? AND model=? AND question=? AND input=? AND answer IS NULL RETURNING item", params![answer,self.turn,self.id,g.model,g.question,g.input])?;
        for (i, item) in items.iter().enumerate() {
            let event:String=tx.scalar("SELECT json_patch(json_object('call_id',?1,'item',?2,'cached',json(CASE WHEN ?3 THEN 'true' ELSE 'false' END)),CASE WHEN ?3 THEN '{}' ELSE json_object('cache_write_tokens',coalesce(?4->>'$.usage.input_tokens_details.cache_write_tokens',0)) END)",params![self.id,item,cached.is_some()||i>0,response])?;
            runtime::log(&tx, self.session, self.turn, "decision", &event)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn run(&self, db: &mut Connection, args: &str) -> Result<String> {
        self.prepare(db, args)?;
        let groups: Vec<Group> = db
            .tuples::<(String, String, String, String)>(
                "SELECT model,question,input,json_object('model',model,'input',input,'questions',json(CASE WHEN json_type(question)='array' THEN question ELSE json_array(json(question)) END))
        FROM _decisions WHERE turn=? AND call_id=? AND answer IS NULL GROUP BY model,question,input ORDER BY min(rowid)",
                params![self.turn, self.id],
            )?
            .into_iter()
            .map(|(model, question, input, body)| {
                let (endpoint, name) = crate::provider::resolve(db, &model)?;
                let body = if endpoint.provider.is_empty() {
                    body
                } else {
                    db.scalar("SELECT json_set(?,'$.model',?)", [body.as_str(), name])?
                };
                Ok(Group {
                    model,
                    question,
                    input,
                    body,
                    endpoint,
                })
            })
            .collect::<Result<_>>()?;
        let fresh: bool = db.scalar("SELECT coalesce(?->>'fresh',0)", [args])?;
        let mut misses = Vec::new();
        for group in groups {
            let cached = if fresh {
                None
            } else {
                db.scalar("SELECT answer FROM _decisions WHERE model=? AND question=? AND input=? AND answer IS NOT NULL ORDER BY rowid DESC LIMIT 1",params![group.model,group.question,group.input]).optional()?
            };
            if cached.is_some() {
                self.save(db, &group, cached, "{}", 0.)?
            } else {
                misses.push(group)
            }
        }
        let limits = if self.mode.starts_with("direct-") {
            (8, 1)
        } else if self.mode == "layout" {
            (3, 1)
        } else {
            model::limits("/decisions")
        };
        let workers = crate::store::cfg(db, "luna_workers", 12)?.clamp(1, 32);
        for chunk in misses.chunks(workers as usize) {
            std::thread::scope(|scope| -> Result<()> {
                let (sender, receiver) = std::sync::mpsc::channel();
                for group in chunk {
                    let sender = sender.clone();
                    scope.spawn(move || {
                        let start = Instant::now();
                        let result =
                            model::post_within(&group.endpoint, "/decisions", &group.body, limits)
                                .map_err(|e| e.to_string());
                        let _ = sender.send((group, result, start.elapsed().as_secs_f64()));
                    });
                }
                drop(sender);
                let mut failure = None;
                for (group, result, elapsed) in receiver {
                    let saved = match result {
                        Ok(response) => self.save(db, group, None, &response, elapsed),
                        Err(e) => Err(e.into()),
                    };
                    if let Err(e) = saved {
                        failure = Some(e)
                    }
                }
                failure.map_or(Ok(()), Err)
            })?;
        }
        let (count,answer,limit):(i64,Option<String>,i64)=db.tuple("SELECT count(*),answer,coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='max_chars'),8000) FROM _decisions WHERE turn=? AND call_id=?",params![self.turn,self.id])?;
        let answer = answer.unwrap_or_default();
        if self.mode == "decide_batch"
            || (matches!(self.mode, "luna" | "choose" | "decide")
                && answer.chars().count() as i64 > limit)
        {
            return Ok(db.scalar(
                "SELECT json_object('table','_decisions','turn',?,'call_id',?,'rows',?)",
                params![self.turn, self.id, count],
            )?);
        }
        if self.mode == "decide" {
            return Ok(db.scalar("SELECT coalesce(?1->'probability',?1)", [answer])?);
        }
        Ok(answer)
    }
}

pub fn judge(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    mode: &str,
    text: &str,
    questions: &str,
) -> Result<String> {
    if mode.starts_with("direct-") && text.chars().count() > 50000 {
        runtime::say(
            session,
            &format!("  luna {mode} skipped (evidence too large)"),
        );
        return Ok("{}".into());
    }
    let text = crate::local::clip(text, 50000);
    let args: String = db.scalar(
        "SELECT json_object('text',?,'questions',json(?))",
        [text, questions],
    )?;
    let id = if matches!(mode, "review" | "recheck") || mode.starts_with("direct-") {
        let model: String = db.scalar(
            "SELECT coalesce((SELECT v FROM _config WHERE k='luna'),'gpt-6-luna')",
            [],
        )?;
        format!(
            "internal:{mode}:{}",
            crate::sha256(format!("{model}\0{args}"))
        )
    } else {
        format!("internal:{mode}")
    };
    let call = Call {
        session,
        turn,
        owner,
        id: &id,
        mode,
    };
    match call.run(db, &args) {
        Ok(value) => Ok(value),
        Err(e) if matches!(e.to_string().as_str(), "session busy" | "interrupted") => Err(e),
        Err(e) => {
            runtime::say(session, &format!("  luna {mode} unavailable ({e})"));
            Ok("{}".into())
        }
    }
}

pub fn route(db: &mut Connection, session: &str, turn: i64, owner: &str) -> Result<()> {
    let mut context = "{}".to_string();
    for row in db.column::<String>(
        "SELECT body FROM _log WHERE turn=? AND kind='context' ORDER BY id",
        [turn],
    )? {
        context = if context == "{}" {
            row
        } else {
            db.scalar("SELECT json_patch(?,?)", [context, row])?
        };
    }
    let questions: String = db.scalar(
        concat!(
            include_str!("../sql/context-budget.sql"),
            include_str!("../sql/routing.sql")
        ),
        params![session, include_str!("../sql/route.json"), context],
    )?;
    let swarm_worker: bool = db.scalar(
        "SELECT EXISTS(SELECT 1 FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget JOIN _log l ON l.kind='route' AND b.scope='turn:'||l.turn WHERE t.session=?1 AND l.body->>'$.swarm.choice' IN ('fleet','massive'))",
        [session],
    )?;
    let enabled = crate::store::cfg(db, "route", 1)? != 0 && !swarm_worker;
    let choices = if enabled && questions != "[]" {
        let text:String=db.scalar("SELECT coalesce((SELECT 'Assistant, before: '||substr(body->>'answer',1,1500)||char(10,10)||'User: ' FROM _log WHERE session=?1 AND kind='end' ORDER BY id DESC LIMIT 1),'')||json_extract(body,'$')||coalesce((SELECT group_concat(char(10)||key||': '||substr(value,1,1800),'') FROM json_each(?3) WHERE key LIKE 'past chats%' OR key='imports' OR key LIKE 'inbox%' OR key='open assignments'),'') FROM _log WHERE id=?2",params![session,turn,context])?;
        judge(db, session, turn, owner, "route", &text, &questions)?
    } else {
        "{}".into()
    };
    let tx = runtime::owned(db, session, owner)?;
    let route: String = tx.scalar(include_str!("../sql/route.sql"), params![context, choices])?;
    runtime::log(&tx, session, turn, "route", &route)?;
    tx.commit()?;
    let effort: String = db.scalar("SELECT coalesce(?->>'effort','')", [&route])?;
    runtime::say(session, &format!("  effort: {effort}"));
    Ok(())
}

pub fn review(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    answer: &str,
) -> Result<bool> {
    let draft:String=db.scalar("WITH joined AS (SELECT DISTINCT body->>'call_id' c FROM _log WHERE turn=?1 AND kind='waiting'),
    kept AS (SELECT id,text FROM (SELECT id,text,size,coalesce(sum(size) OVER (ORDER BY id DESC ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING),0) AS before
        FROM (SELECT id,substr(body->>'output',1,4000) AS text,length(json_quote(substr(body->>'output',1,4000)))-2 AS size FROM _log WHERE turn=?1 AND kind='result')) WHERE size<=19000-before)
    SELECT py_json(json_patch(json_object('request',substr(json_extract(body,'$'),1,2000),'evidence',json((SELECT json_group_array(text ORDER BY id) FROM kept)),
    'draft',CASE WHEN length(?2)<=6000 THEN ?2 ELSE substr(?2,1,3000)||' [excerpt omitted] '||substr(?2,-3000) END,
    'draft_sha256',?3),CASE WHEN EXISTS(SELECT 1 FROM joined) THEN json_object('team',json((SELECT json_group_array(o) FROM (SELECT * FROM (SELECT id,substr(body->>'output',1,3500) o FROM _log WHERE turn=?1 AND kind='result' AND body->>'call_id' IN (SELECT c FROM joined) ORDER BY id DESC LIMIT 2) ORDER BY id)))) ELSE '{}' END),0) FROM _log WHERE id=?1",params![turn,answer,crate::sha256(answer.as_bytes())])?;
    let revised: bool = db.scalar(
        "SELECT EXISTS(SELECT 1 FROM _log WHERE turn=? AND kind='revision')",
        [turn],
    )?;
    let (spec, sent) = if revised {
        (CHECK.to_owned(), CHECK.to_owned())
    } else {
        let joined: bool = db.scalar(
            "SELECT EXISTS(SELECT 1 FROM _log WHERE turn=? AND kind='waiting')",
            [turn],
        )?;
        let spec: String = if joined {
            db.scalar("SELECT json_insert(?1,'$[#]',json_object('name','conflict','type','predicate','instructions','Do the workers disagree about a material fact that the draft leaves unresolved?'))",
            [include_str!("../sql/review.json")])?
        } else {
            include_str!("../sql/review.json").into()
        };
        let sent: String = db.scalar(
            "SELECT json_group_array(json_remove(value,'$.flag_at','$.flag_value')) FROM json_each(?1)",
            [&spec],
        )?;
        (spec, sent)
    };
    let choices = judge(
        db,
        session,
        turn,
        owner,
        if revised { "recheck" } else { "review" },
        &draft,
        &sent,
    )?;
    let flags: String = db.scalar(
        "SELECT json_group_array(q.value->>'name') FROM json_each(?2) q,json_each(?1) a WHERE a.key=q.value->>'name'
           AND coalesce((SELECT p.value->>'probability' FROM json_each(a.value,'$.probabilities') p WHERE p.value->>'value'=q.value->>'flag_value'),a.value->>'probability')>=coalesce(q.value->>'flag_at',0.85)",
        params![choices, spec],
    )?;
    if flags == "[]" {
        return Ok(false);
    }
    let tx = runtime::owned(db, session, owner)?;
    runtime::log(&tx, session, turn, "revision", &flags)?;
    tx.commit()?;
    let raised: bool = db.scalar(
        "SELECT EXISTS(SELECT 1 FROM json_each(?) WHERE value='conflict') AND coalesce((SELECT v FROM _config WHERE k='effort_mode'),'auto')!='fixed'",
        [&flags],
    )?;
    if raised {
        runtime::say(session, "  effort: high (worker conflict)");
    }
    Ok(true)
}

const CHECK: &str = r#"[{"name":"incomplete","type":"predicate","instructions":"Does the replacement depend on an unseen draft or omit the main answer to the request? A clarification alone is insufficient. Allow justified refusals and partial answers when evidence is unavailable. Ignore excerpt truncation."}]"#;

const NOT_A_LIST: &str =
    "the reply is not a JSON array of items with the keys \"find\" and \"replace\"";

#[derive(deser::Deserialize)]
struct Change {
    find: String,
    replace: String,
}

pub fn apply(draft: &str, list: &str) -> std::result::Result<(usize, String), String> {
    let list = list.trim();
    let (start, end) = match (list.find('['), list.rfind(']')) {
        (Some(start), Some(end)) if start < end => (start, end + 1),
        _ => return Err(NOT_A_LIST.into()),
    };
    let changes: Vec<Change> =
        deser_json::from_str(&list[start..end]).map_err(|_| NOT_A_LIST.to_string())?;
    if changes.is_empty() {
        return Err("the list is empty".into());
    }
    let mut spans = Vec::new();
    for change in &changes {
        if change.find.is_empty() {
            return Err("an item has no \"find\" passage".into());
        }
        let mut found = draft.match_indices(&change.find);
        let Some((at, _)) = found.next() else {
            return Err(format!(
                "a passage occurs zero times: {}",
                crate::local::clip(&change.find, 60)
            ));
        };
        if found.next().is_some() {
            return Err(format!(
                "a passage occurs more than once: {}",
                crate::local::clip(&change.find, 60)
            ));
        }
        spans.push((at, at + change.find.len(), &change.replace));
    }
    spans.sort();
    if spans.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err("two items overlap".into());
    }
    let mut text = String::with_capacity(draft.len());
    let mut last = 0;
    for (start, end, replace) in spans {
        text.push_str(&draft[last..start]);
        text.push_str(replace);
        last = end;
    }
    text.push_str(&draft[last..]);
    Ok((changes.len(), text))
}
