use crate::store::Query;
use crate::{Result, local};
use rusqlite::{Connection, OptionalExtension};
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
    static TABLE: std::sync::LazyLock<std::collections::HashMap<&'static str, String>> =
        std::sync::LazyLock::new(|| {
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
        });
    TABLE.get(name).cloned()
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

fn page_text(html: &str) -> String {
    let lower = std::cell::LazyCell::new(|| html.to_ascii_lowercase());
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
            pos = html[start + 4..]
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
            if hidden.is_empty() && block(&name) {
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
        .map(|line| local::flat(line))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

const PUBLIC: &str = "use a public HTTP or HTTPS URL";

pub fn http_uri(url: &str, invalid: &str, rejected: &str) -> Result<Uri> {
    let uri: Uri = url.parse().map_err(|_| invalid.to_string())?;
    if !matches!(uri.scheme_str(), Some("https" | "http"))
        || uri.host().is_none_or(str::is_empty)
        || uri.authority().is_none_or(|a| a.as_str().contains('@'))
    {
        return Err(rejected.into());
    }
    Ok(uri)
}

fn resolved(host: &str, port: u16) -> Result<Option<SocketAddr>> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    Ok((host, port).to_socket_addrs()?.find(|a| public(a.ip())))
}

macro_rules! direct {
    () => {
        Config::builder()
            .tls_config(crate::tls::config()?)
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
    };
}

fn agent(address: SocketAddr, config: Config) -> ureq::Agent {
    ureq::Agent::with_parts(config, DefaultConnector::default(), Pinned(address))
}

pub fn pinned(uri: &Uri, seconds: u64) -> Result<ureq::Agent> {
    let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("https") {
            443
        } else {
            80
        });
    let address = resolved(uri.host().unwrap_or_default(), port)?.ok_or(
        "webhook host has no public address; set webhook_private 1 to allow private hosts",
    )?;
    Ok(agent(
        address,
        direct!()
            .timeout_global(Some(Duration::from_secs(seconds)))
            .build(),
    ))
}

fn has_scheme(s: &str) -> bool {
    s.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme.as_bytes()[0].is_ascii_alphabetic()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    })
}

fn target(url: &str) -> Result<(Uri, u16)> {
    if !has_scheme(url.trim()) {
        return Err("relative URL without a base".into());
    }
    let uri = http_uri(url.split('#').next().unwrap_or_default(), PUBLIC, PUBLIC)?;
    let port = if uri.scheme_str() == Some("https") {
        443
    } else {
        80
    };
    if uri.port_u16().is_some_and(|p| p != port) {
        return Err("use the default HTTP or HTTPS port".into());
    }
    Ok((uri, port))
}

fn normalize_path(path: &str) -> String {
    let trailing = path.ends_with('/')
        || path.ends_with("/.")
        || path.ends_with("/..")
        || path == "."
        || path == "..";
    let mut segs: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => (),
            ".." => {
                segs.pop();
            }
            s => segs.push(s),
        }
    }
    let mut out = String::from("/");
    out.push_str(&segs.join("/"));
    if trailing && !out.ends_with('/') {
        out.push('/');
    }
    out
}

fn join_url(base: &Uri, location: &str) -> String {
    let loc = location.trim();
    if has_scheme(loc) {
        return loc.to_string();
    }
    let scheme = base.scheme_str().unwrap_or("https");
    let authority = base.authority().map(|a| a.as_str()).unwrap_or_default();
    if loc.starts_with("//") {
        return format!("{scheme}:{loc}");
    }
    let loc = loc.split('#').next().unwrap_or_default();
    if loc.is_empty() {
        return base.to_string();
    }
    if loc.starts_with('?') {
        return format!("{scheme}://{authority}{}{loc}", base.path());
    }
    let (raw_path, query) = match loc.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (loc, None),
    };
    let merged = if raw_path.starts_with('/') {
        raw_path.to_string()
    } else {
        let base_path = base.path();
        let dir = match base_path.rfind('/') {
            Some(i) => &base_path[..=i],
            None => "/",
        };
        format!("{dir}{raw_path}")
    };
    let norm = normalize_path(&merged);
    match query {
        Some(q) => format!("{scheme}://{authority}{norm}?{q}"),
        None => format!("{scheme}://{authority}{norm}"),
    }
}

fn trimmed(mut word: &str) -> &str {
    while let Some(last) = word.chars().last()
        && (".,;:!?]}*_\"'".contains(last)
            || last == ')' && word.matches(')').count() > word.matches('(').count())
    {
        word = &word[..word.len() - last.len_utf8()];
    }
    word
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || "\"'<>`|\\".contains(c))
        .map(|word| {
            let start = ["https://", "http://"]
                .iter()
                .filter_map(|scheme| word.find(scheme))
                .min()
                .unwrap_or(0);
            trimmed(word[start..].trim_start_matches(['(', '[', '{', '*', '_']))
        })
        .filter(|word| !word.is_empty())
}

pub fn links(text: &str) -> Vec<&str> {
    words(text).filter(|word| word.contains("://")).collect()
}

fn address(uri: &Uri, host: &str) -> String {
    let path = uri.path();
    let path = path.strip_suffix('/').unwrap_or(path);
    let query = uri.query().map_or(String::new(), |q| format!("?{q}"));
    format!(
        "{}://{host}{path}{query}",
        uri.scheme_str().unwrap_or_default()
    )
}

fn mentions(text: &str, wanted: &str) -> bool {
    words(text).any(|word| {
        let word = word.split('#').next().unwrap_or_default();
        let full = if word.contains("://") {
            word.to_string()
        } else {
            format!("https://{word}")
        };
        http_uri(&full, PUBLIC, PUBLIC).is_ok_and(|uri| {
            let host = uri.host().unwrap_or_default().to_ascii_lowercase();
            address(&uri, &host) == wanted
        })
    })
}

pub fn known(db: &Connection, url: &str) -> Result<bool> {
    let (uri, _) = target(url)?;
    let host = uri.host().unwrap_or_default();
    let wanted = address(&uri, host);
    let rows = db.tuples::<(String, String, String)>(
        "SELECT session,kind,json_extract(body,'$') FROM _log
         WHERE kind IN ('user','clarification','links') AND instr(lower(body),?) ORDER BY id DESC",
        [host],
    )?;
    Ok(rows.iter().any(|(session, kind, text)| {
        !(kind == "user" && crate::team::delegated(session)) && mentions(text, &wanted)
    }))
}

pub fn unknown_address(db: &Connection, query: &str) -> Result<Option<String>> {
    static ADDRESS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)[a-z][a-z0-9+.-]*://\S+",
            r"|(?:\b(?:[0-9]{1,3}\.){3}[0-9]{1,3}\b|\[[0-9a-f.]*:[0-9a-f.]*:[0-9a-f:.]*\])(?:[:/?#]\S*)?",
            r"|((?:[\p{L}\p{N}_-]+\.)+\p{L}{2,})(?:[:/?#]\S*)?",
        ))
        .unwrap()
    });
    for found in ADDRESS.captures_iter(query) {
        let text = trimmed(&found[0]);
        let full = match found.get(1) {
            None if !has_scheme(text) => format!("https://{text}"),
            None => text.to_string(),
            Some(host) => {
                let host = host.as_str();
                let labels = host.strip_prefix("www.").unwrap_or(host).split('.').count();
                if labels < 3 && text.len() <= host.len() + 1 {
                    continue;
                }
                format!("https://{text}")
            }
        };
        if !known(db, &full).unwrap_or(false) {
            return Ok(Some(text.into()));
        }
    }
    Ok(None)
}

pub fn fetch(start: &str) -> Result<(String, String)> {
    let mut url = start.to_string();
    for _ in 0..5 {
        let (uri, port) = target(&url)?;
        let base = uri.clone();
        let address = resolved(uri.host().unwrap_or_default(), port)?
            .ok_or("source host has no public address")?;
        let agent = agent(
            address,
            direct!()
                .max_redirects_will_error(false)
                .timeout_connect(Some(Duration::from_secs(15)))
                .timeout_global(Some(Duration::from_secs(60)))
                .user_agent(concat!("walnut/", env!("CARGO_PKG_VERSION")))
                .build(),
        );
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
            url = join_url(&base, &location);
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
    let model = db
        .scalar::<Option<String>>(
            "SELECT nullif(v,'') FROM _config WHERE k='search_model'",
            [],
        )
        .optional()?
        .flatten()
        .map_or_else(|| crate::model::configured(db), Ok)?;
    if let Some(server) = model.strip_prefix("mcp:") {
        return Err(format!(
            "search_model names the MCP server {server}. The model calls its search tool in code: in Lua walnut.mcp('{server}', 'TOOL', {{...}}), in Python mcp('{server}', 'TOOL', {{...}}). Read the tool names and the arguments in _mcp_tools WHERE server='{server}'"
        ).into());
    }
    let (endpoint, name) = crate::provider::resolve(db, &model)?;
    let body: String = db.scalar("SELECT json_object('model',?1,'input',?2,'store',json('false'),
        'instructions','Search the web for relevant primary sources. Prefer official and original sources.',
        'tools',json_array(json_object('type','web_search')),'tool_choice',json_object('type','web_search'),
        'include',json_array('web_search_call.action.sources'),'reasoning',json_object('effort','low'),'max_tool_calls',3)",
        rusqlite::params![name, local::clip(query, 4000)])?;
    let started = Instant::now();
    let response = crate::model::post(&endpoint, "/responses", &body)?;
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
            Some(found) if !annotation || !title.is_empty() => found.1 = title,
            Some(_) => (),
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
