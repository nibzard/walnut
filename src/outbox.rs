use crate::Result;
use crate::store::{self, Query};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;
use ureq::http::{Request, Uri};

fn destination(url: &str) -> Result<Uri> {
    crate::sources::http_uri(
        url,
        "invalid webhook URL",
        "use an HTTP or HTTPS webhook URL without credentials",
    )
}

fn webhook(db: &Connection, payload: &str, key: &str) -> Result<()> {
    let url: String = db
        .scalar::<Option<String>>(
            "SELECT CASE WHEN json_type(?1,'$.url')='text' THEN nullif(trim(?1->>'url'),'') END",
            [payload],
        )?
        .ok_or("webhook payload needs a nonempty url field")?;
    let uri = destination(&url)?;
    let filled = store::secrets(payload, |name| {
        if uri.scheme_str() != Some("https") {
            return Err("webhook credentials require HTTPS".into());
        }
        let (secret, hosts): (String, String) = db
            .tuple("SELECT value,hosts FROM _secrets WHERE name=?", [name])
            .map_err(|_| "unknown webhook secret")?;
        if !hosts
            .split(',')
            .any(|h| uri.host().is_some_and(|host| host.eq_ignore_ascii_case(h)))
        {
            return Err("secret not allowed for this host".into());
        }
        let escaped = deser_json::to_string(&secret)?;
        Ok(escaped[1..escaped.len() - 1].to_string())
    })?;
    let (url, method, headers, body): (String, String, String, String) = db.tuple(
        "SELECT ?1->>'url',coalesce(?1->>'method','POST'),coalesce(?1->'headers','{}'),
    CASE WHEN json_type(?1,'$.body')='text' THEN ?1->>'body' ELSE coalesce(?1->'body','null') END",
        [filled],
    )?;
    let target = destination(&url)?;
    if target.scheme() != uri.scheme() || target.authority() != uri.authority() {
        return Err("webhook destination changed".into());
    }
    let headers: BTreeMap<String, String> =
        deser_json::from_str(&headers).map_err(|_| "invalid webhook headers")?;
    let mut req = Request::builder()
        .method(method.as_str())
        .uri(target)
        .header("Idempotency-Key", key);
    if !headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("content-type"))
    {
        req = req.header("Content-Type", "application/json")
    }
    for (name, value) in headers {
        if !matches!(
            name.to_ascii_lowercase().as_str(),
            "idempotency-key" | "host" | "content-length" | "transfer-encoding"
        ) {
            req = req.header(name, value)
        }
    }
    let req = req.body(body).map_err(|_| "invalid webhook request")?;
    let agent = if crate::store::cfg(db, "webhook_private", 0)? != 0 {
        crate::tls::agent(30)?
    } else {
        crate::sources::pinned(&uri, 30)?
    };
    let status = agent
        .run(req)
        .map_err(|error| match error {
            ureq::Error::Timeout(_) => "webhook timed out",
            ureq::Error::HostNotFound => "webhook host not found",
            ureq::Error::ConnectionFailed => "webhook connection failed",
            ureq::Error::Io(_) => "webhook network error",
            ureq::Error::Tls(_) => "webhook TLS error",
            _ => "webhook request failed",
        })?
        .status();
    if !status.is_success() {
        return Err(format!("webhook HTTP {}", status.as_u16()).into());
    }
    Ok(())
}

pub fn deliver(db: &Connection) -> Result<usize> {
    if !db.is_autocommit() {
        return Err("delivery requires a committed workspace".into());
    }
    let claim = store::token(db)?;
    let unknown = db.column::<i64>("UPDATE outbox SET status='unknown',claim=NULL,claimed_until=NULL,
        error='outcome unknown after '||attempts||' attempts; check the receiver, then set status to sent or failed'
        WHERE status='pending' AND attempts>=5 AND claimed_until<=unixepoch('subsec') RETURNING id", [])?;
    for id in unknown {
        eprintln!(
            "  outbox {id}: outcome unknown after the last claim expired; reconcile it with the receiver"
        )
    }
    let mut last = 0;
    let mut sent = 0;
    loop {
        let row = db
            .tuple::<(i64, String, String, Option<String>)>(
                "UPDATE outbox SET claim=?1,claimed_until=unixepoch('subsec')+60,attempts=attempts+1 WHERE id=(SELECT id FROM outbox WHERE status='pending' AND attempts<5 AND id>?2 AND (claimed_until IS NULL OR claimed_until<=unixepoch('subsec')) ORDER BY id LIMIT 1)
                 RETURNING id,kind,CAST(payload AS TEXT),key",
                params![claim, last],
            )
            .optional()?;
        let Some((id, kind, payload, key)) = row else {
            break;
        };
        last = id;
        let key = key
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("walnut-outbox-{id}"));
        let error = match kind.as_str() {
            "webhook" => webhook(db, &payload, &key),
            _ => Err("unknown outbox handler".into()),
        }
        .err()
        .map(|e| e.to_string());
        let recorded = db.execute("UPDATE outbox SET
        status=CASE WHEN walnut_retry(status='sent',?1 IS NULL,attempts>=5) THEN 'pending' WHEN status='sent' OR ?1 IS NULL THEN 'sent' ELSE 'failed' END,
        error=CASE WHEN status='sent' THEN NULL ELSE ?1 END,claim=NULL,claimed_until=NULL WHERE id=?2 AND claim=?3",params![error,id,claim])?;
        match (&error, recorded) {
            (_, 0) => eprintln!(
                "  outbox {id}: claim expired before the result was recorded; a later claim retries with the same key"
            ),
            (Some(reason), _) => eprintln!("  outbox {id}: {reason}"),
            (None, _) => sent += 1,
        }
    }
    Ok(sent)
}
