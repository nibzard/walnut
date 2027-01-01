use crate::store::Query;
use crate::terminal::Output;
use crate::{Result, mcp};
use rusqlite::{Connection, OptionalExtension};
use std::env;
use std::sync::Mutex;

static HOST_OPENAI_TURN: Mutex<()> = Mutex::new(());
static HOST_OPENAI: Mutex<Option<String>> = Mutex::new(None);

pub fn host_openai_active() -> bool {
    crate::store::lock(&HOST_OPENAI)
        .as_deref()
        .is_some_and(|s| !s.is_empty())
}

pub fn with_host_openai<T>(key: &str, run: impl FnOnce() -> T) -> T {
    let _turn = crate::store::lock(&HOST_OPENAI_TURN);
    struct Reset(Option<String>);
    impl Drop for Reset {
        fn drop(&mut self) {
            *crate::store::lock(&HOST_OPENAI) = self.0.take();
        }
    }
    let previous = crate::store::lock(&HOST_OPENAI).replace(key.to_owned());
    let _reset = Reset(previous);
    run()
}

pub const USAGE: &str = "usage: walnut provider [list]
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
    pub fn new(provider: &str, url: &str, key: Option<String>) -> Self {
        Endpoint {
            provider: provider.into(),
            target: Some((url.into(), key)),
        }
    }

    pub fn address(&self, path: &str) -> Result<(String, Option<String>)> {
        let (base, key) = match &self.target {
            Some(target) => target.clone(),
            None => {
                if let Some(key) = crate::store::lock(&HOST_OPENAI)
                    .clone()
                    .filter(|s| !s.is_empty())
                {
                    ("https://api.openai.com/v1".into(), Some(key))
                } else {
                    let key = env::var("OPENAI_API_KEY")
                        .ok()
                        .filter(|s| !s.is_empty())
                        .ok_or("OPENAI_API_KEY is not set. Set it, or use /providers in a chat")?;
                    let base = env::var("OPENAI_BASE_URL")
                        .unwrap_or_else(|_| "https://api.openai.com/v1".into());
                    (base, Some(key))
                }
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
        Ok(Endpoint::new(name, &url, key))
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

pub fn usable(db: &Connection, model: &str) -> bool {
    resolve(db, model)
        .and_then(|(endpoint, _)| endpoint.address(""))
        .is_ok()
}

pub fn qualify(name: &str, model: &str) -> String {
    if name.is_empty() {
        model.into()
    } else {
        format!("{name}/{model}")
    }
}

pub fn check(name: &str, url: &str, keyed: bool) -> Result<()> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("use letters, digits, - and _ in a provider name".into());
    }
    host(url)?;
    if keyed {
        mcp::require_https(url, "provider credentials require HTTPS")?;
    }
    Ok(())
}

pub fn save(db: &mut Connection, name: &str, url: &str, value: Option<&str>) -> Result<()> {
    let host = host(url)?;
    if value.is_some() {
        crate::store::private(&crate::store::location()?)?;
    }
    let tx = db.immediate()?;
    let mut secret: Option<String> = tx
        .scalar::<Option<String>>("SELECT secret FROM _providers WHERE name=?", [name])
        .optional()?
        .flatten();
    if let Some(value) = value {
        let target = match secret {
            Some(target) => target,
            None => {
                let mut target = format!("{name}_key");
                let mut n = 1;
                while tx.scalar(
                    "SELECT EXISTS(SELECT 1 FROM _secrets WHERE name=?)",
                    [&target],
                )? {
                    n += 1;
                    target = format!("{name}_key_{n}");
                }
                target
            }
        };
        tx.execute(
            "INSERT INTO _secrets(name,value,hosts) VALUES(?1,?2,?3)
             ON CONFLICT(name) DO UPDATE SET value=excluded.value,
               hosts=CASE WHEN instr(','||replace(lower(hosts),' ','')||',',','||?3||',')>0 THEN hosts ELSE hosts||','||?3 END",
            [target.as_str(), value, &host],
        )?;
        secret = Some(target);
    }
    tx.execute(
        "INSERT OR REPLACE INTO _providers(name,url,secret) VALUES(?,?,?)",
        rusqlite::params![name, url, secret],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn remove(db: &mut Connection, name: &str, with_key: bool) -> Result<()> {
    let tx = db.immediate()?;
    let secret: Option<String> = tx
        .scalar("SELECT secret FROM _providers WHERE name=?", [name])
        .optional()?
        .ok_or_else(|| format!("unknown provider {name}"))?;
    let used: Option<String> = tx.scalar(
        "SELECT group_concat(k,', ') FROM _config WHERE k IN ('model','luna','search_model','team_model','team_models')
           AND instr(','||replace(v,' ',''),','||?||'/')>0",
        [name],
    )?;
    if let Some(used) = used {
        return Err(
            format!("provider {name} is in use by {used}. Choose another model first").into(),
        );
    }
    tx.execute("DELETE FROM _providers WHERE name=?", [name])?;
    if with_key {
        tx.execute(
            "DELETE FROM _secrets WHERE name=?1 AND NOT EXISTS(SELECT 1 FROM _providers WHERE secret=?1)
               AND NOT EXISTS(SELECT 1 FROM _mcp_servers WHERE instr(headers,'{{secret:'||?1||'}}')>0
                 OR EXISTS(SELECT 1 FROM json_each(env) WHERE value=?1))",
            [secret],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn host(url: &str) -> Result<String> {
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
    let (name, url, secret) = match words.as_slice() {
        [] | ["list"] => {
            return Output::Table.show(
                &crate::store::open()?,
                "SELECT name AS Provider,url AS URL,coalesce(secret,'') AS Secret FROM _providers ORDER BY name",
                [],
            );
        }
        ["remove", name] => {
            remove(&mut crate::store::open()?, name, false)?;
            println!("removed {name}");
            return Ok(());
        }
        ["add", name, "--url", url] => (*name, *url, None),
        ["add", name, "--url", url, "--secret", secret]
        | ["add", name, "--secret", secret, "--url", url] => (*name, *url, Some(*secret)),
        _ => return Err(USAGE.into()),
    };
    check(name, url, secret.is_some())?;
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
