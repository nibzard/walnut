use crate::{Result, artifact::Artifact, local, team};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{path::PathBuf, time::Duration};

const KINDS: [&str; 5] = ["message", "task", "skill", "fact", "artifact"];

fn identity(db: &Connection) -> Result<String> {
    Ok(db.query_row("SELECT id FROM _team_identity", [], |r| r.get(0))?)
}

fn remote(path: &str) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(Duration::from_secs(2))?;
    db.execute_batch("PRAGMA trusted_schema=OFF")?;
    Ok(db)
}

fn resolve(path: &str) -> Result<PathBuf> {
    let expanded = match path.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var("HOME")?).join(rest),
        None => PathBuf::from(path),
    };
    Ok(std::fs::canonicalize(expanded)?)
}

fn here(db: &Connection) -> Result<String> {
    let path = db
        .path()
        .filter(|p| !p.is_empty())
        .ok_or("peers need a file workspace")?;
    Ok(resolve(path)?.to_string_lossy().into_owned())
}

pub fn link(db: &mut Connection, fields: &[String], reply: bool) -> Result<()> {
    let name = &fields[0];
    let accepts = fields.get(2).map_or("message", String::as_str);
    let recipients = fields.get(3).map_or("owner", String::as_str);
    let alias = regex::Regex::new(r"^[a-zA-Z][a-zA-Z0-9_-]{0,47}$")?;
    if !alias.is_match(name) || accepts.split(',').any(|k| !KINDS.contains(&k)) {
        return Err(
            "use an alias and a comma-separated subset of message,task,skill,fact,artifact".into(),
        );
    }
    let recipient = regex::Regex::new(r"^[a-zA-Z0-9._-]{1,80}$")?;
    if !recipients.split(',').all(|r| recipient.is_match(r)) {
        return Err("use a comma-separated recipient list".into());
    }
    if reply && !accepts.split(',').any(|k| k == "task") {
        return Err("--reply requires inbound tasks".into());
    }
    let path = resolve(&fields[1])?.to_string_lossy().into_owned();
    let peer = identity(&remote(&path)?)?;
    if peer == identity(db)? {
        return Err("link a distinct workspace, not a copy of this database".into());
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO _team_peers VALUES (?,?,?,?)",
        params![name, peer, path, accepts],
    )?;
    tx.execute(
        "INSERT INTO _team_policy VALUES (?,?,?)",
        params![peer, recipients, reply as i64],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn queue(
    db: &Connection,
    sender: &str,
    target: &str,
    kind: &str,
    body: &str,
) -> Result<String> {
    let (name, recipient) = target.split_once(':').unwrap_or((target, ""));
    let peer: Option<String> = db
        .query_row("SELECT peer FROM _team_peers WHERE name=?", [name], |r| {
            r.get(0)
        })
        .optional()?;
    let Some(peer) = peer.filter(|_| !recipient.is_empty() && KINDS.contains(&kind)) else {
        return Err("use a linked alias:recipient and a supported message type".into());
    };
    let key: String = db.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    db.execute(
        "INSERT INTO _team_outbox(id,peer,sender,recipient,kind,body) VALUES (?,?,?,?,?,?)",
        params![key, peer, sender, recipient, kind, body],
    )?;
    Ok(key)
}

fn number(f: f64) -> String {
    if f.is_finite() && f.fract() == 0.0 {
        format!("{f:.1}")
    } else {
        f.to_string()
    }
}

fn value(v: rusqlite::types::ValueRef<'_>) -> String {
    match v {
        rusqlite::types::ValueRef::Integer(n) => n.to_string(),
        rusqlite::types::ValueRef::Real(f) => number(f),
        rusqlite::types::ValueRef::Text(t) => local::py(&String::from_utf8_lossy(t)),
        _ => "null".into(),
    }
}

pub fn share(db: &Connection, target: &str, kind: &str, key: &str) -> Result<String> {
    let id = || {
        key.parse::<i64>()
            .map_err(|_| -> Box<dyn std::error::Error> {
                format!("invalid literal for int() with base 10: {key:?}").into()
            })
    };
    let body = match kind {
        "skill" => {
            let rows = db
                .prepare("SELECT skill,section,body FROM skills WHERE skill=?")?
                .query_map([key], |r| {
                    Ok(format!(
                        "[{}, {}, {}]",
                        value(r.get_ref(0)?),
                        value(r.get_ref(1)?),
                        value(r.get_ref(2)?)
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            (!rows.is_empty()).then(|| format!("[{}]", rows.join(", ")))
        }
        "fact" => db
            .query_row(
                "SELECT topic,fact,source,confidence,expires,author FROM _team_facts WHERE id=?",
                [id()?],
                |r| {
                    let items = (0..6)
                        .map(|i| r.get_ref(i).map(value))
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    Ok(format!("[{}]", items.join(", ")))
                },
            )
            .optional()?,
        "artifact" => db
            .query_row(
                "SELECT name,format,content FROM _artifacts WHERE id=?",
                [id()?],
                |r| {
                    let content: Option<Vec<u8>> = r.get(2)?;
                    Ok(content.map(|data| {
                        format!(
                            "[{}, {}, {}]",
                            value(r.get_ref(0).unwrap_or(rusqlite::types::ValueRef::Null)),
                            value(r.get_ref(1).unwrap_or(rusqlite::types::ValueRef::Null)),
                            local::py(&STANDARD.encode(data))
                        )
                    }))
                },
            )
            .optional()?
            .flatten(),
        _ => return Err("share a skill, fact or artifact".into()),
    };
    let body = body.ok_or("unknown item")?;
    queue(db, "owner", target, kind, &body)
}

pub fn accept(db: &Connection, origin: &str) -> Result<String> {
    let row = db
        .query_row(
            "SELECT sender,kind,body FROM _team_inbox WHERE origin=? AND accepted IS NULL",
            [origin],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((sender, kind, body)) = row else {
        return Err("unknown or already accepted item".into());
    };
    if !db.query_row("SELECT json_valid(?)", [&body], |r| r.get::<_, bool>(0))? {
        return Err("malformed item".into());
    }
    let saved = match kind.as_str() {
        "skill" => {
            let rows = db
                .prepare("SELECT value->>0,value->>1,value->>2 FROM json_each(?) ORDER BY key")?
                .query_map([&body], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (skill, section, text) in &rows {
                db.execute(
                    "INSERT INTO skills VALUES (?,?,?)",
                    params![skill, section, text],
                )?;
            }
            rows.first().map(|r| r.0.clone()).ok_or("malformed item")?
        }
        "fact" => {
            if db.query_row("SELECT json_array_length(?)", [&body], |r| {
                r.get::<_, i64>(0)
            })? != 6
            {
                return Err("malformed item".into());
            }
            db.execute(
                "INSERT INTO _team_facts(author,topic,fact,source,confidence,expires) VALUES (?1||'/'||(?2->>5),?2->>0,?2->>1,?2->>2,?2->>3,?2->>4)",
                params![sender, body],
            )?;
            db.last_insert_rowid().to_string()
        }
        "artifact" => {
            let (name, format, content): (String, String, String) = db.query_row(
                "SELECT ?1->>0,?1->>1,?1->>2 WHERE json_array_length(?1)=3",
                [&body],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            let data = STANDARD.decode(content.as_bytes())?;
            let source = format!("walnut:{sender}/{origin}");
            Artifact {
                name: &name,
                format: &format,
                content: &data,
                source: Some(&source),
                inputs: &[],
            }
            .save(db, None, None)?
            .to_string()
        }
        _ => return Err("unsupported item".into()),
    };
    db.execute(
        "UPDATE _team_inbox SET accepted=unixepoch() WHERE origin=?",
        [origin],
    )?;
    Ok(saved)
}

struct Link {
    name: String,
    peer: String,
    path: String,
    allowed: String,
    recipients: String,
}

fn deliver(
    db: &mut Connection,
    here: &str,
    link: &Link,
    errors: &mut Vec<String>,
) -> Result<usize> {
    let Link {
        name,
        peer,
        path,
        allowed,
        recipients,
    } = link;
    let other = remote(path)?;
    let linked: bool = other.query_row(
        "SELECT EXISTS(SELECT 1 FROM _team_peers WHERE peer=? AND path=?)",
        params![identity(db)?, here],
        |r| r.get(0),
    )?;
    if identity(&other)? != *peer || !linked {
        return Err("peer identity or reciprocal link missing".into());
    }
    let mine = identity(db)?;
    let items = other
        .prepare("SELECT id,sender,recipient,kind,body FROM _team_outbox WHERE peer=? AND delivered IS NULL ORDER BY rowid")?
        .query_map([&mine], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut received = 0;
    for (key, sender, recipient, kind, body) in items {
        if !allowed.split(',').any(|k| k == kind) || !recipients.split(',').any(|r| r == recipient)
        {
            continue;
        }
        let origin = format!("{peer}/{key}");
        let author = format!("{name}:{sender}");
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let outcome = (|| -> Result<Option<bool>> {
            let current: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM _team_peers JOIN _team_policy USING(peer) WHERE peer=? AND accepts=? AND recipients=?)",
                params![peer, allowed, recipients],
                |r| r.get(0),
            )?;
            if !current {
                return Ok(None);
            }
            if tx.execute(
                "INSERT INTO _team_inbox VALUES (?,?,?,?,?,NULL) ON CONFLICT DO NOTHING",
                params![origin, author, recipient, kind, body],
            )? == 0
            {
                return Ok(Some(false));
            }
            if kind == "message" {
                team::send(&tx, &author, &recipient, &body, None, Some(&origin), None)?;
            }
            if kind == "task" {
                let args: String = tx.query_row(
                    "SELECT json_object('agent',?,'task',?)",
                    params![recipient, body],
                    |r| r.get(0),
                )?;
                team::spawn(&tx, &author, &origin, &args, None)?;
            }
            if kind == "task" || kind == "message" {
                tx.execute(
                    "UPDATE _team_inbox SET accepted=unixepoch() WHERE origin=?",
                    [&origin],
                )?;
            }
            Ok(Some(true))
        })();
        match outcome {
            Ok(None) => {
                tx.commit()?;
                break;
            }
            Ok(Some(counted)) => {
                tx.commit()?;
                received += usize::from(counted);
            }
            Err(e) => {
                drop(tx);
                errors.push(format!("{name}/{key}: {e}"));
            }
        }
    }
    let pending = db
        .prepare("SELECT id FROM _team_outbox WHERE peer=? AND delivered IS NULL")?
        .query_map([peer], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut ack = Vec::new();
    for key in pending {
        if other.query_row(
            "SELECT EXISTS(SELECT 1 FROM _team_inbox WHERE origin=?)",
            [format!("{mine}/{key}")],
            |r| r.get::<_, bool>(0),
        )? {
            ack.push(key);
        }
    }
    if !ack.is_empty() {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for key in ack {
            tx.execute(
                "UPDATE _team_outbox SET delivered=unixepoch() WHERE id=?",
                [key],
            )?;
        }
        tx.commit()?;
    }
    Ok(received)
}

pub fn sync(db: &mut Connection) -> Result<(usize, Vec<String>)> {
    let links = db
        .prepare("SELECT name,peer,path,accepts,recipients FROM _team_peers JOIN _team_policy USING(peer)")?
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if links.is_empty() {
        return Ok((0, Vec::new()));
    }
    let here = here(db)?;
    let mut received = 0;
    let mut errors = Vec::new();
    for (name, peer, path, allowed, recipients) in links {
        let link = Link {
            name,
            peer,
            path,
            allowed,
            recipients,
        };
        match deliver(db, &here, &link, &mut errors) {
            Ok(n) => received += n,
            Err(e) => errors.push(format!("{}: {e}", link.name)),
        }
    }
    Ok((received, errors))
}

pub fn report(received: usize, errors: &[String]) -> String {
    let errors = if errors.is_empty() {
        "[]".into()
    } else {
        format!(
            "[\n{}\n  ]",
            errors
                .iter()
                .map(|e| format!("    {}", local::encode(e, false)))
                .collect::<Vec<_>>()
                .join(",\n")
        )
    };
    format!("{{\n  \"received\": {received},\n  \"errors\": {errors}\n}}")
}
