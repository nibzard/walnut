use crate::store::Query;
use crate::{Result, local};
use rusqlite::Connection;
use std::{
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    time::{Duration, Instant},
};
use ureq::{
    config::Config,
    http::Uri,
    unversioned::{
        resolver::{ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};

#[derive(Debug)]
struct Pinned(SocketAddr);

impl Resolver for Pinned {
    fn resolve(
        &self,
        _: &Uri,
        _: &Config,
        _: NextTimeout,
    ) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        let mut addrs = self.empty();
        addrs.push(self.0);
        Ok(addrs)
    }
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, d] = v4.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..32).contains(&b))
                || (a == 192 && b == 0 && c == 0 && !matches!(d, 9 | 10))
                || (a == 192 && b == 0 && c == 2)
                || (a == 192 && b == 168)
                || (a == 198 && (18..20).contains(&b))
                || (a == 198 && b == 51 && c == 100)
                || (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return public(IpAddr::V4(v4));
            }
            let s = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || s[0] & 0xff00 == 0xff00
                || s[0] & 0xfe00 == 0xfc00
                || s[0] & 0xffc0 == 0xfe80
                || (s[0] == 0x64 && s[1] == 0xff9b)
                || (s[0] == 0x100 && s[1] == 0 && s[2] == 0 && s[3] == 0)
                || (s[0] == 0x2001 && s[1] < 0x200)
                || (s[0] == 0x2001 && s[1] == 0xdb8)
                || s[0] == 0x2002)
        }
    }
}

struct Parts {
    scheme: String,
    authority: String,
    path: String,
}

fn split(url: &str) -> Result<Parts> {
    let url = url.split('#').next().unwrap_or_default();
    let uri: Uri = url.parse().map_err(|_| "use a public HTTP or HTTPS URL")?;
    Ok(Parts {
        scheme: uri.scheme_str().unwrap_or_default().to_ascii_lowercase(),
        authority: uri
            .authority()
            .map(|a| a.as_str().to_string())
            .unwrap_or_default(),
        path: uri.path().to_string(),
    })
}

fn dots(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let segments: Vec<&str> = path.split('/').collect();
    for (i, segment) in segments.iter().enumerate() {
        let last = i + 1 == segments.len();
        match *segment {
            "." => {
                if last {
                    out.push("")
                }
            }
            ".." => {
                if out.len() > 1 {
                    out.pop();
                }
                if last {
                    out.push("")
                }
            }
            s => out.push(s),
        }
    }
    out.join("/")
}

fn join(base: &str, location: &str) -> Result<String> {
    if location
        .split(['/', '?', '#'])
        .next()
        .is_some_and(|part| part.contains(':'))
    {
        return Ok(location.into());
    }
    let b = split(base)?;
    if let Some(rest) = location.strip_prefix("//") {
        return Ok(format!("{}://{rest}", b.scheme));
    }
    let origin = format!("{}://{}", b.scheme, b.authority);
    if location.starts_with('/') {
        return Ok(origin + &dots(location));
    }
    if location.is_empty() {
        return Ok(base.split('#').next().unwrap_or_default().into());
    }
    if location.starts_with('?') {
        return Ok(format!("{origin}{}{location}", b.path));
    }
    let dir = &b.path[..b.path.rfind('/').map_or(0, |i| i + 1)];
    let dir = if dir.is_empty() { "/" } else { dir };
    Ok(origin + &dots(&format!("{dir}{location}")))
}

fn content_type(header: Option<&str>) -> (String, Option<String>) {
    let header = header.unwrap_or_default();
    let mut params = header.split(';');
    let main = params
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let main = if main.matches('/').count() == 1 {
        main
    } else {
        "text/plain".into()
    };
    let charset = params.find_map(|p| {
        let (key, value) = p.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| value.trim().trim_matches('"').to_ascii_lowercase())
    });
    (main, charset)
}

fn entity(name: &str) -> Option<String> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return Some(
            char::from_u32(code)
                .filter(|c| *c != '\0')
                .unwrap_or('\u{fffd}')
                .to_string(),
        );
    }
    static TABLE: std::sync::OnceLock<std::collections::HashMap<&'static str, String>> =
        std::sync::OnceLock::new();
    TABLE
        .get_or_init(|| {
            include_str!("../data/entities.tsv")
                .lines()
                .filter_map(|line| {
                    let (name, codes) = line.split_once('\t')?;
                    let text = codes
                        .split(',')
                        .map(|c| u32::from_str_radix(c, 16).ok().and_then(char::from_u32))
                        .collect::<Option<String>>()?;
                    Some((name, text))
                })
                .collect()
        })
        .get(name)
        .cloned()
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let decoded = rest[1..]
            .bytes()
            .take(33)
            .position(|b| b == b';')
            .and_then(|n| entity(&rest[1..=n]).map(|s| (s, n + 2)));
        match decoded {
            Some((s, used)) => {
                out.push_str(&s);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn tag_end(html: &str, from: usize) -> Option<usize> {
    let mut quote = None;
    for (i, c) in html[from..].char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => (),
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(from + i),
            _ => (),
        }
    }
    None
}

fn block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "nav"
            | "aside"
            | "main"
            | "li"
            | "ul"
            | "ol"
            | "dl"
            | "dt"
            | "dd"
            | "tr"
            | "table"
            | "blockquote"
            | "pre"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "br"
    )
}

pub fn page_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut parts = String::new();
    let mut hidden: Vec<String> = Vec::new();
    let mut pos = 0;
    let text = |parts: &mut String, hidden: &Vec<String>, chunk: &str| {
        if hidden.is_empty() {
            parts.push_str(&unescape(chunk));
        }
    };
    let close = |parts: &mut String, hidden: &mut Vec<String>, name: &str| {
        hidden.retain(|h| h != name);
        if block(name) {
            parts.push('\n');
        } else if matches!(name, "td" | "th") {
            parts.push(' ');
        }
    };
    while pos < html.len() {
        let Some(offset) = html[pos..].find('<') else {
            text(&mut parts, &hidden, &html[pos..]);
            break;
        };
        let start = pos + offset;
        text(&mut parts, &hidden, &html[pos..start]);
        let after = &html[start + 1..];
        if after.starts_with("!--") {
            pos = lower[start + 4..]
                .find("-->")
                .map_or(html.len(), |e| start + 4 + e + 3);
        } else if after.starts_with(['!', '?']) {
            pos = html[start..]
                .find('>')
                .map_or(html.len(), |e| start + e + 1);
        } else {
            let tag = after.strip_prefix('/').unwrap_or(after);
            if !tag.starts_with(|c: char| c.is_ascii_alphabetic()) {
                text(&mut parts, &hidden, "<");
                pos = start + 1;
                continue;
            }
            let Some(end) = tag_end(html, start) else {
                break;
            };
            let name = tag
                .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            pos = end + 1;
            if after.starts_with('/') {
                close(&mut parts, &mut hidden, &name);
                continue;
            }
            if matches!(name.as_str(), "script" | "style" | "noscript") {
                hidden.push(name.clone());
            }
            if hidden.is_empty() && (block(&name) || name == "br") {
                parts.push('\n');
            }
            if html[..end].ends_with('/') {
                close(&mut parts, &mut hidden, &name);
            } else if matches!(name.as_str(), "script" | "style") {
                let marker = format!("</{name}");
                pos = lower[pos..].find(&marker).map_or(html.len(), |e| pos + e);
            }
        }
    }
    local::lines(&parts)
        .iter()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn pinned(uri: &Uri, seconds: u64) -> Result<ureq::Agent> {
    let host = uri
        .host()
        .unwrap_or_default()
        .trim_start_matches('[')
        .trim_end_matches(']');
    let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("https") {
            443
        } else {
            80
        });
    let address = (host, port)
        .to_socket_addrs()?
        .find(|a| public(a.ip()))
        .ok_or(
            "webhook host has no public address; set webhook_private 1 to allow private hosts",
        )?;
    let config = Config::builder()
        .tls_config(crate::tls::config()?)
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build();
    Ok(ureq::Agent::with_parts(
        config,
        DefaultConnector::default(),
        Pinned(address),
    ))
}

pub fn fetch(start: &str) -> Result<(String, String)> {
    let mut url = start.to_string();
    for _ in 0..5 {
        let parts = split(&url)?;
        let uri: Uri = url.split('#').next().unwrap_or_default().parse()?;
        let authority = uri.authority().ok_or("use a public HTTP or HTTPS URL")?;
        let host = authority
            .host()
            .trim_start_matches('[')
            .trim_end_matches(']');
        if !matches!(parts.scheme.as_str(), "https" | "http")
            || host.is_empty()
            || authority.as_str().contains('@')
        {
            return Err("use a public HTTP or HTTPS URL".into());
        }
        let tls = parts.scheme == "https";
        let port = if tls { 443 } else { 80 };
        if authority.port_u16().is_some_and(|p| p != port) {
            return Err("use the default HTTP or HTTPS port".into());
        }
        let address = (host, port)
            .to_socket_addrs()?
            .find(|a| public(a.ip()))
            .ok_or("source host has no public address")?;
        let config = Config::builder()
            .tls_config(crate::tls::config()?)
            .proxy(None)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent("walnut/0.1")
            .build();
        let agent = ureq::Agent::with_parts(config, DefaultConnector::default(), Pinned(address));
        let mut response = agent.get(uri).call()?;
        let status = response.status().as_u16();
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        if matches!(status, 301 | 302 | 303 | 307 | 308)
            && let Some(location) = location
        {
            url = join(&url, &location)?;
            continue;
        }
        if status != 200 {
            return Err(format!("source returned HTTP {status}").into());
        }
        let (kind, charset) = content_type(
            response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
        );
        if !(kind.starts_with("text/") || kind == "application/json") {
            return Err(format!("unsupported source format {kind}").into());
        }
        let raw = match response
            .body_mut()
            .with_config()
            .limit(2_000_000)
            .read_to_vec()
        {
            Err(ureq::Error::BodyExceedsLimit(_)) => return Err("source exceeds 2 MB".into()),
            other => other?,
        };
        let label = charset.unwrap_or_else(|| "utf-8".into());
        let encoding = encoding_rs::Encoding::for_label(label.as_bytes())
            .ok_or_else(|| format!("unknown encoding: {label}"))?;
        let text = encoding.decode_without_bom_handling(&raw).0.into_owned();
        let text = if kind == "text/html" {
            page_text(&text)
        } else {
            text
        };
        return Ok((url, text));
    }
    Err("source exceeded the redirect limit".into())
}

pub fn search(db: &Connection, query: &str) -> Result<(String, String, String, f64)> {
    let model = crate::model::configured(db)?;
    let body: String = db.scalar("SELECT json_object('model',?1,'input',?2,'store',json('false'),
        'instructions','Search the web for relevant primary sources. Prefer official and original sources.',
        'tools',json_array(json_object('type','web_search')),'tool_choice',json_object('type','web_search'),
        'include',json_array('web_search_call.action.sources'),'reasoning',json_object('effort','low'),'max_tool_calls',3)",
        rusqlite::params![model, local::clip(query, 4000)])?;
    let started = Instant::now();
    let response = crate::model::post("/responses", &body)?;
    let elapsed = started.elapsed().as_secs_f64();
    let rows = db
        .tuples::<(String, String, bool)>("SELECT url,title,ann FROM (
            SELECT o.key k1,0 part,s.key k2,0 k3,s.value->>'url' url,coalesce(s.value->>'title','') title,0 ann
            FROM json_each(?1,'$.output') o,json_each(o.value,'$.action.sources') s
            UNION ALL
            SELECT o.key,1,c.key,a.key,a.value->>'url',coalesce(a.value->>'title',''),1
            FROM json_each(?1,'$.output') o,json_each(o.value,'$.content') c,json_each(c.value,'$.annotations') a)
            WHERE coalesce(url,'')!='' ORDER BY k1,part,k2,k3",[&response])?;
    let mut sources: Vec<(String, String)> = Vec::new();
    for (url, title, annotation) in rows {
        match sources.iter_mut().find(|(u, _)| *u == url) {
            Some(found) if annotation => {
                if !title.is_empty() {
                    found.1 = title
                }
            }
            Some(found) => found.1 = title,
            None => sources.push((url, title)),
        }
    }
    let items: Vec<String> = sources
        .iter()
        .take(12)
        .map(|(u, t)| format!("[{}, {}]", local::encode(u, false), local::encode(t, false)))
        .collect();
    Ok((format!("[{}]", items.join(", ")), response, model, elapsed))
}
