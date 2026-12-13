use crate::Result;
use regex::Regex;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;
use ureq::http::{Request, Uri};

fn destination(url: &str) -> Result<Uri> {
    let uri: Uri = url.parse().map_err(|_| "invalid webhook URL")?;
    if !matches!(uri.scheme_str(), Some("https" | "http"))
        || uri.host().is_none_or(str::is_empty)
        || uri.authority().is_none_or(|a| a.as_str().contains('@'))
    {
        return Err("use an HTTP or HTTPS webhook URL without credentials".into());
    }
    Ok(uri)
}

fn webhook(db: &Connection, payload: &str, key: &str) -> Result<()> {
    let url: String = db.query_row("SELECT ?->>'url'", [payload], |r| r.get(0))?;
    let uri = destination(&url)?;
    let re = Regex::new(r"\{\{secret:(\w+)\}\}")?;
    let mut filled = String::new();
    let mut pos = 0;
    for cap in re.captures_iter(payload) {
        if uri.scheme_str() != Some("https") {
            return Err("webhook credentials require HTTPS".into());
        }
        let (secret, hosts): (String, String) = db
            .query_row(
                "SELECT value,hosts FROM _secrets WHERE name=?",
                [&cap[1]],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| "unknown webhook secret")?;
        if !hosts
            .split(',')
            .any(|h| uri.host().is_some_and(|host| host.eq_ignore_ascii_case(h)))
        {
            return Err("secret not allowed for this host".into());
        }
        let span = cap.get(0).unwrap();
        filled.push_str(&payload[pos..span.start()]);
        let escaped = deser_json::to_string(&secret)?;
        filled.push_str(&escaped[1..escaped.len() - 1]);
        pos = span.end();
    }
    filled.push_str(&payload[pos..]);
    let (url, method, headers, body): (String, String, String, String) = db.query_row(
        "SELECT ?1->>'url',coalesce(?1->>'method','POST'),coalesce(?1->'headers','{}'),
    CASE WHEN json_type(?1,'$.body')='text' THEN ?1->>'body' ELSE coalesce(?1->'body','null') END",
        [filled],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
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
    let agent = crate::tls::agent(30)?;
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
    let pending=db.prepare("SELECT id,kind,CAST(payload AS TEXT),key FROM outbox WHERE status='pending' ORDER BY id")?.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut sent = 0;
    for (id, kind, payload, key) in pending {
        let key = key
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("walnut-outbox-{id}"));
        let error = match kind.as_str() {
            "webhook" => webhook(db, &payload, &key),
            _ => Err("unknown outbox handler".into()),
        }
        .err()
        .map(|e| e.to_string());
        if let Some(reason) = &error {
            eprintln!("  outbox {id}: {reason}")
        } else {
            sent += 1
        }
        db.execute("UPDATE outbox SET attempts=attempts+1,
        status=CASE WHEN walnut_retry(status='sent',?1 IS NULL,attempts+1>=5) THEN 'pending' WHEN status='sent' OR ?1 IS NULL THEN 'sent' ELSE 'failed' END,
        error=CASE WHEN status='sent' THEN NULL ELSE ?1 END WHERE id=?2",params![error,id])?;
    }
    Ok(sent)
}
