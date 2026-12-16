use crate::store::Query;
use crate::{Result, artifact::Artifact, local, team};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{path::PathBuf, time::Duration};

const KINDS: [&str; 5] = ["message", "task", "skill", "fact", "artifact"];

fn identity(db: &Connection) -> Result<String> {
    Ok(db.scalar("SELECT id FROM _team_identity", [])?)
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
    let tx = db.immediate()?;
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
        .scalar("SELECT peer FROM _team_peers WHERE name=?", [name])
        .optional()?;
    let Some(peer) = peer.filter(|_| !recipient.is_empty() && KINDS.contains(&kind)) else {
        return Err("use a linked alias:recipient and a supported message type".into());
    };
    let key: String = db.scalar("SELECT lower(hex(randomblob(16)))", [])?;
    db.execute(
        "INSERT INTO _team_outbox(id,peer,sender,recipient,kind,body) VALUES (?,?,?,?,?,?)",
        params![key, peer, sender, recipient, kind, body],
    )?;
    Ok(key)
}

fn value(v: rusqlite::types::ValueRef<'_>) -> String {
    local::json_value(v, true)
}

fn array(row: &rusqlite::Row<'_>) -> rusqlite::Result<String> {
    let items = (0..row.as_ref().column_count())
        .map(|i| row.get_ref(i).map(value))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(format!("[{}]", items.join(", ")))
}

pub fn share(db: &Connection, target: &str, kind: &str, key: &str) -> Result<String> {
    let id = || {
        key.parse::<i64>()
            .map_err(|_| -> Box<dyn std::error::Error> { "use a numeric ID".into() })
    };
    let body = match kind {
        "skill" => {
            let rows = db
                .prepare("SELECT skill,section,body FROM skills WHERE skill=?")?
                .query_map([key], array)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            (!rows.is_empty()).then(|| format!("[{}]", rows.join(", ")))
        }
        "fact" => db
            .query_row(
                "SELECT topic,fact,source,confidence,expires,author FROM _team_facts WHERE id=?",
                [id()?],
                array,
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
        .tuple::<(String, String, String)>(
            "SELECT sender,kind,body FROM _team_inbox WHERE origin=? AND accepted IS NULL",
            [origin],
        )
        .optional()?;
    let Some((sender, kind, body)) = row else {
        return Err("unknown or already accepted item".into());
    };
    if !db.scalar::<bool>("SELECT json_valid(?)", [&body])? {
        return Err("malformed item".into());
    }
    let saved = match kind.as_str() {
        "skill" => {
            let rows = db.tuples::<(String, String, String)>(
                "SELECT value->>0,value->>1,value->>2 FROM json_each(?) ORDER BY key",
                [&body],
            )?;
            for (skill, section, text) in &rows {
                db.execute(
                    "INSERT INTO skills VALUES (?,?,?)",
                    params![skill, section, text],
                )?;
            }
            rows.first().map(|r| r.0.clone()).ok_or("malformed item")?
        }
        "fact" => {
            if db.scalar::<i64>("SELECT json_array_length(?)", [&body])? != 6 {
                return Err("malformed item".into());
            }
            db.execute(
                "INSERT INTO _team_facts(author,topic,fact,source,confidence,expires) VALUES (?1||'/'||(?2->>5),?2->>0,?2->>1,?2->>2,?2->>3,?2->>4)",
                params![sender, body],
            )?;
            db.last_insert_rowid().to_string()
        }
        "artifact" => {
            let (name, format, content): (String, String, String) = db.tuple(
                "SELECT ?1->>0,?1->>1,?1->>2 WHERE json_array_length(?1)=3",
                [&body],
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
    let linked: bool = other.scalar(
        "SELECT EXISTS(SELECT 1 FROM _team_peers WHERE peer=? AND path=?)",
        params![identity(db)?, here],
    )?;
    if identity(&other)? != *peer || !linked {
        return Err("peer identity or reciprocal link missing".into());
    }
    let mine = identity(db)?;
    let items = other
        .tuples::<(String, String, String, String, String)>("SELECT id,sender,recipient,kind,body FROM _team_outbox WHERE peer=? AND delivered IS NULL ORDER BY rowid",[&mine])?;
    let mut received = 0;
    for (key, sender, recipient, kind, body) in items {
        let origin = format!("{peer}/{key}");
        let refusal = if !allowed.split(',').any(|k| k == kind) {
            Some("kind")
        } else if !recipients.split(',').any(|r| r == recipient) {
            Some("recipient")
        } else {
            None
        };
        if let Some(reason) = refusal {
            let tx = db.immediate()?;
            let current: bool = tx.scalar("SELECT EXISTS(SELECT 1 FROM _team_peers JOIN _team_policy USING(peer) WHERE peer=? AND accepts=? AND recipients=?)
                AND NOT EXISTS(SELECT 1 FROM _team_inbox WHERE origin=?)",
                params![peer, allowed, recipients, origin])?;
            if current {
                tx.execute(
                    "INSERT INTO _team_refusals(origin,reason) VALUES(?,?) ON CONFLICT(origin) DO UPDATE SET reason=excluded.reason WHERE reason<>excluded.reason",
                    params![origin, reason],
                )?;
            }
            tx.commit()?;
            continue;
        }
        let author = format!("{name}:{sender}");
        let tx = db.immediate()?;
        let outcome = (|| -> Result<Option<bool>> {
            let current: bool = tx.scalar("SELECT EXISTS(SELECT 1 FROM _team_peers JOIN _team_policy USING(peer) WHERE peer=? AND accepts=? AND recipients=?)",
                params![peer, allowed, recipients])?;
            if !current {
                return Ok(None);
            }
            tx.execute("DELETE FROM _team_refusals WHERE origin=?", [&origin])?;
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
                let args: String = tx.scalar(
                    "SELECT json_object('agent',?,'task',?)",
                    params![recipient, body],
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
    let pending = db.column::<String>(
        "SELECT id FROM _team_outbox WHERE peer=? AND delivered IS NULL",
        [peer],
    )?;
    let refusals = other.scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='_team_refusals')",
        [],
    )?;
    let mut states = Vec::new();
    for key in pending {
        let origin = format!("{mine}/{key}");
        if other.scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM _team_inbox WHERE origin=?)",
            [&origin],
        )? {
            states.push((key, None, true));
        } else if refusals {
            let reason: Option<String> = other
                .scalar(
                    "SELECT reason FROM _team_refusals WHERE origin=?",
                    [&origin],
                )
                .optional()?;
            states.push((
                key,
                reason.map(|r| format!("blocked: the peer does not accept this {r}")),
                false,
            ));
        }
    }
    if !states.is_empty() {
        let tx = db.immediate()?;
        for (key, error, delivered) in states {
            if delivered {
                tx.execute(
                    "UPDATE _team_outbox SET delivered=unixepoch(),error=NULL WHERE id=? AND delivered IS NULL",
                    [key],
                )?;
            } else {
                tx.execute(
                    "UPDATE _team_outbox SET error=? WHERE id=? AND delivered IS NULL AND error IS NOT ?1",
                    params![error, key],
                )?;
            }
        }
        tx.commit()?;
    }
    Ok(received)
}

pub fn sync(db: &mut Connection) -> Result<(usize, Vec<String>)> {
    let links = db.tuples::<(String, String, String, String, String)>(
        "SELECT name,peer,path,accepts,recipients FROM _team_peers JOIN _team_policy USING(peer)",
        [],
    )?;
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
