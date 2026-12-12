use crate::{Result, runtime, store};
use rusqlite::{Connection, OptionalExtension, params};
use std::io::{self, IsTerminal, Read, Write};

fn approve(description: &str) -> bool {
    println!("{description}");
    print!("  Type yes to approve this action > ");
    let mut line = String::new();
    io::stdout().flush().is_ok() && io::stdin().read_line(&mut line).is_ok() && line.trim() == "yes"
}

fn fresh(db: &Connection) -> Result<String> {
    Ok(db.query_row(
        "SELECT strftime('%Y%m%d-%H%M%S-','now','localtime')||lower(hex(randomblob(2)))",
        [],
        |r| r.get(0),
    )?)
}

pub fn chat(args: &[String], grants: &[String]) -> Result<()> {
    let new = args.first().is_some_and(|s| s == "--new");
    let mut prompt = if new || args.first().is_some_and(|s| s == "-c") {
        args[1..].join(" ")
    } else {
        args.join(" ")
    };
    let interactive = prompt.is_empty() && io::stdin().is_terminal() && io::stdout().is_terminal();
    if !io::stdin().is_terminal() {
        let mut input = String::new();
        io::stdin().read_to_string(&mut input)?;
        if !input.trim().is_empty() {
            prompt = format!("{prompt}\n\n{input}").trim().into();
        }
    }
    if !interactive && prompt.is_empty() {
        return Ok(());
    }
    let (mut db, _) = store::open()?;
    if interactive {
        crate::local::configure(grants, Some(approve));
        if grants.iter().any(|g| g == "yolo") {
            println!("  YOLO · commands, edits and destructive SQL run without approval");
        } else if !grants.is_empty() {
            println!("  Allowed in this chat · {}", grants.join(", "));
        }
        if crate::local::with(|a| a.ask_local) {
            println!("  Local files and commands · ask before use");
        }
    }
    let last:Option<String>=db.query_row("SELECT session FROM _log WHERE kind='user' AND session NOT GLOB 'scheduled-*' AND session NOT GLOB 'agent-*' ORDER BY id DESC LIMIT 1",[],|r|r.get(0)).optional()?;
    let mut session = match last {
        Some(s) if !new => s,
        _ => fresh(&db)?,
    };
    if let Some(turn) = runtime::open_turn(&db, &session)? {
        runtime::say(&session, &format!("  resuming turn {turn}"));
        match runtime::run(&mut db, &session, turn)? {
            Some(answer) => println!("{answer}"),
            None => return Err("this session is paused; use walnut tick when it is due".into()),
        }
    }
    loop {
        if interactive {
            print!("walnut › ");
            io::stdout().flush()?;
            prompt.clear();
            if io::stdin().read_line(&mut prompt)? == 0 {
                break;
            }
            prompt = prompt.trim().into();
            match prompt.as_str() {
                "" => continue,
                "/exit" | "/quit" => break,
                "/new" => {
                    session = fresh(&db)?;
                    continue;
                }
                "/help" => {
                    println!("/new /sessions /log /usage /permissions /exit");
                    continue;
                }
                "/permissions" => {
                    let (granted, ask) = crate::local::with(|a| {
                        (
                            a.permissions.iter().cloned().collect::<Vec<_>>(),
                            a.ask_local,
                        )
                    });
                    println!(
                        "  {}",
                        if granted.is_empty() {
                            "Default workspace access".into()
                        } else {
                            granted.join(", ")
                        }
                    );
                    if ask && !granted.iter().any(|g| g == "local") {
                        println!("  Local reads · ask before first use");
                    }
                    continue;
                }
                "/sessions" => {
                    crate::owner::run("sessions", &[])?;
                    continue;
                }
                "/log" | "/usage" => {
                    crate::owner::run(&prompt[1..], &[session.clone()])?;
                    continue;
                }
                _ if prompt.starts_with('/') => {
                    eprintln!("unknown command");
                    continue;
                }
                _ => (),
            }
        }
        let turn = runtime::start(&mut db, &session, &prompt, grants)?;
        match runtime::run(&mut db, &session, turn)? {
            Some(answer) => println!("{answer}"),
            None => {
                println!("Paused session {session}");
                break;
            }
        }
        crate::outbox::deliver(&db)?;
        if !interactive {
            break;
        }
    }
    Ok(())
}

pub fn recall(db: &Connection, session: &str, turn: i64, text: &str) -> Result<()> {
    if session.starts_with("agent-")
        || session.starts_with("scheduled-")
        || !db.query_row(
            "SELECT coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='recall'),1)",
            [],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Ok(());
    }
    let words = text.to_lowercase();
    let mut terms = Vec::new();
    let stop = "the and that with for this from what how can you are was were did about have had our last previous tell please would could should remember";
    for term in words.split(|c: char| !c.is_alphanumeric()) {
        if (3..=48).contains(&term.chars().count())
            && !stop.split_whitespace().any(|w| w == term)
            && !terms.contains(&term)
        {
            terms.push(term)
        }
        if terms.len() == 12 {
            break;
        }
    }
    let recent = [
        "last time",
        "where did we leave",
        "where were we",
        "catch me up",
        "previous chat",
        "previous session",
        "recent work",
    ]
    .iter()
    .any(|s| words.contains(s));
    let search = terms
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(" OR ");
    let past = if recent || !terms.is_empty() {
        let condition = if recent {
            "ORDER BY u.id DESC"
        } else {
            "AND _recall MATCH ?2 ORDER BY rank,u.id DESC"
        };
        let sql=format!("SELECT json_group_array(json_array(session,turn,stamp,q,a)) FROM
        (SELECT u.session,u.turn,datetime(u.at,'unixepoch','localtime') stamp,substr(question,1,200) q,substr(answer,1,450) a
        FROM _recall JOIN _log u ON u.id=_recall.rowid WHERE u.session<>?1 AND ?2 IS NOT NULL {condition} LIMIT 3)");
        db.query_row(&sql, params![session, search], |r| r.get::<_, String>(0))?
    } else {
        "[]".into()
    };
    let context:String=db.query_row("SELECT json_patch('{}',json_object(
    'saved',nullif((SELECT json_group_array(fact) FROM (SELECT substr(fact,1,300) fact FROM walnut_memory ORDER BY id DESC LIMIT 10)),'[]')->'$',
    'past chats (session, turn, local time, question, answer; up to 3)',json(nullif(?1,'[]')),
    'matching skills',json(nullif((SELECT json_group_array(json_array(skill,section)) FROM
    (SELECT skill,section FROM skills JOIN json_each(?2) term ON instr(' '||replace(replace(lower(skill),'-',' '),'_',' '),' '||term.value)>0 OR instr(' '||lower(section),' '||term.value)>0 GROUP BY skill,section ORDER BY max(lower(skill)=term.value) DESC,count(*) DESC,skill LIMIT 5)),'[]')),
    'imports',json(nullif((SELECT json_group_array(json_array(table_name,substr(headings,1,500))) FROM (SELECT * FROM _inputs ORDER BY rowid DESC LIMIT 4)),'[]'))))",params![past,deser_json::to_string(&terms)?],|r|r.get(0))?;
    if context != "{}" {
        runtime::log(db, session, turn, "context", &context)?;
    }
    Ok(())
}
