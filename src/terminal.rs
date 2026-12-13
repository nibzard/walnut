use crate::Result;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use rusqlite::{Connection, types::Value};
use std::{
    io::{self, IsTerminal, Write},
    sync::{Arc, LazyLock, Mutex},
    thread,
    time::{Duration, Instant},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub const GOLD: &str = "1;38;2;215;166;90";
pub const GREEN: &str = "1;38;2;121;185;156";
pub const MUTED: &str = "2";
pub const RED: &str = "1;31";
const CODE: &str = "1;36;40";

type Spans = Vec<(String, String)>;

const HELP: [(&str, &[(&str, &str)]); 3] = [
    (
        "Conversation",
        &[
            ("walnut", "Continue chat · ask before local access"),
            ("walnut \"prompt\"", "Ask once and return to the shell"),
            ("walnut --new [prompt]", "Start a fresh conversation"),
            ("walnut -c [prompt]", "Continue the latest conversation"),
            (
                "walnut run [prompt]",
                "Run one turn for another agent · JSON or --text",
            ),
            ("walnut sessions", "Browse recent conversations"),
            ("walnut log [session]", "Read a transcript"),
        ],
    ),
    (
        "Workspace",
        &[
            ("import PATH", "Save a file and load spreadsheet tables"),
            ("artifacts [ID]", "List files or inspect their sources"),
            ("export ID PATH", "Write a saved file"),
            ("sql STATEMENT", "Run SQL as the owner outside the sandbox"),
            ("backup PATH", "Save a consistent SQLite snapshot"),
            ("undo [turn]", "Reverse tracked changes"),
            ("usage [session]", "Inspect tokens, cache hits and time"),
            ("config [key [value]]", "Read or change settings"),
        ],
    ),
    (
        "Automation",
        &[
            (
                "schedule WHEN PROMPT",
                "Schedule work · see schedule --help",
            ),
            ("schedules", "List upcoming work"),
            ("cancel-schedule ID", "Cancel a schedule and unstarted jobs"),
            (
                "team --help",
                "Delegate tasks, send messages and manage peers",
            ),
            ("worker", "Run scheduled and paused work every 10 seconds"),
            ("tick", "Run due jobs and send queued webhooks"),
            ("resume", "Recover open turns and send queued webhooks"),
            (
                "secret NAME HOSTS",
                "Read a secret from stdin for comma-separated hosts",
            ),
            ("deliver", "Send queued webhooks"),
        ],
    ),
];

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

fn cols(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

fn join(spans: &[(String, String)]) -> String {
    spans.iter().map(|(t, s)| paint(s, t)).collect()
}

fn plain(spans: &[(String, String)]) -> String {
    spans.iter().map(|(t, _)| t.as_str()).collect()
}

enum Token {
    Word(Spans),
    Space,
    Break,
}

fn tokens(spans: &[(String, String)]) -> Vec<Token> {
    let mut out = Vec::new();
    let mut word = Vec::new();
    for (text, style) in spans {
        let mut buf = String::new();
        for c in text.chars() {
            if c.is_whitespace() {
                if !buf.is_empty() {
                    word.push((std::mem::take(&mut buf), style.clone()));
                }
                if !word.is_empty() {
                    out.push(Token::Word(std::mem::take(&mut word)));
                }
                out.push(if c == '\n' {
                    Token::Break
                } else {
                    Token::Space
                });
            } else {
                buf.push(c);
            }
        }
        if !buf.is_empty() {
            word.push((buf, style.clone()));
        }
    }
    if !word.is_empty() {
        out.push(Token::Word(word));
    }
    out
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
    for token in tokens(spans) {
        match token {
            Token::Break => {
                lines.push(std::mem::take(&mut line));
                used = 0;
                space = false;
            }
            Token::Space => space = used > 0,
            Token::Word(parts) => {
                let size: usize = parts.iter().map(|(t, _)| cols(t)).sum();
                if used > 0 && used + size + space as usize > width {
                    lines.push(std::mem::take(&mut line));
                    used = 0;
                    space = false;
                }
                if space {
                    push(&mut line, " ", "");
                    used += 1;
                    space = false;
                }
                if used + size <= width {
                    for (text, style) in parts {
                        push(&mut line, &text, &style);
                    }
                    used += size;
                    continue;
                }
                'parts: for (text, style) in parts {
                    for c in text.chars() {
                        let w = c.width().unwrap_or(0);
                        if used + w > width {
                            if ellipsis {
                                if let Some((t, _)) = line.last_mut() {
                                    t.pop();
                                }
                                push(&mut line, "…", &style);
                                used = width;
                                break 'parts;
                            }
                            lines.push(std::mem::take(&mut line));
                            used = 0;
                        }
                        push(&mut line, &c.to_string(), &style);
                        used += w;
                    }
                }
            }
        }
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

fn pad(text: &str, width: usize, right: bool) -> String {
    let gap = " ".repeat(width.saturating_sub(cols(text)));
    if right {
        gap + text
    } else {
        format!("{text}{gap}")
    }
}

pub fn heading(detail: &str) {
    println!();
    println!(
        "{}{}",
        paint(GOLD, "  ◐  Walnut"),
        paint(MUTED, &format!("   {detail}"))
    );
}

pub fn listing(entries: &[(String, String)]) {
    let key = entries.iter().map(|(k, _)| cols(k) + 2).max().unwrap_or(0);
    let room = width().saturating_sub(key + 3).max(10);
    for (k, v) in entries {
        let lines = wrap(&[(v.clone(), String::new())], room, false);
        for (i, line) in lines.iter().enumerate() {
            let label = if i == 0 {
                format!("  {k}")
            } else {
                String::new()
            };
            println!(
                "{}   {}",
                paint(GREEN, &pad(&label, key, false)),
                join(line)
            );
        }
    }
}

pub fn help_page() {
    heading("A SQLite workspace that remembers your work");
    for (title, entries) in HELP {
        println!("\n{}", paint("1", &format!("  {title}")));
        listing(
            &entries
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<Vec<_>>(),
        );
    }
    println!("\n  Permissions   --allow-destructive   --allow-delivery   --allow-local");
    println!("  Review        --review   Read locally and approve edits and commands");
    say(
        GOLD,
        "  YOLO          --yolo   Skip approval for commands, edits, schedules and SQL",
    );
    say(MUTED, "  Agent mode    walnut run --help");
    say(MUTED, "  Workspace     $WALNUT_DB or ~/.walnut.db\n");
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

fn grouped(value: &Value) -> String {
    match value {
        Value::Integer(n) => {
            let digits = n.unsigned_abs().to_string();
            let mut out = String::new();
            for (i, c) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i) % 3 == 0 {
                    out.push(',');
                }
                out.push(c);
            }
            if *n < 0 { format!("-{out}") } else { out }
        }
        Value::Null => "None".into(),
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

pub fn query(
    db: &Connection,
    sql: &str,
    values: impl rusqlite::Params,
) -> Result<(Vec<String>, Vec<Vec<Value>>)> {
    let mut stmt = db.prepare(sql)?;
    let headers: Vec<String> = stmt.column_names().map(String::from).collect();
    let count = headers.len();
    let data = stmt
        .query_map(values, |r| {
            (0..count).map(|i| r.get::<_, Value>(i)).collect()
        })?
        .collect::<rusqlite::Result<Vec<Vec<Value>>>>()?;
    Ok((headers, data))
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
    let usage = [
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
    let (headers, data): (Vec<String>, Vec<Vec<Value>>) = if headers == usage {
        (
            ["Model / work", "Calls", "Input", "Cached", "Output", "Time"]
                .map(String::from)
                .to_vec(),
            data.iter()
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
                .collect(),
        )
    } else {
        (
            headers.iter().map(|s| s.to_string()).collect(),
            data.to_vec(),
        )
    };
    if !headers.is_empty()
        && (headers.len() * 10 > width() || headers.iter().any(|h| h == "sha256"))
    {
        if data.is_empty() {
            say(MUTED, "  No results yet.");
        }
        for row in &data {
            println!();
            listing(
                &headers
                    .iter()
                    .zip(row)
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            if matches!(v, Value::Null) {
                                "—".into()
                            } else {
                                text(v)
                            },
                        )
                    })
                    .collect::<Vec<_>>(),
            );
        }
        return;
    }
    if data.is_empty() {
        say(MUTED, "  No results yet.");
        return;
    }
    let right: Vec<bool> = headers
        .iter()
        .map(|h| {
            matches!(
                h.as_str(),
                "Calls" | "Input" | "Cached" | "Output" | "Time" | "Seconds" | "Turns"
            )
        })
        .collect();
    let cells: Vec<Vec<Spans>> = data
        .iter()
        .map(|r| {
            r.iter()
                .map(|v| {
                    if matches!(v, Value::Null) {
                        vec![("—".into(), MUTED.into())]
                    } else {
                        vec![(text(v), String::new())]
                    }
                })
                .collect()
        })
        .collect();
    for line in table(&headers, &cells, &right, GOLD, "", width(), false) {
        println!("{line}");
    }
}

fn table(
    headers: &[String],
    cells: &[Vec<Spans>],
    right: &[bool],
    head: &str,
    border: &str,
    max: usize,
    compact: bool,
) -> Vec<String> {
    let edges = true;
    let n = headers.len().max(cells.first().map_or(0, Vec::len));
    let mut widths = vec![0; n];
    for (i, h) in headers.iter().enumerate() {
        widths[i] = cols(h);
    }
    for row in cells {
        for (i, cell) in row.iter().enumerate().take(n) {
            let size = plain(cell).split('\n').map(cols).max().unwrap_or(0);
            widths[i] = widths[i].max(size);
        }
    }
    let total = |w: &[usize]| {
        if compact {
            w.iter().sum::<usize>() + 2 * n.saturating_sub(1) + 2
        } else {
            w.iter().map(|x| x + 2).sum::<usize>() + n.saturating_sub(1) + 2
        }
    };
    while total(&widths) > max {
        let (i, w) = widths
            .iter()
            .copied()
            .enumerate()
            .max_by_key(|(i, w)| (*w, std::cmp::Reverse(*i)))
            .unwrap_or((0, 0));
        if w <= 4 {
            break;
        }
        widths[i] -= 1;
    }
    let edge = paint(border, " ");
    let render = |row: Vec<Vec<Spans>>| -> Vec<String> {
        let height = row.iter().map(Vec::len).max().unwrap_or(1);
        (0..height)
            .map(|k| {
                let parts: Vec<String> = row
                    .iter()
                    .enumerate()
                    .map(|(i, lines)| {
                        let line = lines.get(k).cloned().unwrap_or_default();
                        let size = cols(&plain(&line));
                        let gap = " ".repeat(widths[i].saturating_sub(size));
                        let body = if right.get(i).copied().unwrap_or(false) {
                            format!("{gap}{}", join(&line))
                        } else {
                            format!("{}{gap}", join(&line))
                        };
                        if compact { body } else { format!(" {body} ") }
                    })
                    .collect();
                let gap = if compact {
                    "  ".to_string()
                } else {
                    edge.clone()
                };
                format!("{edge}{}{edge}", parts.join(&gap))
            })
            .collect()
    };
    let mut out = Vec::new();
    let blank = paint(border, &" ".repeat(total(&widths)));
    if edges {
        out.push(blank.clone());
    }
    if !headers.is_empty() {
        out.extend(render(
            headers
                .iter()
                .enumerate()
                .map(|(i, h)| wrap(&[(h.clone(), head.into())], widths[i], true))
                .collect(),
        ));
        out.push(paint(
            border,
            &format!(" {} ", "─".repeat(total(&widths) - 2)),
        ));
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
    out.push(if edges { blank } else { String::new() });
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

struct Markdown {
    width: usize,
    out: Vec<String>,
    spans: Spans,
    styles: Vec<String>,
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
        self.styles
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(";")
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
            let nest = self.indent() - self.quote * 2;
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
        if self.width >= 66.max(22 * n) {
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
                self.styles.push(
                    match level {
                        HeadingLevel::H1 => "1;4",
                        HeadingLevel::H2 => "4;35",
                        HeadingLevel::H3 => "1;35",
                        HeadingLevel::H4 => "3;35",
                        HeadingLevel::H5 => "3",
                        HeadingLevel::H6 => "2",
                    }
                    .into(),
                );
            }
            Event::End(TagEnd::Heading(_)) => {
                self.flush();
                self.styles.pop();
                self.heading = None;
            }
            Event::Start(Tag::BlockQuote(_)) => {
                self.gap();
                self.quote += 1;
                self.styles.push("35".into());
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
            Event::Start(Tag::Emphasis) => self.styles.push("3".into()),
            Event::Start(Tag::Strong) => self.styles.push("1".into()),
            Event::Start(Tag::Strikethrough) => self.styles.push("9".into()),
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                self.links.push(dest_url.to_string());
                self.styles.push("94".into());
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
            Event::Text(text) => match self.code.as_mut() {
                Some((_, code)) => code.push_str(&text),
                None => {
                    let style = self.style();
                    self.spans.push((text.to_string(), style))
                }
            },
            Event::Code(text) => self.spans.push((text.to_string(), CODE.into())),
            Event::Html(text) | Event::InlineHtml(text) => {
                let style = self.style();
                self.spans.push((text.to_string(), style))
            }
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
        out: Vec::new(),
        spans: Vec::new(),
        styles: Vec::new(),
        lists: Vec::new(),
        marker: None,
        quote: 0,
        links: Vec::new(),
        code: None,
        grid: None,
        heading: None,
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
    pub calls: i64,
    pub tokens: i64,
    pub parent_tokens: i64,
    pub cached: i64,
    pub artifacts: i64,
    pub tasks: Vec<(i64, String, String, String)>,
}

pub fn stats(db: &Connection, turn: i64) -> Result<Stats> {
    let tasks = db
        .prepare("SELECT t.id,t.agent,t.state,t.task FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget WHERE b.scope=? ORDER BY t.id")?
        .query_map([format!("turn:{turn}")], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let turns = "WITH turns(t) AS (SELECT ?1 UNION SELECT t.turn FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget WHERE b.scope='turn:'||?1 AND t.turn)";
    let (calls, tokens, cached,parent_tokens) = db.query_row(
        &format!("{turns} SELECT count(*),coalesce(sum(tok_in+tok_out),0),coalesce(sum(cached),0),coalesce(sum(CASE WHEN m.turn=?1 THEN tok_in+tok_out ELSE 0 END),0) FROM _usage_turns m JOIN _usage u ON u.id=m.usage WHERE m.turn IN (SELECT t FROM turns)"),
        [turn],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?,r.get(3)?)),
    )?;
    let artifacts = db.query_row(
        &format!("{turns} SELECT count(*) FROM _artifacts WHERE turn_id IN (SELECT t FROM turns)"),
        [turn],
        |r| r.get(0),
    )?;
    Ok(Stats {
        calls,
        tokens,
        parent_tokens,
        cached,
        artifacts,
        tasks,
    })
}

pub fn usage_line(s: &Stats) -> String {
    let count = |n: i64, unit: &str| {
        format!(
            "{} {unit}{}",
            grouped(&Value::Integer(n)),
            if n == 1 { "" } else { "s" }
        )
    };
    let mut tokens = count(s.tokens, "token");
    if !s.tasks.is_empty() {
        tokens.push_str(&format!(
            " ({} orchestrator)",
            grouped(&Value::Integer(s.parent_tokens))
        ));
    }
    let mut parts = vec![
        count(s.tasks.len() as i64, "agent"),
        count(s.calls, "call"),
        tokens,
        format!("{} cached", grouped(&Value::Integer(s.cached))),
    ];
    if s.artifacts != 0 {
        parts.push(count(s.artifacts, "artifact"))
    }
    parts.join(" · ")
}

struct State {
    label: String,
    paused: bool,
    drawn: usize,
    stop: bool,
}

pub struct Progress {
    state: Arc<Mutex<State>>,
    handle: Option<thread::JoinHandle<()>>,
}

static ACTIVE: Mutex<Option<Arc<Mutex<State>>>> = Mutex::new(None);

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

fn label(event: &str) {
    let line = event.trim();
    let line = if line.starts_with("sql:") {
        "Working in SQLite".to_string()
    } else if line.starts_with("effort:") {
        "Thinking".to_string()
    } else {
        line.chars().take(80).collect()
    };
    if let Some(state) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        state.lock().unwrap_or_else(|e| e.into_inner()).label = line;
    }
}

pub fn pause<T>(f: impl FnOnce() -> T) -> T {
    let state = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(state) = &state {
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        clear(&mut io::stdout(), s.drawn);
        s.drawn = 0;
        s.paused = true;
    }
    let value = f();
    if let Some(state) = &state {
        state.lock().unwrap_or_else(|e| e.into_inner()).paused = false;
    }
    value
}

impl Progress {
    pub fn start(path: &std::path::Path, turn: i64) -> Progress {
        let state = Arc::new(Mutex::new(State {
            label: "Thinking".into(),
            paused: false,
            drawn: 0,
            stop: false,
        }));
        *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(state.clone());
        crate::runtime::hook(Some(label));
        let shared = state.clone();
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
            let mut frame = 0;
            loop {
                if updated.is_none_or(|u| u.elapsed() > Duration::from_millis(500)) {
                    updated = Some(Instant::now());
                    if let Some(db) = &monitor {
                        data = stats(db, turn).ok().or(data);
                    }
                }
                let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                if s.stop {
                    let mut out = io::stdout().lock();
                    clear(&mut out, s.drawn);
                    s.drawn = 0;
                    break;
                }
                if !s.paused {
                    let room = width().saturating_sub(3).max(10);
                    let mut lines = vec![format!(
                        "{} {}",
                        paint(GOLD, &frames[frame % frames.len()].to_string()),
                        paint(
                            MUTED,
                            &fit(
                                &format!("{} · {}s", s.label, started.elapsed().as_secs()),
                                room
                            )
                        )
                    )];
                    if let Some(stats) = &data {
                        for (number, name, state, task) in stats.tasks.iter().take(8) {
                            let task = task.split_whitespace().collect::<Vec<_>>().join(" ");
                            lines.push(format!(
                                "  {}",
                                fit(&format!("{number} {state} · {name} · {task}"), room)
                            ));
                        }
                        if stats.calls > 0 {
                            lines.push(format!(
                                "  {}",
                                paint(MUTED, &fit(&usage_line(stats), room))
                            ));
                        }
                    }
                    let mut out = io::stdout().lock();
                    clear(&mut out, s.drawn);
                    let _ = write!(out, "{}", lines.join("\n"));
                    let _ = out.flush();
                    s.drawn = lines.len();
                }
                drop(s);
                frame += 1;
                thread::sleep(Duration::from_millis(80));
            }
        });
        Progress {
            state,
            handle: Some(handle),
        }
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        crate::runtime::hook(None);
    }
}
