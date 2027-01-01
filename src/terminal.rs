use crate::Result;
use crate::store::Query;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use rusqlite::{Connection, types::Value};
use std::{
    io::{self, IsTerminal, Write},
    sync::{LazyLock, Mutex},
    thread,
    time::{Duration, Instant},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub const GOLD: &str = "1;38;2;215;166;90";
pub const GREEN: &str = "1;38;2;121;185;156";
pub const MUTED: &str = "2";
pub const SHADE: &str = "38;5;252;48;5;236";
pub const RED: &str = "1;31";
const CODE: &str = "1;36;40";

type Spans = Vec<(String, String)>;

const HELP: [(&str, &[(&str, &str)]); 3] = [
    (
        "Conversation",
        &[
            (
                "walnut",
                "Continue this folder’s chat · ask before local access",
            ),
            ("walnut \"prompt\"", "Ask once in this folder’s latest chat"),
            ("walnut --new [prompt]", "Start a fresh conversation"),
            ("walnut -c [prompt]", "Continue the latest conversation"),
            (
                "walnut run [prompt]",
                "Run one turn for another agent · JSON or --text",
            ),
            ("walnut sessions", "Browse recent conversations"),
            ("walnut show TURN", "Inspect calls, results and usage"),
            ("walnut log [session]", "Read a transcript"),
        ],
    ),
    (
        "Workspace",
        &[
            ("hatch NAME.nut", "Create a Nut without replacing a file"),
            ("inspect PATH.nut", "Show a Nut’s identity"),
            (
                "share SOURCE.nut COPY.nut",
                "Copy a Nut and keep a base for its return",
            ),
            (
                "reconcile RETURN.nut [TABLE...]",
                "Stage the changed tables in a review branch",
            ),
            (
                "export SOURCE.nut COPY.nut",
                "Copy a trusted Nut without provider keys",
            ),
            ("import PATH", "Save a file and load spreadsheet tables"),
            ("artifacts [ID]", "List files or inspect their sources"),
            ("export ID PATH", "Write a saved file"),
            ("sql STATEMENT", "Run SQL as the owner outside the sandbox"),
            ("--db PATH", "Select a workspace before the command"),
            ("info", "Inspect the workspace"),
            ("--fresh", "Back up and start from defaults"),
            ("backup [PATH]", "Save a consistent SQLite snapshot"),
            ("backups", "List managed backups"),
            ("restore ID_OR_PATH", "Back up and restore a snapshot"),
            ("fs ...", "Inspect or sync transactional SQLite WASI-FS"),
            (
                "wasm ...",
                "Manage, execute, replay, or branch WASM modules",
            ),
            ("undo [turn]", "Reverse tracked changes"),
            ("usage [session]", "Inspect tokens, cache hits and time"),
            ("config [key [value]]", "Read or change settings"),
            ("mcp ...", "Register MCP servers · see mcp --help"),
            (
                "provider ...",
                "Register model providers · see provider --help",
            ),
        ],
    ),
    (
        "Automation",
        &[
            (
                "schedule WHEN PROMPT",
                "Schedule work · see schedule --help",
            ),
            ("schedule list", "List upcoming work"),
            ("schedule cancel ID", "Cancel a schedule and unstarted jobs"),
            ("team --help", "Delegate tasks and send messages"),
            ("routine --help", "Test or enable import routines"),
            ("questions", "Show turns waiting for you"),
            ("answer ID TEXT", "Resume a waiting task"),
            ("worker", "Run scheduled and paused work every 10 seconds"),
            ("worker --once", "Run due jobs and send queued webhooks"),
            ("resume", "Recover open turns and send queued webhooks"),
            (
                "secret NAME HOSTS",
                "Read a secret from stdin for comma-separated hosts",
            ),
            ("deliver", "Send queued webhooks"),
        ],
    ),
];

pub fn clean(text: &str) -> std::borrow::Cow<'_, str> {
    if text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        text.chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
            .collect::<String>()
            .into()
    } else {
        text.into()
    }
}

pub fn show(text: &str) -> std::borrow::Cow<'_, str> {
    if io::stdout().is_terminal() {
        clean(text)
    } else {
        text.into()
    }
}

pub fn color() -> bool {
    io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

pub fn paint(style: &str, text: &str) -> String {
    if style.is_empty() || text.is_empty() || !color() {
        text.into()
    } else {
        format!("\x1b[{style}m{text}\x1b[0m")
    }
}

pub fn say(style: &str, text: &str) {
    println!("{}", paint(style, text));
}

pub fn wrapped(style: &str, text: &str) {
    for line in wrap(&[(text.into(), style.into())], width(), false) {
        println!("{}", join(&line));
    }
}

pub fn width() -> usize {
    rustix::termios::tcgetwinsize(io::stdout())
        .ok()
        .map(|w| w.ws_col as usize)
        .filter(|w| *w > 0)
        .or_else(|| std::env::var("COLUMNS").ok()?.parse().ok())
        .unwrap_or(80)
}

struct Keys(rustix::termios::Termios);

impl Keys {
    fn open() -> Result<Keys> {
        use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
        let saved = tcgetattr(io::stdin())?;
        let mut mode = saved.clone();
        mode.local_modes
            .remove(LocalModes::ICANON | LocalModes::ECHO | LocalModes::ISIG);
        tcsetattr(io::stdin(), OptionalActions::Now, &mode)?;
        let keys = Keys(saved);
        keys.wait(true)?;
        Ok(keys)
    }

    fn wait(&self, forever: bool) -> Result<()> {
        use rustix::termios::{OptionalActions, SpecialCodeIndex, tcgetattr, tcsetattr};
        let mut mode = tcgetattr(io::stdin())?;
        mode.special_codes[SpecialCodeIndex::VMIN] = forever.into();
        mode.special_codes[SpecialCodeIndex::VTIME] = (!forever).into();
        tcsetattr(io::stdin(), OptionalActions::Now, &mode)?;
        Ok(())
    }

    fn byte(&self) -> Result<Option<u8>> {
        let mut byte = [0u8];
        Ok((rustix::io::read(io::stdin(), &mut byte)? > 0).then_some(byte[0]))
    }

    fn escape(&self) -> Result<Option<u8>> {
        self.wait(false)?;
        let mut last = self.byte()?;
        if matches!(last, Some(b'[' | b'O')) {
            loop {
                last = self.byte()?;
                if !matches!(last, Some(b'0'..=b'9' | b';')) {
                    break;
                }
            }
        }
        self.wait(true)?;
        Ok(last)
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        let _ =
            rustix::termios::tcsetattr(io::stdin(), rustix::termios::OptionalActions::Now, &self.0);
    }
}

pub fn secret(prompt: &str) -> Result<Option<String>> {
    let keys = Keys::open()?;
    let mut out = io::stdout();
    write!(out, "{prompt}")?;
    out.flush()?;
    let mut typed = Vec::new();
    let done = loop {
        let key = match keys.byte() {
            Ok(key) => key,
            Err(e)
                if e.downcast_ref() == Some(&rustix::io::Errno::INTR)
                    && !crate::runtime::interrupted() =>
            {
                continue;
            }
            Err(e) => return Err(e),
        };
        match key {
            Some(b'\r' | b'\n') => break true,
            None | Some(3 | 4) => break false,
            Some(27) => {
                if keys.escape()?.is_none() {
                    break false;
                }
            }
            Some(8 | 127) => {
                typed.pop();
            }
            Some(21) => typed.clear(),
            Some(byte) if byte >= 32 => typed.push(byte),
            _ => (),
        }
    };
    writeln!(out)?;
    if !done {
        return Ok(None);
    }
    Ok(Some(String::from_utf8(typed)?.trim().to_string()))
}

pub fn menu(title: &str, labels: &[&str], start: usize) -> Result<Option<usize>> {
    let keys = Keys::open()?;
    let count = labels.len();
    let (mut at, mut typed, mut drawn) = (start, 0, 0);
    let mut out = io::stdout();
    let chosen = loop {
        let height = rustix::termios::tcgetwinsize(io::stdout()).map_or(0, |w| w.ws_row as usize);
        let height = if height == 0 { 24 } else { height };
        let shown = count.min(height.saturating_sub(4).max(1));
        let first = at.saturating_sub(shown - 1);
        let room = width().saturating_sub(1);
        let mut lines = vec![paint("1", &fit(&format!("  {title}"), room))];
        for (i, label) in labels.iter().enumerate().skip(first).take(shown) {
            let mark = if i == at { "›" } else { " " };
            let line = fit(&format!("  {mark} {:>2}. {label}", i + 1), room);
            lines.push(if i == at { paint(GOLD, &line) } else { line });
        }
        lines.push(paint(
            MUTED,
            &fit("  ↑↓ move · Enter or number select · Esc close", room),
        ));
        clear(&mut out, drawn);
        drawn = lines.len();
        write!(out, "{}", lines.join("\n"))?;
        out.flush()?;
        let key = match keys.byte() {
            Ok(key) => key,
            Err(e)
                if e.downcast_ref() == Some(&rustix::io::Errno::INTR)
                    && !crate::runtime::interrupted() =>
            {
                continue;
            }
            Err(e) => break Err(e),
        };
        let number = typed;
        typed = 0;
        match key {
            Some(b'\r' | b'\n') => break Ok(Some(at)),
            None | Some(3 | 4 | b'q') => break Ok(None),
            Some(b'k') => at = (at + count - 1) % count,
            Some(b'j') => at = (at + 1) % count,
            Some(27) => match keys.escape()? {
                Some(b'A') => at = (at + count - 1) % count,
                Some(b'B') => at = (at + 1) % count,
                None => break Ok(None),
                _ => (),
            },
            Some(digit @ b'0'..=b'9') => {
                let digit = usize::from(digit - b'0');
                let n = if number > 0 {
                    number * 10 + digit
                } else {
                    digit
                };
                if (1..=count).contains(&n) {
                    at = n - 1;
                    typed = n;
                    if n * 10 > count {
                        break Ok(Some(at));
                    }
                }
            }
            _ => (),
        }
    };
    clear(&mut out, drawn);
    out.flush()?;
    chosen
}

fn cols(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

fn urls(text: &str) -> impl Iterator<Item = (usize, &str)> {
    static URL: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"https?://[^\s<>"`]+"#).unwrap());
    URL.find_iter(text).map(|found| {
        let mut url = found.as_str();
        while let Some(c) = url.chars().last() {
            let closes = |open: char| url.matches(c).count() > url.matches(open).count();
            if !match c {
                ')' => closes('('),
                ']' => closes('['),
                '}' => closes('{'),
                _ => ".,;:!?'*|".contains(c),
            } {
                break;
            }
            url = &url[..url.len() - c.len_utf8()];
        }
        (found.start(), url)
    })
}

fn linked(text: &str) -> String {
    if !color() {
        return text.into();
    }
    let mut out = String::new();
    let mut end = 0;
    for (start, url) in urls(text) {
        out.push_str(&text[end..start]);
        out.push_str(&format!("\x1b]8;;{url}\x1b\\{url}\x1b]8;;\x1b\\"));
        end = start + url.len();
    }
    out + &text[end..]
}

fn join(spans: &[(String, String)]) -> String {
    spans.iter().map(|(t, s)| paint(s, &linked(t))).collect()
}

fn plain(spans: &[(String, String)]) -> String {
    spans.iter().map(|(t, _)| t.as_str()).collect()
}

fn push(line: &mut Spans, text: &str, style: &str) {
    match line.last_mut() {
        Some((t, s)) if s == style => t.push_str(text),
        _ => line.push((text.into(), style.into())),
    }
}

fn wrap(spans: &[(String, String)], width: usize, ellipsis: bool) -> Vec<Spans> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut line: Spans = Vec::new();
    let mut used = 0;
    let mut space = false;
    let mut word = Vec::new();
    let pieces = spans.iter().flat_map(|(text, style)| {
        text.split_inclusive(char::is_whitespace)
            .map(|part| (part, style.as_str()))
    });
    for (part, style) in pieces.chain([("", "")]) {
        let text = part.trim_end();
        if !text.is_empty() {
            word.push((text, style));
            if text.len() == part.len() {
                continue;
            }
        }
        if !word.is_empty() {
            let size: usize = word.iter().map(|(t, _)| cols(t)).sum();
            if used > 0 && used + size + space as usize > width {
                lines.push(std::mem::take(&mut line));
                used = 0;
                space = false;
            }
            if space {
                push(&mut line, " ", "");
                used += 1;
            }
            let link = !ellipsis && word.iter().any(|(t, _)| t.contains("://"));
            if link || used + size <= width {
                for (text, style) in word.drain(..) {
                    push(&mut line, text, style);
                }
                used += size;
            } else {
                'parts: for (text, style) in word.drain(..) {
                    for c in text.chars() {
                        let w = c.width().unwrap_or(0);
                        if used + w > width {
                            if ellipsis {
                                if let Some((t, _)) = line.last_mut() {
                                    t.pop();
                                }
                                push(&mut line, "…", style);
                                used = width;
                                break 'parts;
                            }
                            lines.push(std::mem::take(&mut line));
                            used = 0;
                        }
                        push(&mut line, c.encode_utf8(&mut [0; 4]), style);
                        used += w;
                    }
                }
            }
        }
        if part.ends_with('\n') {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        space = used > 0;
    }
    lines.push(line);
    lines
}

fn fit(text: &str, width: usize) -> String {
    if cols(text) <= width {
        return text.into();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(c);
        used += w;
    }
    out + "…"
}

fn pad(text: &str, width: usize) -> String {
    format!("{text}{}", " ".repeat(width.saturating_sub(cols(text))))
}

pub fn heading(detail: &str) {
    println!();
    println!(
        "{}{}",
        paint(GOLD, "  ◐  Walnut"),
        paint(MUTED, &format!("   {detail}"))
    );
}

pub fn listing(entries: &[(impl AsRef<str>, impl AsRef<str>)]) {
    let key = entries
        .iter()
        .map(|(k, _)| cols(k.as_ref()) + 2)
        .max()
        .unwrap_or(0);
    let room = width().saturating_sub(key + 3).max(10);
    for (k, v) in entries {
        let k = k.as_ref();
        let lines = wrap(&[(v.as_ref().to_owned(), String::new())], room, false);
        for (i, line) in lines.iter().enumerate() {
            let label = if i == 0 {
                format!("  {k}")
            } else {
                String::new()
            };
            println!("{}   {}", paint(GREEN, &pad(&label, key)), join(line));
        }
    }
}

pub fn help(name: &str) {
    let entries: Vec<_> = HELP
        .iter()
        .flat_map(|(_, entries)| *entries)
        .map(|(usage, text)| (usage.strip_prefix("walnut ").unwrap_or(usage), text))
        .filter(|(usage, _)| usage.split(' ').next() == Some(name))
        .map(|(usage, text)| (format!("walnut {usage}"), text))
        .collect();
    if entries.is_empty() {
        help_page(name == "--help-all");
    } else {
        listing(&entries);
    }
}

fn help_page(all: bool) {
    heading("A durable agent that turns repeated work into code");
    listing(&[
        (
            "walnut",
            "Continue this folder’s chat · --new keeps the workspace",
        ),
        (
            "walnut run [prompt]",
            "Run one task from an argument or standard input",
        ),
        ("  --text", "Print the answer only · default output is JSON"),
        (
            "  --session ID",
            "Continue a named run · default is a fresh session",
        ),
        (
            "  --attach PATH",
            "Save a file for this task · in chat use /attach PATH",
        ),
    ]);
    say(
        MUTED,
        "  Highlights    walnut --whats-new   Show release highlights and examples",
    );
    if all {
        for (title, entries) in HELP {
            println!("\n{}", paint("1", &format!("  {title}")));
            listing(entries);
        }
    }
    println!("\n  Permissions   --allow-destructive   --allow-delivery   --allow-local");
    println!("  Review        --review   Read locally and approve edits and commands");
    say(
        GOLD,
        "  YOLO          --yolo   Skip approval for commands, edits, schedules and SQL",
    );
    say(
        MUTED,
        "  Help          walnut run --help · walnut --help-all",
    );
    say(
        MUTED,
        "  Version       walnut --version   Print the version of Walnut",
    );
    say(
        MUTED,
        "  Workspace     --db PATH · $WALNUT_DB · ~/.walnut.db\n  Inspect       walnut info · walnut --fresh backs up and resets\n",
    );
}

pub fn text(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Integer(n) => n.to_string(),
        Value::Real(f) => format!("{f:?}"),
        Value::Text(s) => s.clone(),
        Value::Blob(b) => format!("b'{}'", b.escape_ascii()),
    }
}

fn comma(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn grouped(value: &Value) -> String {
    match value {
        Value::Integer(n) => comma(*n),
        other => text(other),
    }
}

fn general(value: &Value) -> String {
    match value {
        Value::Real(f) if f.fract() == 0.0 && f.abs() < 1e16 => format!("{}", *f as i64),
        Value::Real(f) => {
            let digits = 5 - f.abs().log10().floor() as i32;
            let s = format!("{:.*}", digits.max(0) as usize, f);
            if s.contains('.') {
                s.trim_end_matches('0').trim_end_matches('.').into()
            } else {
                s
            }
        }
        other => text(other),
    }
}

const USAGE: &[&str] = &[
    "kind",
    "model",
    "calls",
    "input",
    "cached",
    "uncached",
    "cache_pct",
    "output",
    "seconds",
];

pub fn data(
    stmt: &mut rusqlite::Statement,
    values: impl rusqlite::Params,
) -> rusqlite::Result<Vec<Vec<Value>>> {
    let count = stmt.column_count();
    stmt.query_map(values, |row| (0..count).map(|i| row.get(i)).collect())?
        .collect()
}

pub enum Output {
    Table,
    Raw,
    Report,
}

impl Output {
    pub fn show(self, db: &Connection, sql: &str, values: impl rusqlite::Params) -> Result<()> {
        let mut stmt = db.prepare(sql)?;
        let data = data(&mut stmt, values)?;
        match self {
            Self::Report if data.is_empty() => println!("[]"),
            Self::Raw if !io::stdout().is_terminal() => rows(&data, &[]),
            _ => rows(&data, &stmt.column_names().collect::<Vec<_>>()),
        }
        Ok(())
    }
}

pub fn rows(data: &[Vec<Value>], headers: &[&str]) {
    if !io::stdout().is_terminal() {
        if !headers.is_empty() {
            println!("{}", headers.join("\t"));
        }
        for row in data {
            let fields: Vec<String> = row
                .iter()
                .map(|v| match v {
                    Value::Null => "NULL".into(),
                    v => text(v),
                })
                .collect();
            println!("{}", fields.join("\t"));
        }
        return;
    }
    if data.is_empty() {
        say(MUTED, "  No results yet.");
        return;
    }
    let summary: Vec<_>;
    let (headers, data) = if headers == USAGE {
        summary = data
            .iter()
            .map(|r| {
                vec![
                    Value::Text(format!("{} · {}", text(&r[1]), text(&r[0]))),
                    Value::Text(grouped(&r[2])),
                    Value::Text(grouped(&r[3])),
                    Value::Text(format!("{} ({}%)", grouped(&r[4]), general(&r[6]))),
                    Value::Text(grouped(&r[7])),
                    Value::Text(format!("{}s", general(&r[8]))),
                ]
            })
            .collect();
        (
            &["Model / work", "Calls", "Input", "Cached", "Output", "Time"][..],
            summary.as_slice(),
        )
    } else {
        (headers, data)
    };
    let shown = |v: &Value| match v {
        Value::Null => "—".to_owned(),
        v => clean(&text(v)).into_owned(),
    };
    if headers.len() * 10 > width() || headers.contains(&"sha256") {
        for row in data {
            println!();
            let entries: Vec<_> = headers
                .iter()
                .zip(row)
                .map(|(&key, v)| (key, shown(v)))
                .collect();
            listing(&entries);
        }
        return;
    }
    let right: Vec<bool> = headers
        .iter()
        .map(|h| {
            matches!(
                *h,
                "Calls" | "Input" | "Cached" | "Output" | "Time" | "Seconds" | "Turns"
            )
        })
        .collect();
    let cells: Vec<Vec<Spans>> = data
        .iter()
        .map(|r| {
            r.iter()
                .map(|v| match v {
                    Value::Null => vec![(shown(v), MUTED.into())],
                    _ => vec![(shown(v), String::new())],
                })
                .collect()
        })
        .collect();
    for line in table(headers, &cells, &right, GOLD, "", width(), false) {
        println!("{line}");
    }
}

fn table(
    headers: &[impl AsRef<str>],
    cells: &[Vec<Spans>],
    right: &[bool],
    head: &str,
    border: &str,
    max: usize,
    compact: bool,
) -> Vec<String> {
    let n = headers.len().max(cells.first().map_or(0, Vec::len));
    let mut widths = vec![0; n];
    for (i, h) in headers.iter().enumerate() {
        widths[i] = cols(h.as_ref());
    }
    for row in cells {
        for (i, cell) in row.iter().enumerate().take(n) {
            let size = plain(cell).split('\n').map(cols).max().unwrap_or(0);
            widths[i] = widths[i].max(size);
        }
    }
    let edge = paint(border, " ");
    let gap = if compact { "  " } else { &edge };
    let padding = if compact { "" } else { " " };
    let frame = if compact {
        2 * n.max(1)
    } else {
        2 + 2 * n + n.saturating_sub(1)
    };
    let room = max.saturating_sub(frame);
    for width in &mut widths {
        *width = (*width).min(room.max(4));
    }
    let mut total = frame + widths.iter().sum::<usize>();
    while total > max {
        let Some(w) = widths.iter_mut().rev().max() else {
            break;
        };
        if *w <= 4 {
            break;
        }
        *w -= 1;
        total -= 1;
    }
    let render = |row: Vec<Vec<Spans>>| -> Vec<String> {
        let height = row.iter().map(Vec::len).max().unwrap_or(1);
        (0..height)
            .map(|k| {
                let mut out = edge.clone();
                for (i, lines) in row.iter().enumerate() {
                    if i > 0 {
                        out.push_str(gap);
                    }
                    let line = lines.get(k).map(Vec::as_slice).unwrap_or_default();
                    let spaces = " ".repeat(widths[i].saturating_sub(cols(&plain(line))));
                    let (before, after) = if right.get(i).copied().unwrap_or(false) {
                        (spaces.as_str(), "")
                    } else {
                        ("", spaces.as_str())
                    };
                    out.extend([padding, before, &join(line), after, padding]);
                }
                out.push_str(&edge);
                out
            })
            .collect()
    };
    let blank = paint(border, &" ".repeat(total));
    let mut out = vec![blank.clone()];
    if !headers.is_empty() {
        out.extend(render(
            headers
                .iter()
                .enumerate()
                .map(|(i, h)| wrap(&[(h.as_ref().to_owned(), head.into())], widths[i], true))
                .collect(),
        ));
        out.push(paint(border, &format!(" {} ", "─".repeat(total - 2))));
    }
    for row in cells {
        out.extend(render(
            (0..n)
                .map(|i| {
                    row.get(i)
                        .map(|cell| wrap(cell, widths[i], true))
                        .unwrap_or_default()
                })
                .collect(),
        ));
    }
    out.push(blank);
    out
}

#[derive(Default)]
struct Grid {
    align: Vec<Alignment>,
    head: Vec<String>,
    rows: Vec<Vec<Spans>>,
    row: Vec<Spans>,
}

fn code_lines(language: &str, code: &str, indent: &str) -> Vec<String> {
    use syntect::{easy::HighlightLines, highlighting::ThemeSet, parsing::SyntaxSet};
    static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_nonewlines);
    static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);
    let mut highlighter = (color()
        && !language.is_empty()
        && code.len() <= 65536
        && code.lines().all(|l| l.len() <= 2048))
    .then(|| SYNTAXES.find_syntax_by_token(language))
    .flatten()
    .and_then(|syntax| {
        Some(HighlightLines::new(
            syntax,
            THEMES.themes.get("base16-ocean.dark")?,
        ))
    });
    code.trim_end_matches('\n')
        .split('\n')
        .map(|line| {
            let mut output = indent.to_string();
            if let Some(ref mut highlighter) = highlighter
                && let Ok(parts) = highlighter.highlight_line(line, &SYNTAXES)
            {
                for (style, text) in parts {
                    let c = style.foreground;
                    output.push_str(&paint(&format!("38;2;{};{};{}", c.r, c.g, c.b), text));
                }
            } else {
                output.push_str(line);
            }
            output
        })
        .collect()
}

#[derive(Default)]
struct Markdown {
    width: usize,
    out: Vec<String>,
    spans: Spans,
    styles: Vec<&'static str>,
    lists: Vec<Option<u64>>,
    marker: Option<String>,
    quote: usize,
    links: Vec<String>,
    code: Option<(String, String)>,
    grid: Option<Grid>,
    heading: Option<HeadingLevel>,
}

impl Markdown {
    fn style(&self) -> String {
        self.styles.join(";")
    }

    fn gap(&mut self) {
        if self.lists.is_empty() && self.quote == 0 && !self.out.is_empty() {
            self.out.push(String::new());
        }
    }

    fn indent(&self) -> usize {
        let lists: usize = self
            .lists
            .iter()
            .map(|l| l.map_or(3, |n| n.to_string().len() + 2))
            .sum();
        lists + self.quote * 2
    }

    fn flush(&mut self) {
        let spans = std::mem::take(&mut self.spans);
        if spans.iter().all(|(t, _)| t.trim().is_empty()) && self.marker.is_none() {
            return;
        }
        let indent = self.indent();
        let quote = paint("35", &"▌ ".repeat(self.quote));
        let room = self.width.saturating_sub(indent).max(10);
        let level = self.heading;
        let lines = wrap(&spans, room, false);
        for (i, line) in lines.iter().enumerate() {
            let lead = if i == 0 { self.marker.take() } else { None };
            let nest = indent - self.quote * 2;
            let prefix = match lead {
                Some(m) => paint(
                    "1",
                    &format!("{}{m}", " ".repeat(nest.saturating_sub(cols(&m)))),
                ),
                None => " ".repeat(nest),
            };
            let body = join(line);
            let body = if level == Some(HeadingLevel::H1) {
                let size = cols(&plain(line));
                format!("{}{body}", " ".repeat(self.width.saturating_sub(size) / 2))
            } else {
                body
            };
            self.out.push(format!("{quote}{prefix}{body}"));
        }
    }

    fn table(&mut self, grid: Grid) {
        let n = grid.head.len();
        let long = grid.rows.iter().flatten().any(|cell| {
            urls(&plain(cell)).any(|(_, url)| cols(url) > (self.width / n.max(1)).saturating_sub(4))
        });
        if !long && self.width >= 66.max(22 * n) {
            let right: Vec<bool> = grid
                .align
                .iter()
                .map(|a| matches!(a, Alignment::Right))
                .collect();
            self.out.extend(table(
                &grid.head, &grid.rows, &right, "36", "36", self.width, true,
            ));
            return;
        }
        for row in grid.rows {
            for (title, cell) in grid.head.iter().zip(row) {
                let mut spans = vec![(format!("{title}  "), GOLD.into())];
                spans.extend(cell);
                let lines = wrap(&spans, self.width, false);
                self.out.extend(lines.iter().map(|l| join(l)));
            }
            self.out.push(String::new());
        }
    }

    fn event(&mut self, event: Event) {
        if let (Event::Text(text), Some((_, code))) = (&event, &mut self.code) {
            code.push_str(&clean(text));
            return;
        }
        if let Some(grid) = self.grid.as_mut() {
            match event {
                Event::End(TagEnd::TableCell) => {
                    grid.row.push(std::mem::take(&mut self.spans));
                    return;
                }
                Event::End(TagEnd::TableHead) => {
                    grid.head = grid.row.drain(..).map(|spans| plain(&spans)).collect();
                    return;
                }
                Event::End(TagEnd::TableRow) => {
                    let row = std::mem::take(&mut grid.row);
                    grid.rows.push(row);
                    return;
                }
                Event::End(TagEnd::Table) => {
                    let grid = self.grid.take().unwrap_or_default();
                    self.table(grid);
                    return;
                }
                _ => (),
            }
        }
        match event {
            Event::Start(Tag::Paragraph) => {
                if self.marker.is_none() && self.lists.is_empty() {
                    self.gap();
                }
            }
            Event::End(TagEnd::Paragraph) => self.flush(),
            Event::Start(Tag::Heading { level, .. }) => {
                self.gap();
                self.heading = Some(level);
                self.styles.push(match level {
                    HeadingLevel::H1 => "1;4",
                    HeadingLevel::H2 => "4;35",
                    HeadingLevel::H3 => "1;35",
                    HeadingLevel::H4 => "3;35",
                    HeadingLevel::H5 => "3",
                    HeadingLevel::H6 => "2",
                });
            }
            Event::End(TagEnd::Heading(_)) => {
                self.flush();
                self.styles.pop();
                self.heading = None;
            }
            Event::Start(Tag::BlockQuote(_)) => {
                self.gap();
                self.quote += 1;
                self.styles.push("35");
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                self.flush();
                self.quote -= 1;
                self.styles.pop();
            }
            Event::Start(Tag::List(start)) => {
                self.flush();
                if self.lists.is_empty() {
                    self.gap();
                }
                self.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                self.flush();
                self.lists.pop();
            }
            Event::Start(Tag::Item) => {
                self.flush();
                self.marker = Some(match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        paint("36", &format!(" {} ", *n - 1))
                    }
                    _ => " • ".into(),
                });
            }
            Event::End(TagEnd::Item) => self.flush(),
            Event::Start(Tag::CodeBlock(kind)) => {
                self.flush();
                self.gap();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((language, String::new()));
            }
            Event::End(TagEnd::CodeBlock) => {
                let (language, code) = self.code.take().unwrap_or_default();
                let indent = " ".repeat(self.indent() + 1);
                self.out.push(String::new());
                self.out.extend(code_lines(&language, &code, &indent));
                self.out.push(String::new());
            }
            Event::Start(Tag::Table(align)) => {
                self.flush();
                self.gap();
                self.grid = Some(Grid {
                    align,
                    ..Default::default()
                });
            }
            Event::Start(Tag::Emphasis) => self.styles.push("3"),
            Event::Start(Tag::Strong) => self.styles.push("1"),
            Event::Start(Tag::Strikethrough) => self.styles.push("9"),
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                self.links.push(clean(&dest_url).into_owned());
                self.styles.push("94");
            }
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {
                self.styles.pop();
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                self.styles.pop();
                if let Some(url) = self.links.pop() {
                    let style = self.style();
                    self.spans.push((" (".into(), style.clone()));
                    self.spans.push((url, "4;34".into()));
                    self.spans.push((")".into(), style));
                }
            }
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                self.spans.push((clean(&text).into_owned(), self.style()))
            }
            Event::Code(text) => self.spans.push((clean(&text).into_owned(), CODE.into())),
            Event::SoftBreak => self.spans.push((" ".into(), String::new())),
            Event::HardBreak => self.spans.push(("\n".into(), String::new())),
            Event::Rule => {
                self.flush();
                self.gap();
                self.out.push(paint(MUTED, &"─".repeat(self.width)));
            }
            _ => (),
        }
    }
}

pub fn answer(text: &str) {
    let width = width().min(94).saturating_sub(4).max(20);
    let mut md = Markdown {
        width,
        ..Default::default()
    };
    for event in Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH) {
        md.event(event);
    }
    md.flush();
    while md.out.last().is_some_and(|l| l.trim().is_empty()) {
        md.out.pop();
    }
    for line in md.out {
        if line.is_empty() {
            println!();
        } else {
            println!("  {line}");
        }
    }
}

pub struct Stats {
    pub usage: String,
    calls: i64,
    tasks: Vec<(i64, String, String, String, String, String)>,
}

pub fn stats(db: &Connection, turn: i64) -> Result<Stats> {
    let tasks = db
        .tuples(
            "SELECT t.id,t.agent,t.state,CASE t.state WHEN 'failed' THEN coalesce(t.error,t.task) ELSE t.task END,
                    coalesce(nullif(t.model,''),nullif((SELECT v FROM _config WHERE k='team_model'),''),''),
                    coalesce((SELECT group_concat(needs) FROM _team_dependencies WHERE task=t.id),'')
             FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget WHERE b.scope=? ORDER BY t.id",
            [format!("turn:{turn}")],
        )?;
    let posts: i64 = db.scalar(
        "SELECT count(*) FROM _team_messages m JOIN _team_budgets b ON m.recipient='board:'||b.id WHERE b.scope=? AND m.kind='board'",
        [format!("turn:{turn}")],
    )?;
    let (calls, tokens, cached, parent_tokens, artifacts): (i64,i64,i64,i64,i64) = db.tuple("WITH turns AS (SELECT ?1 UNION SELECT t.turn FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget WHERE b.scope='turn:'||?1 AND t.turn)
        SELECT count(*),coalesce(sum(tok_in+tok_out),0),coalesce(sum(cached),0),
        coalesce(sum(CASE WHEN m.turn=?1 THEN tok_in+tok_out ELSE 0 END),0),
        (SELECT count(*) FROM _artifacts WHERE turn_id IN turns)
        FROM _usage_turns m JOIN _usage u ON u.id=m.usage WHERE m.turn IN turns",
        [turn])?;
    let count =
        |n: i64, unit: &str| format!("{} {unit}{}", comma(n), if n == 1 { "" } else { "s" });
    let uncached = tokens.saturating_sub(cached);
    let mut tokens = count(tokens, "token");
    if !tasks.is_empty() {
        tokens.push_str(&format!(" ({} orchestrator)", comma(parent_tokens)));
    }
    let failed = tasks
        .iter()
        .filter(|task: &&(i64, String, String, String, String, String)| task.2 == "failed")
        .count();
    let mut agents = count(tasks.len() as i64, "agent");
    if failed > 0 {
        agents.push_str(&format!(" ({failed} failed)"));
    }
    let mut parts = vec![
        agents,
        count(calls, "call"),
        tokens,
        format!("{} cached · {} uncached", comma(cached), comma(uncached)),
    ];
    if posts != 0 {
        parts.push(count(posts, "board post"));
    }
    if artifacts != 0 {
        parts.push(count(artifacts, "artifact"))
    }
    Ok(Stats {
        usage: parts.join(" · "),
        calls,
        tasks,
    })
}

struct State {
    label: String,
    paused: bool,
    waiting: Duration,
    drawn: usize,
}

pub struct Progress(Option<thread::JoinHandle<()>>);

static ACTIVE: Mutex<Option<State>> = Mutex::new(None);

fn clear(out: &mut impl Write, drawn: usize) {
    if drawn == 0 {
        return;
    }
    let _ = write!(out, "\r\x1b[2K");
    for _ in 1..drawn {
        let _ = write!(out, "\x1b[1A\x1b[2K");
    }
    let _ = out.flush();
}

pub fn status(event: &str) {
    let mut guard = crate::store::lock(&ACTIVE);
    let Some(state) = guard.as_mut() else {
        eprintln!("{}", clean(event));
        return;
    };
    let line = clean(event);
    let line = line.trim();
    state.label = if line.starts_with("sql:") {
        "Working in SQLite".into()
    } else if let Some(level) = line.strip_prefix("effort:") {
        format!("Thinking · {}", level.trim())
    } else {
        crate::local::clip(line, 80).to_owned()
    };
}

pub fn pause<T>(f: impl FnOnce() -> T) -> T {
    if let Some(s) = crate::store::lock(&ACTIVE).as_mut() {
        clear(&mut io::stdout(), s.drawn);
        s.drawn = 0;
        s.paused = true;
    }
    let started = Instant::now();
    let value = f();
    if let Some(s) = crate::store::lock(&ACTIVE).as_mut() {
        s.waiting += started.elapsed();
        s.paused = false;
    }
    value
}

pub fn notice(text: &str) {
    let chat = crate::store::lock(&ACTIVE).is_some();
    pause(|| {
        if chat {
            say(GOLD, text)
        } else {
            eprintln!("{}", clean(text))
        }
    });
}

type Printer = Box<dyn FnMut(String) -> bool + Send>;
static PRINTER: Mutex<Option<Printer>> = Mutex::new(None);

pub fn reading<T>(
    printer: rustyline::Result<impl rustyline::ExternalPrinter + Send + 'static>,
    read: impl FnOnce() -> T,
) -> T {
    let print: Printer = match printer {
        Ok(mut printer) => Box::new(move |text| printer.print(text).is_ok()),
        Err(_) => Box::new(|text| {
            emit(text.as_bytes());
            true
        }),
    };
    *crate::store::lock(&PRINTER) = Some(print);
    let value = read();
    *crate::store::lock(&PRINTER) = None;
    value
}

pub fn announce(lines: &[String]) -> bool {
    let mut text = String::from('\x07');
    if enabled()
        && let Some(line) = lines.last()
    {
        let line: String = clean(line).chars().filter(|c| !c.is_control()).collect();
        text.push_str(&format!(
            "\x1b]9;Walnut: {}\x1b\\",
            crate::local::clip(&line, 200)
        ));
    }
    for line in lines {
        text.push_str(&paint(GOLD, &format!("  {}", clean(line))));
        text.push('\n');
    }
    if let Some(print) = crate::store::lock(&PRINTER).as_mut() {
        return print(text);
    }
    let mut guard = crate::store::lock(&ACTIVE);
    let Some(state) = guard.as_mut().filter(|s| !s.paused) else {
        return false;
    };
    clear(&mut io::stdout(), state.drawn);
    state.drawn = 0;
    emit(text.as_bytes());
    true
}

pub fn waiting() -> Duration {
    let guard = crate::store::lock(&ACTIVE);
    guard.as_ref().map_or(Duration::ZERO, |s| s.waiting)
}

impl Progress {
    pub fn start(path: &std::path::Path, turn: i64) -> Progress {
        *crate::store::lock(&ACTIVE) = Some(State {
            label: "Thinking".into(),
            paused: false,
            waiting: Duration::ZERO,
            drawn: 0,
        });
        let path = path.to_path_buf();
        let handle = thread::spawn(move || {
            let monitor =
                Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok();
            if let Some(db) = &monitor {
                let _ = db.busy_timeout(Duration::from_millis(100));
            }
            let frames = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
            let started = Instant::now();
            let mut updated: Option<Instant> = None;
            let mut data: Option<Stats> = None;
            let mut sent = std::collections::HashMap::new();
            let mut frame = 0;
            loop {
                if updated.is_none_or(|u| u.elapsed() > Duration::from_millis(500)) {
                    updated = Some(Instant::now());
                    if let Some(db) = &monitor {
                        data = stats(db, turn).ok().or(data);
                    }
                    if let Some(stats) = &data {
                        tasks_report(&mut sent, &stats.tasks);
                    }
                }
                let mut guard = crate::store::lock(&ACTIVE);
                let Some(s) = guard.as_mut() else { break };
                if !s.paused {
                    tab_title(if (frame / 7) % 2 == 0 {
                        "◐ walnut"
                    } else {
                        "◑ walnut"
                    });
                    program("working", None, Some(&s.label));
                    let room = width().saturating_sub(3).max(10);
                    let mut lines = vec![format!(
                        "{} {}",
                        paint(GOLD, &frames[frame % frames.len()].to_string()),
                        paint(
                            MUTED,
                            &fit(
                                &format!(
                                    "{} · {}s",
                                    s.label,
                                    started.elapsed().saturating_sub(s.waiting).as_secs()
                                ),
                                room
                            )
                        )
                    )];
                    if let Some(stats) = &data {
                        for (number, name, state, task, model, needs) in stats.tasks.iter().take(8)
                        {
                            let (glyph, color) = match state.as_str() {
                                "done" => ("●", GREEN),
                                "running" => ("◐", GOLD),
                                "failed" | "cancelled" => ("✕", RED),
                                _ => ("○", MUTED),
                            };
                            let tag = if model.is_empty() {
                                String::new()
                            } else {
                                format!(" [{model}]")
                            };
                            let wait = if state == "queued" && !needs.is_empty() {
                                format!(" (needs {needs})")
                            } else {
                                String::new()
                            };
                            let task = crate::local::flat(task);
                            lines.push(format!(
                                "  {} {}",
                                paint(color, glyph),
                                fit(
                                    &format!("{number} {name}{tag}{wait} · {task}"),
                                    room.saturating_sub(2)
                                )
                            ));
                        }
                        if stats.calls > 0 {
                            lines.push(format!("  {}", paint(MUTED, &fit(&stats.usage, room))));
                        }
                    }
                    let mut out = io::stdout().lock();
                    clear(&mut out, s.drawn);
                    let _ = write!(out, "{}", lines.join("\n"));
                    let _ = out.flush();
                    s.drawn = lines.len();
                }
                drop(guard);
                frame += 1;
                thread::park_timeout(Duration::from_millis(80));
            }
            if !sent.is_empty() {
                report(&[("state", "clear"), ("id", "task")], None, None);
            }
        });
        Progress(Some(handle))
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if let Some(state) = crate::store::lock(&ACTIVE).take() {
            clear(&mut io::stdout(), state.drawn);
        }
        if let Some(handle) = self.0.take() {
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}

static REPORTED: Mutex<(Option<String>, bool)> = Mutex::new((None, false));
static TITLE: Mutex<(bool, Option<String>)> = Mutex::new((false, None));

pub fn emit(bytes: &[u8]) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(bytes);
    let _ = out.flush();
}

fn tab_title(text: &str) {
    if !enabled() {
        return;
    }
    let mut last = crate::store::lock(&TITLE);
    if last.1.as_deref() == Some(text) {
        return;
    }
    let push = !last.0;
    last.0 = true;
    last.1 = Some(text.to_string());
    emit(&format!("{}\x1b]0;{text}\x07", if push { "\x1b[22;0t" } else { "" }).into_bytes());
}

fn tab_clear() {
    if !enabled() {
        return;
    }
    let mut last = crate::store::lock(&TITLE);
    if !last.0 {
        return;
    }
    *last = (false, None);
    emit(b"\x1b]0;\x07\x1b[23;0t");
}

fn state_title(state: &str) -> &'static str {
    match state {
        "working" => "◐ walnut",
        "blocked" => "? walnut",
        "done" => "✓ walnut",
        "error" => "× walnut",
        _ => "walnut",
    }
}

fn enabled() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        io::stdout().is_terminal() && std::env::var_os("WALNUT_NO_STATUS").is_none()
    });
    *ON
}

fn encoded(text: &str, limit: usize) -> Option<String> {
    use base64::Engine;
    let mut text: String = clean(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    text.truncate(text.floor_char_boundary(limit));
    (!text.is_empty()).then(|| base64::engine::general_purpose::STANDARD.encode(text))
}

fn report(pairs: &[(&str, &str)], title: Option<&str>, msg: Option<&str>) {
    if !enabled() {
        return;
    }
    let mut line = String::from("\x1b]7501;");
    for (i, (key, value)) in pairs.iter().enumerate() {
        if i > 0 {
            line.push(':');
        }
        line.push_str(&format!("{key}={value}"));
    }
    if let Some(title) = title.and_then(|t| encoded(t, 192)) {
        line.push_str(&format!(":title={title}"));
    }
    if let Some(msg) = msg.and_then(|m| encoded(m, 2048)) {
        line.push_str(&format!(":msg={msg}"));
    }
    line.push_str("\x1b\\");
    emit(line.as_bytes());
}

fn emit_program(state: &str, kind: Option<&str>, msg: Option<&str>, sticky: bool) {
    let key = format!("{state}:{}:{}", kind.unwrap_or(""), msg.unwrap_or(""));
    {
        let mut last = crate::store::lock(&REPORTED);
        if state == "idle" && kind.is_none() && msg.is_none() && last.1 {
            return;
        }
        if last.0.as_deref() == Some(&key) {
            last.1 = sticky;
            return;
        }
        *last = (Some(key), sticky);
    }
    let mut pairs = vec![("state", state), ("app", "walnut")];
    if let Some(kind) = kind {
        pairs.push(("kind", kind));
    }
    report(&pairs, None, msg);
    if state == "working" {
        let active_moon = {
            let last = crate::store::lock(&TITLE);
            matches!(last.1.as_deref(), Some("◐ walnut" | "◑ walnut"))
        };
        if !active_moon {
            tab_title("◐ walnut");
        }
    } else {
        tab_title(state_title(state));
    }
}

pub fn program(state: &str, kind: Option<&str>, msg: Option<&str>) {
    emit_program(state, kind, msg, false);
}

pub fn hold(state: &str, msg: Option<&str>) {
    emit_program(state, None, msg, true);
}

pub fn seen() {
    let mut last = crate::store::lock(&REPORTED);
    if last.1 {
        *last = (None, false);
    }
}

fn tasks_report(
    sent: &mut std::collections::HashMap<i64, String>,
    tasks: &[(i64, String, String, String, String, String)],
) {
    for (number, agent, state, task, _, _) in tasks {
        let state = match state.as_str() {
            "done" => "done",
            "failed" | "cancelled" => "error",
            _ => "working",
        };
        if sent.get(number).is_some_and(|s| s == state) {
            continue;
        }
        sent.insert(*number, state.to_string());
        let id = format!("task/{number}");
        report(
            &[("state", state), ("id", &id), ("app", "walnut")],
            Some(agent),
            Some(task),
        );
    }
}

pub fn program_clear() {
    *crate::store::lock(&REPORTED) = (None, false);
    report(&[("state", "clear")], None, None);
    tab_clear();
    crate::mcp::close_pool();
}
