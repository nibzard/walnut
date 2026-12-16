use crate::store::Query;
use crate::{Result, runtime, store};
use deser::Serialize;
use std::io::{self, IsTerminal, Read};

#[derive(Serialize)]
struct Artifact {
    id: i64,
    name: String,
    format: String,
}

#[derive(Serialize, Default)]
struct Reply {
    status: &'static str,
    session: Option<String>,
    turn: Option<i64>,
    answer: Option<String>,
    artifacts: Vec<Artifact>,
    error: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    usage: Option<std::collections::BTreeMap<String, i64>>,
}

fn execute(
    args: &[String],
    mut grants: Vec<String>,
    reply: &mut Reply,
    code: &mut i32,
) -> Result<()> {
    let (mut name, mut path, mut prompt) = (None, None, None);
    let mut attachments = Vec::new();
    let mut resume = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if crate::permission(arg, &mut grants) {
            continue;
        }
        match arg.as_str() {
            "--db" | "--session" | "--attach" => {
                let value = iter
                    .next()
                    .filter(|v| !v.starts_with('-') || v.as_str() == "-")
                    .ok_or_else(|| format!("argument {arg}: expected one argument"))?;
                if arg == "--attach" {
                    attachments.push(value);
                } else if arg == "--db" {
                    path = Some(value.as_str())
                } else {
                    name = Some(value.clone())
                }
            }
            _ if arg.starts_with("--db=") => path = Some(&arg[5..]),
            _ if arg.starts_with("--session=") => name = Some(arg[10..].to_owned()),
            "--resume" => resume = true,
            "--text" | "--json" => (),
            "--" => {
                if let Some(value) = iter.next() {
                    if prompt.is_some() || iter.next().is_some() {
                        return Err("provide a single quoted prompt".into());
                    }
                    prompt = Some(value.clone());
                }
                break;
            }
            _ if arg.starts_with('-') && arg != "-" => {
                return Err(format!("unrecognized arguments: {arg}").into());
            }
            _ if prompt.is_none() => prompt = Some(arg.clone()),
            _ => return Err("provide a single quoted prompt".into()),
        }
    }
    grants.sort();
    grants.dedup();
    if name.as_deref().is_some_and(crate::team::reserved) {
        return Err("this session ID is reserved for delegated tasks".into());
    }
    if let Some(id) = &name
        && (id.is_empty()
            || id.len() > 56
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)))
    {
        return Err(
            "use 1–56 letters, digits, dots, underscores or hyphens for the session ID".into(),
        );
    }
    let named = name.is_some();
    let id = reply
        .session
        .insert(name.unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()));
    if resume && grants.iter().any(|g| g == "yolo") {
        return Err("--yolo applies only to new requests".into());
    }
    crate::local::configure(&grants, None);
    if resume && !attachments.is_empty() {
        return Err("--resume cannot attach files".into());
    }
    if resume && (!named || prompt.is_some()) {
        return Err("--resume requires --session ID and no prompt".into());
    }
    if !resume {
        if prompt.as_deref().is_none_or(|s| s == "-") {
            if io::stdin().is_terminal() {
                return Err("provide a quoted prompt or pipe text to walnut run".into());
            }
            let mut input = String::new();
            io::stdin().read_to_string(&mut input)?;
            prompt = Some(input);
        }
        if prompt.as_ref().is_none_or(|s| s.trim().is_empty()) {
            return Err("the prompt is empty".into());
        }
    }
    *code = 1;
    if let Some(p) = path {
        store::select(p)?;
    }
    let mut db = store::open()?;
    let result = (|| -> Result<()> {
        let session = format!("agent-{id}");
        let turn = match prompt {
            Some(mut text) => {
                let files = attachments
                    .into_iter()
                    .map(|p| crate::artifact::Attachment::load(p))
                    .collect::<Result<Vec<_>>>()?;
                let tx = db.immediate()?;
                for file in files {
                    text.push_str("\nAttached artifact ID and any table names: ");
                    text.push_str(&file.save(&tx)?);
                }
                let turn = runtime::start_in(&tx, &session, &text, &grants)?;
                tx.commit()?;
                turn
            }
            None => runtime::open_turn(&db, &session)?.ok_or_else(|| {
                *code = 2;
                "no open turn for this session"
            })?,
        };
        reply.turn = Some(turn);
        reply.answer = runtime::run(&mut db, &session, turn).map_err(|e| {
            if e.to_string() == "session busy" {
                *code = 4;
                runtime::busy(&db, &session).into()
            } else {
                e
            }
        })?;
        reply.artifacts = db
            .prepare(
                "SELECT id,name,format FROM _artifacts WHERE turn_id IN (
                SELECT ?1 UNION SELECT t.turn FROM _team_tasks t
                JOIN _team_budgets b ON b.id=t.budget
                WHERE b.scope='turn:'||?1 AND t.state='done'
            ) ORDER BY id",
            )?
            .query_map([turn], |r| {
                Ok(Artifact {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    format: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let usage:String=db.scalar("WITH tasks AS (SELECT t.state,t.turn FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget WHERE b.scope='turn:'||?1),
        turns AS (SELECT ?1 AS turn UNION SELECT turn FROM tasks)
        SELECT json_object('calls',count(*),'tokens',coalesce(sum(tok_in+tok_out),0),'cached',coalesce(sum(cached),0),'output',coalesce(sum(tok_out),0),
        'parent_tokens',coalesce(sum(CASE WHEN m.turn=?1 THEN tok_in+tok_out ELSE 0 END),0),'luna_calls',coalesce(sum(kind LIKE 'luna:%'),0),
        'agents',(SELECT count(*) FROM tasks),'completed',(SELECT count(*) FROM tasks WHERE state='done'),'artifacts',?2)
        FROM _usage_turns m JOIN _usage u ON u.id=m.usage WHERE m.turn IN turns",[turn, reply.artifacts.len() as i64])?;
        reply.usage = Some(deser_json::from_str(&usage)?);
        if reply.answer.is_some() {
            reply.status = "ok";
            *code = 0
        } else {
            reply.status = "paused";
            *code = 3
        }
        Ok(())
    })();
    if let Err(e) = result {
        let text = e.to_string();
        let open = reply.turn.is_some()
            && !text.starts_with("session busy")
            && text != "interrupted"
            && runtime::open_turn(
                &db,
                &format!("agent-{}", reply.session.as_deref().unwrap_or_default()),
            )
            .ok()
            .flatten()
                == reply.turn;
        if open {
            return Err(format!(
                "{text} · use walnut run --session {} --resume",
                reply.session.as_deref().unwrap_or("ID")
            )
            .into());
        }
        return Err(e);
    }
    Ok(())
}

pub fn command(args: &[String], grants: Vec<String>) -> Result<()> {
    let flags = &args[..args.iter().position(|a| a == "--").unwrap_or(args.len())];
    if flags.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        println!(
            "walnut run [--db PATH] [--session ID] [--attach PATH]... [--text | --json] [--yolo] [--allow-local] [--allow-delivery] [--allow-destructive] [--resume | PROMPT]\nOmit PROMPT to read standard input. Each task starts fresh unless you supply --session.\nAttachments persist in the workspace. Use --db for a separate workspace."
        );
        return Ok(());
    }
    let text_pos = flags.iter().position(|a| a == "--text");
    let json_pos = flags.iter().position(|a| a == "--json");
    let text = text_pos.is_some() && json_pos.is_none();
    let mut code = 2;
    let mut reply = Reply {
        status: "error",
        ..Default::default()
    };
    let flag = runtime::INTERRUPT.clone();
    signal_hook::flag::register_conditional_shutdown(
        signal_hook::consts::SIGINT,
        130,
        flag.clone(),
    )?;
    signal_hook::flag::register(signal_hook::consts::SIGINT, flag)?;
    let result = if let (Some(t), Some(j)) = (text_pos, json_pos) {
        Err(format!(
            "argument {}: not allowed with argument {}",
            flags[t.max(j)],
            flags[t.min(j)]
        )
        .into())
    } else {
        execute(args, grants, &mut reply, &mut code)
    };
    if let Err(e) = result {
        if e.to_string() == "session busy" {
            code = 4;
        }
        if e.to_string() == "interrupted" {
            code = 130;
            reply.error = Some(format!(
                "interrupted · use walnut run --session {} --resume",
                reply.session.as_deref().unwrap_or("ID")
            ));
        } else {
            reply.error = Some(e.to_string());
        }
    }
    if text {
        if code == 0 {
            println!("{}", reply.answer.unwrap_or_default())
        } else if let Some(error) = reply.error {
            eprintln!("{error}")
        } else {
            eprintln!("Paused session {}", reply.session.unwrap_or_default())
        }
    } else {
        println!("{}", deser_json::to_string(&reply)?)
    }
    if code != 0 {
        std::process::exit(code)
    }
    Ok(())
}
