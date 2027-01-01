use crate::{Result, store::Query};
use rusqlite::OptionalExtension;
use rustix::{
    fs::{self, AtFlags, CWD, FileType, Mode, OFlags, RawMode},
    io::Errno,
};
use std::os::unix::process::CommandExt;
use std::{
    collections::BTreeSet,
    fmt,
    fs::File,
    io::{Read, Write},
    os::{
        fd::OwnedFd,
        unix::{fs::FileExt, process::ExitStatusExt},
    },
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct Denied(pub String);

impl fmt::Display for Denied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Denied {}

pub const PHONE: bool = cfg!(any(target_os = "ios", feature = "pulley"));

pub fn denied<T>(text: &str) -> Result<T> {
    Err(Box::new(Denied(text.into())))
}

pub type Approve = fn(&str) -> bool;
pub type Pick = fn(&str, &[&str]) -> Option<usize>;

pub static PROMPT: Mutex<()> = Mutex::new(());

#[derive(Default)]
pub struct Access {
    pub permissions: BTreeSet<String>,
    pub approve: Option<Approve>,
    pub pick: Option<Pick>,
    pub ask_local: bool,
    pub declined: bool,
    pub escalated: Option<i64>,
    pub chat: Option<(i64, bool)>,
    pub children: BTreeSet<i64>,
}

static ACCESS: Mutex<Option<Access>> = Mutex::new(None);

pub fn with<T>(f: impl FnOnce(&mut Access) -> T) -> T {
    let mut guard = crate::store::lock(&ACCESS);
    f(guard.get_or_insert_with(Access::default))
}

pub fn configure(permissions: &[String], approve: Option<Approve>) {
    with(|a| {
        a.permissions = permissions.iter().cloned().collect();
        a.ask_local = approve.is_some() && !a.permissions.contains("local");
        a.approve = approve;
        a.pick = None;
        a.declined = false;
        a.escalated = None;
        a.chat = None;
        a.children.clear();
    })
}

pub fn root() -> Result<(String, i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let cwd = std::env::current_dir()?;
    let info = std::fs::metadata(".")?;
    Ok((
        cwd.into_os_string()
            .into_string()
            .map_err(|_| "invalid local folder")?,
        info.dev() as i64,
        info.ino() as i64,
    ))
}

pub fn begin(session: &str, turn: i64) {
    if crate::team::delegated(session) {
        return;
    }
    with(|a| {
        a.declined = false;
        a.chat = (a.permissions.contains("local") || a.ask_local).then_some((turn, a.ask_local));
    })
}

pub fn resume(db: &mut rusqlite::Connection, session: &str, turn: i64, owner: &str) -> Result<()> {
    if crate::team::delegated(session)
        || session.starts_with("scheduled-")
        || with(|a| a.chat.is_some_and(|(t, _)| t == turn))
    {
        return Ok(());
    }
    let previous = db
        .tuple::<(String, i64, i64, bool)>(
            "SELECT path,device,inode,interactive FROM _turn_roots WHERE turn=?",
            [turn],
        )
        .optional()?;
    let logged: bool = db.scalar("SELECT EXISTS(SELECT 1 FROM json_each((SELECT body FROM _log WHERE turn=? AND kind='permissions' ORDER BY id DESC LIMIT 1)) WHERE value='local')",[turn])?;
    let (read, ask, approve) = with(|a| (a.permissions.contains("local"), a.ask_local, a.approve));
    let Some((path, device, inode, interactive)) = previous else {
        if logged {
            eprintln!("{session} · local access disabled because the original folder is unknown");
        }
        return Ok(());
    };
    if !logged && !interactive && !read {
        return Ok(());
    }
    if root().ok().as_ref() != Some(&(path.clone(), device, inode)) {
        eprintln!(
            "{session} · local access disabled. Resume in the original folder {path:?} or start a new turn."
        );
        return Ok(());
    }
    if read || ask && interactive {
        begin(session, turn);
        if read && !logged {
            let tx = crate::runtime::owned(db, session, owner)?;
            crate::runtime::log(&tx, session, turn, "permissions", "[\"local\"]")?;
            tx.commit()?;
        }
    } else if logged && ask {
        if approve.is_some_and(|f| f(&format!("Resume with read-only access to {path:?}?"))) {
            if !with(|a| a.permissions.contains("yolo")) {
                read_only();
            }
            begin(session, turn);
            with(|a| a.escalated = a.permissions.contains("yolo").then_some(turn));
            let tx = crate::runtime::owned(db, session, owner)?;
            escalate(&tx, session, turn)?;
            tx.commit()?;
        }
    } else if logged {
        eprintln!(
            "{session} · local access disabled. Resume this session with --allow-local in the original folder."
        );
    }
    Ok(())
}

pub fn adopt(turn: i64) {
    with(|a| {
        a.children.insert(turn);
    })
}

pub fn grants(db: &rusqlite::Connection, session: &str, turn: i64) -> Result<BTreeSet<String>> {
    let mut grants: BTreeSet<String> = db
        .column(
            "SELECT value FROM json_each((SELECT body FROM _log WHERE session=? AND turn=? AND kind='permissions' ORDER BY id DESC LIMIT 1))",
            rusqlite::params![session, turn],
        )?
        .into_iter()
        .collect();
    with(|a| {
        if a.escalated == Some(turn) {
            grants.extend(["local".into(), "yolo".into()]);
        }
        let owned = match a.chat {
            Some((t, ask)) if t == turn => Some(ask),
            _ => a.children.contains(&turn).then_some(false),
        };
        let automatic =
            owned.is_some() && grants.contains("yolo") && a.permissions.contains("yolo");
        if owned.is_some() && !a.children.contains(&turn) {
            for key in ["local", "repository", "review"] {
                if !a.permissions.contains(key) {
                    grants.remove(key);
                }
            }
        }
        if owned.is_none() {
            for key in ["local", "repository", "review", "ask"] {
                grants.remove(key);
            }
        }
        if automatic {
            grants.insert("destructive".into());
        } else {
            grants.remove("yolo");
        }
        if owned == Some(true) {
            grants.insert("ask".into());
        }
    });
    Ok(grants)
}

pub enum Choice {
    Allow,
    ReadOnly,
    Deny,
}

pub fn yolo() {
    with(|a| {
        a.permissions.remove("review");
        a.permissions.extend(["local".into(), "yolo".into()]);
        a.ask_local = false;
        a.declined = false;
        if let Some((turn, ask)) = &mut a.chat {
            *ask = false;
            a.escalated = Some(*turn);
        }
    });
}

pub fn escalate(tx: &rusqlite::Connection, session: &str, turn: i64) -> Result<()> {
    if with(|a| {
        a.escalated
            .take_if(|t| *t == turn && a.permissions.contains("yolo"))
    })
    .is_none()
    {
        return Ok(());
    }
    let body: String = tx.query_row(
        "SELECT json_group_array(value) FROM (
           SELECT value FROM json_each((SELECT body FROM _log WHERE session=? AND turn=? AND kind='permissions' ORDER BY id DESC LIMIT 1))
           UNION SELECT 'local' UNION SELECT 'yolo')",
        rusqlite::params![session, turn],
        |row| row.get(0),
    )?;
    crate::runtime::log(tx, session, turn, "permissions", &body)?;
    Ok(())
}

pub fn read_only() {
    with(|a| {
        a.permissions.remove("yolo");
        a.permissions.insert("local".into());
        a.ask_local = false;
        a.declined = false;
        if let Some((_, ask)) = &mut a.chat {
            *ask = false;
        }
    });
}

pub fn allow_reads() -> bool {
    let (has, ask) = with(|a| (a.permissions.contains("local"), a.ask_local && !a.declined));
    if has || !ask {
        return has;
    }
    match crate::chat::local_prompt(None) {
        Choice::ReadOnly => read_only(),
        Choice::Allow => with(|a| {
            a.permissions.insert("local".into());
        }),
        Choice::Deny => {
            with(|a| a.declined = true);
            return false;
        }
    }
    true
}

pub fn repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c)
            }
            c if (' '..='~').contains(&c) => out.push(c),
            c if (c as u32) < 0x100 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c if (c as u32) < 0x10000 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push_str(&format!("\\U{:08x}", c as u32)),
        }
    }
    out.push(quote);
    out
}

pub fn dumps(json: &str, ascii: bool, repr_mode: bool) -> Result<String> {
    let mut out = String::with_capacity(json.len() + json.len() / 8);
    let mut chars = json.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut raw = String::from('"');
                let mut escaped = false;
                for d in chars.by_ref() {
                    raw.push(d);
                    if escaped {
                        escaped = false
                    } else if d == '\\' {
                        escaped = true
                    } else if d == '"' {
                        break;
                    }
                }
                let text: String = deser_json::from_str(&raw)?;
                out.push_str(&if repr_mode {
                    repr(&text)
                } else {
                    encode(&text, ascii)
                });
            }
            ',' => out.push_str(", "),
            ':' => out.push_str(": "),
            c if c.is_whitespace() => (),
            c if c.is_ascii_alphabetic() && repr_mode => {
                let mut word = String::from(c);
                while let Some(d) = chars.peek().filter(|d| d.is_ascii_alphabetic()) {
                    word.push(*d);
                    chars.next();
                }
                out.push_str(match word.as_str() {
                    "null" => "None",
                    "true" => "True",
                    "false" => "False",
                    other => other,
                });
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

pub fn json_value(v: rusqlite::types::ValueRef<'_>, ascii: bool) -> String {
    use rusqlite::types::ValueRef;
    match v {
        ValueRef::Integer(n) => n.to_string(),
        ValueRef::Real(f) if f.is_finite() && f.fract() == 0.0 => format!("{f:.1}"),
        ValueRef::Real(f) => f.to_string(),
        ValueRef::Text(t) => encode(&String::from_utf8_lossy(t), ascii),
        _ => "null".into(),
    }
}

pub fn py(text: &str) -> String {
    encode(text, true)
}

pub fn encode(text: &str, ascii: bool) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            '\u{20}'.. if !ascii => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
    out
}

pub fn json_len(text: &str) -> usize {
    2 + text
        .chars()
        .map(|c| match c {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            '\0'..='\u{1f}' => 6,
            _ => 1,
        })
        .sum::<usize>()
}

fn parts(path: &str) -> Result<Vec<&str>> {
    let parts: Vec<_> = path
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if path.starts_with('/') || parts.iter().any(|p| p.starts_with('.')) {
        return Err("use a relative path without hidden names or parent traversal".into());
    }
    Ok(parts)
}

fn safe_read() -> OFlags {
    OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC
}

fn open_parts(parts: &[&str]) -> Result<OwnedFd> {
    open_from(".", parts)
}

fn open_from(root: &str, parts: &[&str]) -> Result<OwnedFd> {
    let mut fd = fs::openat(
        CWD,
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(std::io::Error::from)?;
    for (index, part) in parts.iter().enumerate() {
        let flags = if index + 1 < parts.len() {
            safe_read() | OFlags::DIRECTORY
        } else {
            safe_read()
        };
        fd = fs::openat(&fd, *part, flags, Mode::empty()).map_err(std::io::Error::from)?;
    }
    Ok(fd)
}

fn kind(mode: RawMode) -> FileType {
    FileType::from_raw_mode(mode)
}

fn read_upto(file: &File, offset: u64, size: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    read_into(file, offset, size, &mut data)?;
    Ok(data)
}

fn visible(fd: &OwnedFd) -> Result<Vec<(String, FileType)>> {
    let mut names = Vec::new();
    for entry in fs::Dir::read_from(fd).map_err(std::io::Error::from)? {
        let entry = entry.map_err(std::io::Error::from)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with('.') {
            names.push((name, entry.file_type()));
        }
    }
    names.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(names)
}

fn fit_page(text: &str, offset: u64, limit: usize, more: bool) -> Result<String> {
    let ends: Vec<usize> = text.char_indices().map(|(i, c)| i + c.len_utf8()).collect();
    let page = |size: usize| {
        if !more && size == ends.len() {
            return text.to_string();
        }
        let part = &text[..if size == 0 { 0 } else { ends[size - 1] }];
        format!("Next byte offset {}\n{part}", offset + part.len() as u64)
    };
    let (mut low, mut high) = (0, ends.len());
    if json_len(&page(high)) <= limit {
        return Ok(page(high));
    }
    while low < high {
        let mid = (low + high).div_ceil(2);
        if json_len(&page(mid)) <= limit {
            low = mid
        } else {
            high = mid - 1
        }
    }
    if low == 0 {
        return Err("increase max_chars or request fewer files".into());
    }
    Ok(page(low))
}

pub fn read_bytes(path: &str, offset: i64, size: Option<i64>, limit: usize) -> Result<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let cap = (limit.saturating_sub(6) / 4 * 3).min(6000);
    if offset < 0 || cap == 0 || size.is_some_and(|n| n < 1 || n > cap as i64) {
        return Err(format!("use a nonnegative byte offset and a size from 1 to {cap}").into());
    }
    let fd = open_parts(&parts(path)?)?;
    if kind(fs::fstat(&fd).map_err(std::io::Error::from)?.st_mode) != FileType::RegularFile {
        return Err("expected a regular file".into());
    }
    let data = read_upto(
        &File::from(fd),
        offset as u64,
        size.map_or(cap + 1, |n| n as usize),
    )?;
    if data.len() > cap {
        return Err(
            format!("use read(path, offset, size) with at most {cap} bytes per call").into(),
        );
    }
    Ok(format!("bytes:{}", STANDARD.encode(data)))
}

pub fn read_local(path: &str, offset: i64, limit: usize, requested: Option<i64>) -> Result<String> {
    if offset < 0 {
        return Err("use a non-negative offset within the file".into());
    }
    let requested = requested.unwrap_or(i64::MAX);
    if requested <= 0 {
        return Err("use a positive limit".into());
    }
    let fd = open_parts(&parts(path)?)?;
    let info = fs::fstat(&fd).map_err(std::io::Error::from)?;
    match kind(info.st_mode) {
        FileType::Directory => {
            let names = visible(&fd)?;
            let page: Vec<_> = names
                .iter()
                .skip(offset as usize)
                .take(requested.min(100) as usize)
                .map(|(n, _)| py(n))
                .collect();
            Ok(format!(
                "{{\"total\": {}, \"entries\": [{}]}}",
                names.len(),
                page.join(", ")
            ))
        }
        FileType::RegularFile => {
            let size = requested.min(6000) as usize;
            let data = read_upto(&File::from(fd), offset as u64, size + 1)?;
            if data.contains(&0) {
                return Err("use a UTF-8 text file".into());
            }
            if data.len() > size {
                let mut end = size;
                while end > size.saturating_sub(4) && data[end] & 0xC0 == 0x80 {
                    end -= 1;
                }
                if end == 0 {
                    return Err(
                        "increase limit to fit a complete UTF-8 character or check the byte offset"
                            .into(),
                    );
                }
                return fit_page(
                    std::str::from_utf8(&data[..end])?,
                    offset as u64,
                    limit,
                    true,
                );
            }
            fit_page(std::str::from_utf8(&data)?, offset as u64, limit, false)
        }
        _ => Err("only directories and regular files are supported".into()),
    }
}

pub fn lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if matches!(
            c,
            '\n' | '\r'
                | '\u{b}'
                | '\u{c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        ) {
            out.push(&text[start..i]);
            start = i + c.len_utf8();
            if c == '\r' && chars.peek().is_some_and(|(_, n)| *n == '\n') {
                chars.next();
                start += 1;
            }
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

pub fn clip(text: &str, size: usize) -> &str {
    text.char_indices()
        .nth(size)
        .map_or(text, |(i, _)| &text[..i])
}

pub fn flat(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

enum Hit {
    Name(String),
    Line(String, usize, String),
}

impl Hit {
    fn json(&self, ascii: bool) -> String {
        match self {
            Hit::Name(p) => format!("[{}]", encode(p, ascii)),
            Hit::Line(p, n, l) => format!("[{}, {n}, {}]", encode(p, ascii), encode(l, ascii)),
        }
    }
}

fn contains_icase(line: &str, term: &str, ascii_term: bool) -> bool {
    if ascii_term && line.is_ascii() {
        return term.is_empty()
            || line
                .as_bytes()
                .windows(term.len())
                .any(|w| w.eq_ignore_ascii_case(term.as_bytes()));
    }
    line.to_lowercase().contains(term)
}

fn read_into(file: &File, offset: u64, size: usize, buf: &mut Vec<u8>) -> Result<()> {
    buf.resize(size, 0);
    let mut filled = 0;
    while filled < size {
        let n = file.read_at(&mut buf[filled..], offset + filled as u64)?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    buf.truncate(filled);
    Ok(())
}

enum Matcher {
    Literal { term: String, ascii: bool },
    Pattern(regex::Regex),
}

impl Matcher {
    fn matches(&self, text: &str) -> bool {
        match self {
            Self::Literal { term, ascii } => contains_icase(text, term, *ascii),
            Self::Pattern(pattern) => pattern.is_match(text),
        }
    }
}

struct Search<'a> {
    matcher: Matcher,
    base: Vec<&'a str>,
    hits: Vec<Hit>,
    buf: Vec<u8>,
    names: Option<Vec<String>>,
    scanned: usize,
    skipped: usize,
    deadline: Instant,
}

impl Search<'_> {
    fn over(&self) -> bool {
        self.hits.len() >= 30 || Instant::now() > self.deadline
    }

    fn scan_at(&mut self, dir: &OwnedFd, name: &str, relative: &str, size: usize) -> Result<()> {
        let fd = fs::openat(dir, name, safe_read(), Mode::empty()).map_err(std::io::Error::from)?;
        if kind(fs::fstat(&fd).map_err(std::io::Error::from)?.st_mode) != FileType::RegularFile {
            return Err("not a regular file".into());
        }
        let cap = size.saturating_add(1).min(512_001);
        read_into(&File::from(fd), 0, cap, &mut self.buf)?;
        if self.buf.len() > 512_000 || self.buf.contains(&0) {
            self.skipped += 1;
            return Ok(());
        }
        let text = std::str::from_utf8(&self.buf)?;
        for (number, line) in lines(text).iter().enumerate() {
            if self.matcher.matches(line) {
                self.hits.push(Hit::Line(
                    relative.into(),
                    number + 1,
                    clip(line, 180).into(),
                ));
                if self.hits.len() >= 30 {
                    break;
                }
            }
        }
        Ok(())
    }

    fn walk(&mut self, fd: &OwnedFd, folder: &mut Vec<String>) -> Result<bool> {
        if self.over() {
            return Ok(true);
        }
        let (mut dirs, mut files) = (Vec::new(), Vec::new());
        for (name, ty) in visible(fd).unwrap_or_default() {
            let is_dir = match ty {
                FileType::Directory => true,
                FileType::Symlink | FileType::Unknown => {
                    fs::statat(fd, name.as_str(), AtFlags::empty())
                        .is_ok_and(|s| kind(s.st_mode) == FileType::Directory)
                }
                _ => false,
            };
            if is_dir {
                if name != "node_modules" && name != "__pycache__" {
                    dirs.push(name)
                }
            } else {
                files.push(name)
            }
        }
        let make_path = |base: &[&str], folder: &[String], name: &str| {
            let names: Vec<&str> = folder.iter().map(String::as_str).collect();
            [base, &names, &[name]].concat().join("/")
        };
        for name in &dirs {
            if self.matcher.matches(name) && self.hits.len() < 30 {
                self.hits
                    .push(Hit::Name(make_path(&self.base, folder, name) + "/"));
            }
        }
        for name in &files {
            if self.over() || self.scanned >= 2000 {
                return Ok(true);
            }
            self.scanned += 1;
            let relative = make_path(&self.base, folder, name);
            if let Some(names) = &mut self.names
                && names.len() < 8
                && names.iter().map(String::len).sum::<usize>() < 400
            {
                names.push(relative.clone());
            }
            if self.matcher.matches(name) {
                self.hits.push(Hit::Name(relative.clone()));
            }
            let regular = fs::statat(fd, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)
                .ok()
                .and_then(|s| {
                    (kind(s.st_mode) == FileType::RegularFile && s.st_size <= 512_000)
                        .then_some(s.st_size.max(0) as usize)
                });
            match regular {
                Some(size) => {
                    if self.scan_at(fd, name, &relative, size).is_err() {
                        self.skipped += 1
                    }
                }
                None => self.skipped += 1,
            }
        }
        for name in dirs {
            let flags = safe_read() | OFlags::DIRECTORY;
            let Ok(child) = fs::openat(fd, name.as_str(), flags, Mode::empty()) else {
                continue;
            };
            folder.push(name);
            let stop = self.walk(&child, folder)?;
            folder.pop();
            if stop {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn report(search: &Search, limited: bool) -> String {
    let matches: Vec<_> = search.hits.iter().map(|h| h.json(false)).collect();
    let scanned = match &search.names {
        Some(names) if search.hits.is_empty() => {
            let names: Vec<_> = names.iter().map(|name| encode(name, false)).collect();
            format!(
                ", \"scanned\": {}, \"files\": [{}]",
                search.scanned,
                names.join(", ")
            )
        }
        _ => String::new(),
    };
    format!(
        "{{\"matches\": [{}], \"skipped\": {}, \"limited\": {limited}{scanned}}}",
        matches.join(", "),
        search.skipped
    )
}

pub fn search_local(
    query: Option<&str>,
    pattern: Option<&str>,
    path: &str,
    context: i64,
    limit: usize,
) -> Result<String> {
    let matcher = match (query, pattern) {
        (Some(query), None) if query.trim().is_empty() => {
            return Err("give a literal search term".into());
        }
        (Some(query), None) => {
            let term = query.to_lowercase();
            Matcher::Literal {
                ascii: term.is_ascii(),
                term,
            }
        }
        (None, Some(pattern)) if pattern.trim().is_empty() => {
            return Err("give a nonempty search pattern".into());
        }
        (None, Some(pattern)) => Matcher::Pattern(
            regex::RegexBuilder::new(pattern)
                .case_insensitive(true)
                .size_limit(1 << 20)
                .build()?,
        ),
        _ => {
            return Err(
                "give either query for literal text or pattern for a regular expression".into(),
            );
        }
    };
    if !(0..=5).contains(&context) {
        return Err("use zero to five lines of context".into());
    }
    let mut search = Search {
        matcher,
        base: parts(path)?,
        hits: Vec::new(),
        buf: Vec::new(),
        names: None,
        scanned: 0,
        skipped: 0,
        deadline: Instant::now() + Duration::from_secs(3),
    };
    let root = open_parts(&search.base)?;
    let info = fs::fstat(&root).map_err(std::io::Error::from)?;
    let limited = match kind(info.st_mode) {
        FileType::RegularFile => {
            if info.st_size > 512_000 {
                return Err("use read_local for files over 512000 bytes".into());
            }
            let cap = (info.st_size.max(0) as usize)
                .saturating_add(1)
                .min(512_001);
            let data = read_upto(&File::from(root), 0, cap)?;
            if data.contains(&0) {
                return Err("use a UTF-8 text file".into());
            }
            let text = std::str::from_utf8(&data)?;
            let lines = lines(text);
            let context = context as usize;
            let mut limited = false;
            'outer: for (index, line) in lines.iter().enumerate() {
                if search.matcher.matches(line) {
                    let last = match search.hits.last() {
                        Some(Hit::Line(_, n, _)) => *n,
                        _ => 0,
                    };
                    let start = index.saturating_sub(context).max(last);
                    for (n, line) in lines
                        .iter()
                        .enumerate()
                        .take((index + context + 1).min(lines.len()))
                        .skip(start)
                    {
                        search
                            .hits
                            .push(Hit::Line(path.into(), n + 1, clip(line, 180).into()));
                        if search.hits.len() == 30 {
                            limited = true;
                            break 'outer;
                        }
                    }
                }
            }
            limited
        }
        FileType::Directory if context == 0 => {
            search.names = Some(Vec::new());
            let stopped = search.walk(&root, &mut Vec::new())?;
            stopped || search.hits.len() >= 30
        }
        _ => return Err("use a file for context or a directory for recursive search".into()),
    };
    let mut result = report(&search, limited);
    while !search.hits.is_empty() && json_len(&result) > limit {
        search.hits.pop();
        result = report(&search, true);
    }
    Ok(result)
}

fn current(parent: &OwnedFd, name: &str) -> Result<(Option<String>, u32)> {
    let fd = match fs::openat(parent, name, safe_read(), Mode::empty()) {
        Err(Errno::NOENT) => return Ok((None, 0o600)),
        other => other.map_err(std::io::Error::from)?,
    };
    let info = fs::fstat(&fd).map_err(std::io::Error::from)?;
    if kind(info.st_mode) != FileType::RegularFile || info.st_size > 1_000_000 || info.st_nlink != 1
    {
        return Err("edit a single regular text file up to 1 MB".into());
    }
    let mut data = Vec::new();
    File::from(fd).take(1_000_001).read_to_end(&mut data)?;
    if data.contains(&0) || data.len() > 1_000_000 {
        return Err("not a supported text file".into());
    }
    Ok((Some(String::from_utf8(data)?), info.st_mode as u32 & 0o777))
}

struct Edit {
    root: String,
    file: String,
    parent: OwnedFd,
    mode: u32,
    before: Option<String>,
    after: String,
}

fn record(db: &mut rusqlite::Connection, turn: i64, edits: &[Edit]) -> Result<Vec<i64>> {
    let tx = db.immediate()?;
    let mut ids = Vec::new();
    for edit in edits {
        tx.execute(
            "INSERT INTO _local_edits(turn,root,file,before,after_sha256) VALUES(?,?,?,?,?)",
            rusqlite::params![
                turn,
                edit.root,
                edit.file,
                edit.before,
                crate::sha256(edit.after.as_bytes())
            ],
        )?;
        let id = tx.last_insert_rowid();
        crate::undo::record(&tx, turn, &inverse(id))?;
        ids.push(id);
    }
    tx.commit()?;
    Ok(ids)
}

fn inverse(id: i64) -> String {
    format!("DELETE FROM \"_local_edits\" WHERE id = {id}")
}

fn forget_edit(db: &mut rusqlite::Connection, id: i64) -> Result<()> {
    let tx = db.immediate()?;
    tx.execute("DELETE FROM _undo WHERE sql=?", [inverse(id)])?;
    tx.execute(&inverse(id), [])?;
    tx.commit()?;
    Ok(())
}

pub fn revert(db: &rusqlite::Connection, id: i64) -> Result<()> {
    let (root, file, before, after) = db.tuple::<(String, String, Option<String>, String)>(
        "SELECT root,file,before,after_sha256 FROM _local_edits WHERE id=?",
        [id],
    )?;
    (|| -> Result<()> {
        let all = parts(&file)?;
        let (name, folders) = all.split_last().ok_or("missing file name")?;
        let parent = open_from(&root, folders)?;
        let (now, mode) = current(&parent, name)?;
        if now.as_ref().map(|text| crate::sha256(text.as_bytes())) != Some(after) {
            return if now == before {
                Ok(())
            } else {
                Err("the file changed after the edit".into())
            };
        }
        match &before {
            Some(text) => {
                let token: String = db.scalar("SELECT lower(hex(randomblob(12)))", [])?;
                replace(&parent, name, &token, &now, text, mode)
            }
            None => fs::unlinkat(&parent, *name, AtFlags::empty())
                .map_err(|e| std::io::Error::from(e).into()),
        }
    })()
    .map_err(|e| format!("{root}/{file}: {e}").into())
}

fn replace(
    parent: &OwnedFd,
    name: &str,
    token: &str,
    before: &Option<String>,
    after: &str,
    mode: u32,
) -> Result<()> {
    let tmp = format!(".walnut-{token}");
    let fd = fs::openat(
        parent,
        tmp.as_str(),
        OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    )
    .map_err(std::io::Error::from)?;
    let result = (|| -> Result<()> {
        let mut file = File::from(fd);
        file.write_all(after.as_bytes())?;
        fs::fchmod(&file, Mode::from_raw_mode(mode as _)).map_err(std::io::Error::from)?;
        fs::fsync(&file).map_err(std::io::Error::from)?;
        if current(parent, name)? != (before.clone(), mode) {
            return Err("file changed during approval".into());
        }
        if before.is_none() {
            fs::linkat(parent, tmp.as_str(), parent, name, AtFlags::empty())
        } else {
            fs::renameat(parent, tmp.as_str(), parent, name)
        }
        .map_err(std::io::Error::from)?;
        Ok(())
    })();
    match fs::unlinkat(parent, tmp.as_str(), AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => (),
        Err(e) => return Err(std::io::Error::from(e).into()),
    }
    result
}

pub struct Change {
    pub path: String,
    pub old: String,
    pub new: String,
}

fn plan(edits: &mut Vec<Edit>, root: &str, change: &Change) -> Result<()> {
    let Change { path, old, new } = change;
    if path.starts_with('/') {
        return Err("use a relative path without hidden names or parent traversal".into());
    }
    let name = path
        .split('/')
        .rfind(|p| !p.is_empty() && *p != ".")
        .unwrap_or("");
    if name.is_empty() || name.starts_with('.') {
        return Err("give a visible filename and text".into());
    }
    let all = parts(path)?;
    let file = all.join("/");
    let earlier = edits.iter().position(|edit| edit.file == file);
    let mut edit = match earlier {
        Some(index) => edits.remove(index),
        None => {
            let parent = open_parts(&all[..all.len() - 1])?;
            let (before, mode) = current(&parent, name)?;
            Edit {
                root: root.into(),
                file,
                parent,
                mode,
                after: before.clone().unwrap_or_default(),
                before,
            }
        }
    };
    let exists = earlier.is_some() || edit.before.is_some();
    if !exists && !old.is_empty() {
        return Err("file missing".into());
    }
    if exists && (old.is_empty() || edit.after.matches(old.as_str()).count() != 1) {
        return Err("old must match exactly once in an existing file".into());
    }
    let after = if exists {
        edit.after.replacen(old.as_str(), new, 1)
    } else {
        new.clone()
    };
    if exists && edit.after == after || after.contains('\0') {
        return Err("give a text change".into());
    }
    if after.len() > 1_000_000 {
        return Err("keep the file within 1 MB".into());
    }
    edit.after = after;
    edits.insert(earlier.unwrap_or(edits.len()), edit);
    Ok(())
}

fn restore(db: &mut rusqlite::Connection, ids: &[i64], written: usize) -> Result<Vec<String>> {
    let mut left = Vec::new();
    for (index, id) in ids.iter().enumerate().rev() {
        if index < written
            && let Err(e) = revert(db, *id)
        {
            left.push(e.to_string());
            continue;
        }
        forget_edit(db, *id)?;
    }
    Ok(left)
}

pub fn edit_local(
    db: &mut rusqlite::Connection,
    turn: i64,
    approve: &mut dyn FnMut(&mut rusqlite::Connection, &str) -> Result<bool>,
    changes: &[Change],
) -> Result<String> {
    let (root, _, _) = self::root()?;
    let several = changes.len() > 1;
    let mut edits = Vec::new();
    for change in changes {
        plan(&mut edits, &root, change).map_err(|e| {
            if several {
                format!("{}: {e}. No file changed", change.path).into()
            } else {
                e
            }
        })?;
    }
    if edits
        .iter()
        .any(|e| e.before.as_deref() == Some(e.after.as_str()))
    {
        return Err("give a text change".into());
    }
    let text = changes
        .iter()
        .map(|Change { path, old, new }| {
            format!("Write {path:?} in {root:?}\nReplace {old:?}\nWith {new:?}")
        })
        .collect::<Vec<_>>()
        .join("\n");
    if !approve(db, &text)? {
        return denied("edit declined");
    }
    let token: String = db.scalar("SELECT lower(hex(randomblob(12)))", [])?;
    let ids = record(db, turn, &edits)?;
    for (index, edit) in edits.iter().enumerate() {
        let name = edit.file.rsplit('/').next().unwrap_or(&edit.file);
        if let Err(e) = replace(
            &edit.parent,
            name,
            &token,
            &edit.before,
            &edit.after,
            edit.mode,
        ) {
            let left = restore(db, &ids, index)?;
            return Err(if !several {
                e
            } else if left.is_empty() {
                format!("{}: {e}. No file changed", edit.file).into()
            } else {
                format!(
                    "{}: {e}. These edits stay, and undo can reverse them: {}",
                    edit.file,
                    left.join("; ")
                )
                .into()
            });
        }
    }
    Ok(edits
        .iter()
        .map(|edit| {
            let name = edit.file.rsplit('/').next().unwrap_or(&edit.file);
            let path = if several {
                &edit.file
            } else {
                &changes[0].path
            };
            format!(
                "Saved {path}{}",
                crate::syntax::note(name, edit.before.as_deref(), &edit.after)
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn repository_available() -> bool {
    [".git", ".git/config", "/usr/bin/bwrap", "/usr/bin/git"]
        .iter()
        .all(|path| {
            std::fs::symlink_metadata(path).is_ok_and(|m| {
                if *path == ".git" {
                    m.is_dir()
                } else {
                    m.is_file()
                }
            })
        })
}

pub fn repository(view: &str, path: Option<&str>) -> Result<String> {
    if !repository_available() {
        return denied("repository inspection needs a standard checkout, Git and bubblewrap");
    }
    let args: &[&str] = match view {
        "status" => &["status", "--short", "--branch", "--ignore-submodules=all"],
        "history" => &["log", "-20", "--oneline", "--no-show-signature"],
        "diff" => &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=all",
            "HEAD",
        ],
        _ => return Err("choose status, history or diff".into()),
    };
    let mut command = Command::new("/usr/bin/bwrap");
    command
        .args([
            "--unshare-all",
            "--die-with-parent",
            "--ro-bind",
            "/usr",
            "/usr",
            "--symlink",
            "usr/lib",
            "/lib",
            "--symlink",
            "usr/lib64",
            "/lib64",
            "--ro-bind",
            ".",
            "/repo",
            "--chdir",
            "/repo",
            "--dev",
            "/dev",
            "--ro-bind-data",
            "0",
            "/repo/.git/config",
            "--clearenv",
            "--setenv",
            "PATH",
            "/usr/bin",
            "/usr/bin/git",
            "--no-optional-locks",
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "safe.directory=/repo",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .arg("--");
    if let Some(path) = path {
        parts(path)?;
        command.arg(path);
    }
    output(command, 20)
}

pub const MAX_COMMAND_SECONDS: i64 = 1800;

pub fn command(
    approve: &mut dyn FnMut(&str) -> Result<bool>,
    argv: &[String],
    seconds: u64,
) -> Result<String> {
    if argv.is_empty() {
        return Err("give a list of command arguments".into());
    }
    let cwd = std::env::current_dir()?;
    let command = argv
        .iter()
        .map(|arg| {
            if !arg.is_empty()
                && arg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_./=+:,@%".contains(&b))
            {
                arg.clone()
            } else {
                format!("{arg:?}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if !approve(&format!(
        "Run in {cwd:?}\n  {command}\nTime limit {seconds} seconds. Full account access, including other folders and the network. Output goes to the model."
    ))? {
        return denied("command declined");
    }
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]);
    cmd.env("WALNUT_DB", crate::store::location()?);
    output(cmd, seconds)
}

fn output(mut cmd: Command, seconds: u64) -> Result<String> {
    let output = tempfile::tempfile()?;
    let mut child = cmd
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output.try_clone()?)
        .spawn()?;
    let status = match crate::runtime::wait_child(&mut child, seconds, "command") {
        Ok(status) => status,
        Err(e) => {
            let start = output.metadata()?.len().saturating_sub(2000);
            let tail = read_upto(&output, start, 2000)?;
            let tail = String::from_utf8_lossy(&tail);
            return Err(if tail.trim().is_empty() {
                e
            } else {
                format!("{e}. Last output:\n{tail}").into()
            });
        }
    };
    let size = output.metadata()?.len();
    let text = if size <= 6000 {
        String::from_utf8_lossy(&read_upto(&output, 0, 6000)?).into_owned()
    } else {
        let (start, end) = (
            read_upto(&output, 0, 2000)?,
            read_upto(&output, size - 4000, 4000)?,
        );
        format!(
            "{}\n[{} bytes omitted]\n{}",
            String::from_utf8_lossy(&start),
            size - 6000,
            String::from_utf8_lossy(&end)
        )
    };
    let code = status
        .code()
        .unwrap_or_else(|| -status.signal().unwrap_or(0));
    Ok(format!("Exit {code}\n{text}"))
}
