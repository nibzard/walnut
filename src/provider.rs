use crate::store::Query;
use crate::terminal::Output;
use crate::{Result, mcp};
use rusqlite::{Connection, OptionalExtension};
use std::env;

const USAGE: &str = "usage: walnut provider [list]
       walnut provider add NAME --url URL [--secret SECRET]
       walnut provider remove NAME

The URL is the base address of an API with the OpenAI /responses endpoint.
Store the key with: walnut secret SECRET HOST
Use a model with: walnut config model NAME/MODEL";

#[derive(Clone, Default)]
pub struct Endpoint {
    pub provider: String,
    target: Option<(String, Option<String>)>,
}

impl Endpoint {
    pub fn address(&self, path: &str) -> Result<(String, Option<String>)> {
        let (base, key) = match &self.target {
            Some(target) => target.clone(),
            None => {
                let key = env::var("OPENAI_API_KEY")
                    .ok()
                    .filter(|s| !s.is_empty())
                    .ok_or("OPENAI_API_KEY is not set")?;
                let base = env::var("OPENAI_BASE_URL")
                    .unwrap_or_else(|_| "https://api.openai.com/v1".into());
                (base, Some(key))
            }
        };
        Ok((format!("{}{path}", base.trim_end_matches('/')), key))
    }
}

pub fn names(db: &Connection) -> Result<Vec<String>> {
    Ok(db.column("SELECT name FROM _providers ORDER BY name", [])?)
}

pub fn named(db: &Connection, name: &str) -> Result<Option<Endpoint>> {
    let row: Option<(String, Option<String>)> = db
        .tuple("SELECT url,secret FROM _providers WHERE name=?", [name])
        .optional()?;
    row.map(|(url, secret)| {
        let key = secret.map(|s| key(db, name, &url, &s)).transpose()?;
        Ok(Endpoint {
            provider: name.into(),
            target: Some((url, key)),
        })
    })
    .transpose()
}

pub fn resolve<'a>(db: &Connection, model: &'a str) -> Result<(Endpoint, &'a str)> {
    if let Some((name, rest)) = model.split_once('/')
        && let Some(endpoint) = named(db, name)?
    {
        return Ok((endpoint, rest));
    }
    Ok((Endpoint::default(), model))
}

fn host(url: &str) -> Result<String> {
    let uri: ureq::http::Uri = url
        .parse()
        .map_err(|_| format!("invalid provider URL {url}"))?;
    match (uri.scheme_str(), uri.host()) {
        (Some("http" | "https"), Some(host)) if uri.query().is_none() => {
            Ok(host.to_ascii_lowercase())
        }
        _ => Err(format!("invalid provider URL {url}").into()),
    }
}

fn key(db: &Connection, name: &str, url: &str, secret: &str) -> Result<String> {
    mcp::require_https(url, "provider credentials require HTTPS")?;
    let host = host(url)?;
    mcp::secret(db, &host, Some(&host), secret).map_err(|e| format!("provider {name}: {e}").into())
}

pub fn command(args: &[String]) -> Result<()> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    if matches!(words.as_slice(), ["-h" | "--help" | "help", ..]) {
        println!("{USAGE}");
        return Ok(());
    }
    let (name, url, secret) = match words.as_slice() {
        [] | ["list"] => {
            return Output::Table.show(
                &crate::store::open()?,
                "SELECT name AS Provider,url AS URL,coalesce(secret,'') AS Secret FROM _providers ORDER BY name",
                [],
            );
        }
        ["remove", name] => {
            if crate::store::open()?.execute("DELETE FROM _providers WHERE name=?", [name])? == 0 {
                return Err(format!("unknown provider {name}").into());
            }
            println!("removed {name}");
            return Ok(());
        }
        ["add", name, "--url", url] => (*name, *url, None),
        ["add", name, "--url", url, "--secret", secret]
        | ["add", name, "--secret", secret, "--url", url] => (*name, *url, Some(*secret)),
        _ => return Err(USAGE.into()),
    };
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("use letters, digits, - and _ in a provider name".into());
    }
    host(url)?;
    if secret.is_some() {
        mcp::require_https(url, "provider credentials require HTTPS")?;
    }
    let db = crate::store::open()?;
    db.execute(
        "INSERT OR REPLACE INTO _providers(name,url,secret) VALUES(?,?,?)",
        rusqlite::params![name, url, secret],
    )?;
    println!("added {name}. Use a model with: walnut config model {name}/MODEL");
    if let Err(e) = named(&db, name) {
        println!("{e}");
    }
    Ok(())
}
