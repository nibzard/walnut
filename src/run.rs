use crate::{Result, runtime, store};
use deser::{Deserialize, Serialize};
use std::io::{self, IsTerminal, Read};

#[derive(Serialize, Deserialize)]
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
    usage: Option<std::collections::BTreeMap<String, i64>>,
}

fn execute(args: &[String], reply: &mut Reply, code: &mut i32) -> Result<()> {
    let (mut name, mut path, mut prompt) = (None, None, None);
    let mut resume = false;
    let mut grants = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--db" => path = Some(iter.next().ok_or("missing database path")?),
            "--session" => name = Some(iter.next().ok_or("missing session ID")?.clone()),
            "--resume" => resume = true,
            "--text" | "--json" => (),
            "--allow-destructive" | "--allow-delivery" | "--allow-local" => {
                grants.push(arg[8..].to_string())
            }
            "--yolo" => grants.extend(["local".to_string(), "yolo".to_string()]),
            "--" if prompt.is_none() => {
                prompt = Some(iter.next().ok_or("missing prompt")?.clone());
            }
            _ if arg.starts_with("--") => return Err(format!("unknown option {arg}").into()),
            _ if prompt.is_none() => prompt = Some(arg.clone()),
            _ => return Err("provide a single quoted prompt".into()),
        }
    }
    grants.sort();
    grants.dedup();
    if resume && grants.iter().any(|g| g == "yolo") {
        return Err("--yolo applies only to new requests".into());
    }
    crate::local::configure(&grants, None);
    if resume && (name.is_none() || prompt.is_some()) {
        return Err("--resume requires --session ID and no prompt".into());
    }
    if let Some(id) = &name
        && (id.is_empty()
            || id.len() > 56
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            || id.starts_with("team-"))
    {
        return Err("invalid or reserved session ID".into());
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
    let (mut db, _) = match path {
        Some(p) => store::open_path(p)?,
        None => store::open()?,
    };
    let id = match name {
        Some(id) => id,
        None => db.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?,
    };
    let session = format!("agent-{id}");
    reply.session = Some(id);
    let turn = match prompt {
        Some(text) => runtime::start(&mut db, &session, &text, &grants)?,
        None => runtime::open_turn(&db, &session)?.ok_or_else(|| {
            *code = 2;
            "no open turn for this session"
        })?,
    };
    reply.turn = Some(turn);
    reply.answer = runtime::drive(&mut db, &session, turn)?;
    reply.artifacts = db
        .prepare("SELECT id,name,format FROM _artifacts WHERE turn_id=? ORDER BY id")?
        .query_map([turn], |r| {
            Ok(Artifact {
                id: r.get(0)?,
                name: r.get(1)?,
                format: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let usage:String=db.query_row("WITH tasks AS (SELECT t.state,t.turn FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget WHERE b.scope='turn:'||?1),
    turns AS (SELECT ?1 AS turn UNION SELECT turn FROM tasks)
    SELECT json_object('calls',count(*),'tokens',coalesce(sum(tok_in+tok_out),0),'cached',coalesce(sum(cached),0),'output',coalesce(sum(tok_out),0),
    'parent_tokens',coalesce(sum(CASE WHEN m.turn=?1 THEN tok_in+tok_out ELSE 0 END),0),'luna_calls',coalesce(sum(kind LIKE 'luna:%'),0),
    'agents',(SELECT count(*) FROM tasks),'completed',(SELECT count(*) FROM tasks WHERE state='done'),'artifacts',(SELECT count(*) FROM _artifacts WHERE turn_id IN turns))
    FROM _usage_turns m JOIN _usage u ON u.id=m.usage WHERE m.turn IN turns",[turn],|r|r.get(0))?;
    reply.usage = Some(deser_json::from_str(&usage)?);
    if reply.answer.is_some() {
        reply.status = "ok";
        *code = 0
    } else {
        reply.status = "paused";
        *code = 3
    }
    Ok(())
}

pub fn command(args: &[String]) -> Result<()> {
    if args == ["--help"] || args == ["-h"] {
        println!(
            "walnut-rs run [--db PATH] [--session ID] [--text | --json] [--yolo] [--allow-local] [--resume | PROMPT]"
        );
        return Ok(());
    }
    let text = args.iter().any(|a| a == "--text");
    let mut code = 2;
    let mut reply = Reply {
        status: "error",
        ..Default::default()
    };
    let result = if text && args.iter().any(|a| a == "--json") {
        Err("choose --text or --json".into())
    } else {
        execute(args, &mut reply, &mut code)
    };
    if let Err(e) = result {
        if e.to_string() == "session busy" {
            code = 4;
        }
        reply.error = Some(e.to_string());
    }
    if text {
        if code == 0 {
            println!("{}", reply.answer.unwrap_or_default())
        } else {
            eprintln!("{}", reply.error.as_deref().unwrap_or("session paused"))
        }
    } else {
        println!("{}", deser_json::to_string(&reply)?)
    }
    if code != 0 {
        std::process::exit(code)
    }
    Ok(())
}
