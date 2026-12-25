use crate::store::Query;
use crate::undo::ident;
use crate::{Result, store, terminal::Output};
use calamine::{DataRef, Reader, Xlsx};
use deser::Serialize;
use rusqlite::{Connection, params, params_from_iter, types::Value};
use std::{
    borrow::Cow,
    fs::File,
    io::{Cursor, Read, Write},
    path::Path,
};

const LIMIT: usize = 8_000_000;
const FORMATS: &[&str] = &[
    "csv", "xlsx", "txt", "md", "json", "xml", "html", "svg", "yaml", "yml", "toml", "log", "py",
    "sql",
];
const MAX_BLOCKS: usize = 8;
const RECENT: usize = 10;
const MIN_ROWS: usize = 10;
const MAX_ROWS: usize = 20_001;
const DELIMITERS: &[u8] = b"\t;|,";
pub const LIST: &str = "SELECT id AS ID,name AS Name,format AS Format,source_url AS Source FROM _artifacts ORDER BY id DESC LIMIT 50";

pub struct Artifact<'a> {
    pub name: &'a str,
    pub format: &'a str,
    pub content: &'a [u8],
    pub source: Option<&'a str>,
    pub inputs: &'a [i64],
}

impl Artifact<'_> {
    pub fn save(&self, db: &Connection, session: Option<&str>, turn: Option<i64>) -> Result<i64> {
        if self.name.trim().is_empty()
            || self.name.chars().count() > 200
            || self.content.len() > LIMIT
        {
            return Err("use a name of 1–200 characters and content of at most 8 MB".into());
        }
        let digest = crate::sha256(self.content);
        db.execute("INSERT INTO _artifacts(session,turn_id,name,format,content,digest,source_url) VALUES(?,?,?,?,?,?,?)",params![session,turn,self.name,self.format,self.content,digest,self.source])?;
        let id = db.last_insert_rowid();
        for input in self.inputs {
            db.execute(
                "INSERT INTO _provenance VALUES(?,?) ON CONFLICT DO NOTHING",
                [id, *input],
            )?;
        }
        Ok(id)
    }
}

fn table(
    db: &Connection,
    id: i64,
    index: usize,
    mut rows: impl Iterator<Item = Result<Vec<Value>>>,
) -> Result<String> {
    let headings = rows.next().transpose()?.unwrap_or_default();
    let width = headings.len();
    if !(1..=100).contains(&width) {
        return Err("expected 1–100 columns".into());
    }
    let names = headings
        .into_iter()
        .map(|v| match v {
            Value::Text(s) => s,
            Value::Integer(i) => i.to_string(),
            Value::Real(n) => n.to_string(),
            _ => String::new(),
        })
        .collect::<Vec<_>>();
    let name = format!("input_{id}_{index}");
    let columns = (1..=width)
        .map(|i| format!("c{i} ANY"))
        .collect::<Vec<_>>()
        .join(", ");
    db.execute(&format!("CREATE TABLE \"{name}\" ({columns}) STRICT"), [])?;
    db.execute(
        "INSERT INTO _inputs VALUES(?,?,?)",
        params![name, id, deser_json::to_string(&names)?],
    )?;
    let mut stmt = db.prepare(&format!(
        "INSERT INTO {name} VALUES({})",
        vec!["?"; width].join(",")
    ))?;
    for (n, row) in rows.enumerate() {
        let mut row = row?;
        if n >= 20000 || row.len() > width {
            return Err("sheet exceeds 20000 rows or has data beyond its headings".into());
        }
        row.resize(width, Value::Null);
        stmt.execute(params_from_iter(row))?;
    }
    Ok(name)
}

pub fn routine_input(db: &Connection, bytes: &[u8]) -> Result<()> {
    table(db, 1, 1, csv(bytes))?;
    db.execute_batch("ALTER TABLE input_1_1 RENAME TO input")?;
    Ok(())
}

fn csv(data: &[u8]) -> impl Iterator<Item = Result<Vec<Value>>> + '_ {
    use csv_core::ReadRecordResult::*;
    let mut reader = csv_core::Reader::new();
    let mut input = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    let mut buf = vec![0; data.len() + 1];
    let mut ends = [0; 101];
    std::iter::from_fn(move || {
        if matches!(input.first(), Some(b'\r' | b'\n')) {
            input = &input[if input.starts_with(b"\r\n") { 2 } else { 1 }..];
            return Some(Ok(Vec::new()));
        }
        let mut len = 0;
        let mut n = 0;
        loop {
            let (state, read, written, count) =
                reader.read_record(input, &mut buf[len..], &mut ends[n..]);
            let crlf = read > 0 && input[read - 1] == b'\r' && input.get(read) == Some(&b'\n');
            input = &input[read + usize::from(crlf)..];
            len += written;
            n += count;
            match state {
                End => return None,
                InputEmpty => continue,
                Record => {
                    let mut start = 0;
                    return Some(
                        ends[..n]
                            .iter()
                            .map(|&end| {
                                let field = std::str::from_utf8(&buf[start..end])?;
                                start = end;
                                Ok(Value::Text(field.into()))
                            })
                            .collect(),
                    );
                }
                _ => return Some(Err("CSV exceeds column or size limit".into())),
            }
        }
    })
}

fn timestamp(value: &str) -> String {
    let mut text = value.trim_end_matches('Z').replace('T', " ");
    if let Some((whole, fraction)) = text.split_once('.') {
        let digits = fraction.trim_end_matches('0');
        text = if digits.is_empty() {
            whole.to_owned()
        } else {
            format!("{whole}.{digits:0<6}")
        };
    }
    text
}

fn elapsed(days: f64) -> String {
    use std::fmt::Write as _;
    if !(-999_999_999.0..1_000_000_000.0).contains(&days) {
        return "#VALUE!".into();
    }
    let ms = (days * 86_400_000.0).round_ties_even() as i64;
    let days = ms.div_euclid(86_400_000);
    let time = ms.rem_euclid(86_400_000);
    let mut text = match days {
        0 => String::new(),
        1 | -1 => format!("{days} day, "),
        _ => format!("{days} days, "),
    };
    let (hour, minute, second) = (time / 3_600_000, time / 60_000 % 60, time / 1000 % 60);
    write!(text, "{hour}:{minute:02}:{second:02}").unwrap();
    if time % 1000 != 0 {
        write!(text, ".{:03}000", time % 1000).unwrap();
    }
    text
}

fn cell(value: &DataRef<'_>, heading: bool, is_1904: bool) -> Value {
    match value {
        DataRef::Empty => Value::Null,
        DataRef::Int(n) => Value::Integer(*n),
        DataRef::Float(n) if n.fract() == 0. && n.abs() < 9_007_199_254_740_992. => {
            Value::Integer(*n as i64)
        }
        DataRef::Float(n) => Value::Real(*n),
        DataRef::Bool(b) if heading => Value::Text(if *b { "True" } else { "False" }.into()),
        DataRef::Bool(b) => Value::Integer(i64::from(*b)),
        DataRef::DateTimeIso(s) => Value::Text(timestamp(s)),
        DataRef::String(s) | DataRef::DurationIso(s) => Value::Text(s.clone()),
        DataRef::SharedString(s) => Value::Text(s.to_string()),
        DataRef::Error(e) => Value::Text(e.to_string()),
        DataRef::DateTime(d) if d.is_duration() => Value::Text(elapsed(d.as_f64())),
        DataRef::DateTime(d) => {
            let serial = d.as_f64();
            let days = serial + if is_1904 { 1462.0 } else { 0.0 };
            let Some(date) = (-700_000.0..3_000_000.0)
                .contains(&serial)
                .then(|| {
                    let shifted = if days >= 60.0 { days } else { days + 1.0 };
                    jiff::civil::datetime(1899, 12, 30, 0, 0, 0, 0)
                        .checked_add(
                            jiff::Span::new().milliseconds((shifted * 86_400_000.0).round() as i64),
                        )
                        .ok()
                })
                .flatten()
                .filter(|date| (1..=9999).contains(&date.year()))
            else {
                return Value::Text("#VALUE!".into());
            };
            Value::Text(
                if (0.0..1.0).contains(&serial) && (serial * 86_400_000.0).round() < 86_400_000.0 {
                    timestamp(&date.time().to_string())
                } else {
                    timestamp(&date.to_string())
                },
            )
        }
    }
}

fn workbook(db: &Connection, id: i64, data: &[u8]) -> Result<Vec<String>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data))?;
    let mut remaining = 32_000_000u64;
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let size = std::io::copy(&mut entry.take(remaining + 1), &mut std::io::sink())?;
        remaining = remaining
            .checked_sub(size)
            .ok_or("expanded workbook exceeds 32 MB")?;
    }
    let mut book = Xlsx::new(Cursor::new(data))?;
    let sheets = book.sheet_names();
    if sheets.len() > 20 {
        return Err("workbook exceeds 20 sheets".into());
    }
    let is_1904 = book.has_1904_epoch();
    let mut tables = Vec::new();
    for (i, sheet) in sheets.iter().enumerate() {
        let mut reader = book.worksheet_cells_reader(sheet)?;
        let mut rows: Vec<Vec<Value>> = Vec::new();
        while let Some(c) = reader.next_cell()? {
            let (r, col) = c.get_position();
            if r > 20000 || col >= 100 {
                return Err("sheet exceeds 20000 rows or 100 columns".into());
            }
            let (r, col) = (r as usize, col as usize);
            if rows.len() <= r {
                rows.resize_with(r + 1, Vec::new)
            }
            let row = &mut rows[r];
            if row.len() <= col {
                row.resize(col + 1, Value::Null)
            }
            row[col] = cell(c.get_value(), r == 0, is_1904);
        }
        tables.push(table(db, id, i + 1, rows.into_iter().map(Ok))?);
    }
    Ok(tables)
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub struct Attachment {
    name: String,
    format: String,
    data: Vec<u8>,
}

impl Attachment {
    pub fn load(path: &str) -> Result<Self> {
        let path = Path::new(path);
        let format = extension(path);
        if !FORMATS.contains(&format.as_str()) {
            return Err("use CSV, XLSX, Markdown, plain text, JSON, XML, HTML, SVG, YAML, TOML, log, Python, or SQL".into());
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("invalid filename")?;
        let mut data = Vec::new();
        File::open(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut data)?;
        if data.len() > LIMIT {
            return Err("file exceeds 8 MB".into());
        }
        Ok(Self {
            name: name.into(),
            format,
            data,
        })
    }

    pub fn save(self, tx: &Connection) -> Result<String> {
        let saved = self.keep(tx, None)?;
        let mut result = vec![saved.id.to_string()];
        result.extend(saved.tables);
        Ok(result.join("\t"))
    }

    fn keep(self, tx: &Connection, pasted: Option<(&str, i64)>) -> Result<Saved> {
        use crate::undo::{FS, literal, record, track};
        let Self { name, format, data } = self;
        let turn = match pasted {
            None => crate::undo::owner_turn(tx, &format!("import {name}"))?,
            Some((_, turn)) => turn,
        };
        let id = Artifact {
            name: &name,
            format: &format,
            content: &data,
            source: None,
            inputs: &[],
        }
        .save(
            tx,
            pasted.map(|(session, _)| session),
            pasted.map(|(_, turn)| turn),
        )?;
        record(tx, turn, &format!("DELETE FROM _artifacts WHERE id={id}"))?;
        let path = match pasted {
            None => format!("/{name}"),
            Some(_) => free_path(tx, &name, id)?,
        };
        track(tx, turn, &FS, |tx| {
            crate::wasm::vfs::write_bytes(tx, &path, &data)
        })?;
        let tables = match format.as_str() {
            "csv" => vec![table(tx, id, 1, csv(&data))?],
            "xlsx" => workbook(tx, id, &data)?,
            _ => Vec::new(),
        };
        for tbl in &tables {
            record(
                tx,
                turn,
                &format!("DELETE FROM _inputs WHERE table_name={}", literal(tbl)),
            )?;
            record(tx, turn, &format!("DROP TABLE IF EXISTS {}", ident(tbl)))?;
        }
        crate::routine::imported(tx, id)?;
        Ok(Saved { id, path, tables })
    }
}

pub struct Saved {
    pub id: i64,
    pub path: String,
    pub tables: Vec<String>,
}

fn free_path(tx: &Connection, name: &str, id: i64) -> Result<String> {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut n = 0;
    loop {
        let suffix = match n {
            0 => String::new(),
            1 => format!("-{id}"),
            n => format!("-{id}-{n}"),
        };
        let candidate = format!("/{stem}{suffix}.{ext}");
        if !tx.scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM fs_entries WHERE path=?1)",
            [&candidate],
        )? {
            return Ok(candidate);
        }
        n += 1;
    }
}

fn row_label(count: i64) -> String {
    format!("{count} {}", if count == 1 { "row" } else { "rows" })
}

fn pasted_name(label: &str) -> Option<&'static str> {
    let extension = label.rsplit_once('.')?.1.to_ascii_lowercase();
    let format = FORMATS.iter().copied().find(|known| *known == extension)?;
    (label.len() <= 200
        && !label.starts_with('.')
        && label.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '+' | '(' | ')' | '#' | '@')
        }))
    .then_some(format)
}

fn fence(line: &str) -> Option<(usize, &str)> {
    let indent =
        usize::from(line.starts_with('\t')) * 4 + line.chars().take_while(|c| *c == ' ').count();
    let line = line.trim();
    let count = line.chars().take_while(|c| *c == '`').count();
    (indent < 4 && count >= 3).then(|| (count, &line[count..]))
}

struct Open {
    name: String,
    format: &'static str,
    count: usize,
    line: usize,
    content: usize,
}

pub struct Paste<'a> {
    parts: Vec<(&'a str, Option<usize>)>,
    blocks: Vec<(String, &'static str, Cow<'a, str>)>,
    tables: usize,
    pub open: Option<(String, usize)>,
}

pub fn split(text: &str) -> Paste<'_> {
    let mut paste = Paste {
        parts: Vec::new(),
        blocks: Vec::new(),
        tables: 0,
        open: None,
    };
    let mut code = 0;
    let mut open: Option<Open> = None;
    let (mut plain, mut at, mut lines) = (0, 0, Vec::new());
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let Some((count, rest)) = fence(line) else {
            if code == 0 && open.is_none() {
                lines.push((start, at));
            }
            continue;
        };
        if let Some(block) = &open
            && rest.is_empty()
            && count >= block.count
        {
            let (format, line, content) = (block.format, block.line, block.content);
            paste.parts.push((&text[plain..line], None));
            paste.parts.push(("", Some(paste.blocks.len())));
            paste.blocks.push((
                std::mem::take(&mut open.as_mut().unwrap().name),
                format,
                Cow::Borrowed(&text[content..start]),
            ));
            open = None;
            plain = at;
        } else if open.is_none() {
            if code > 0 {
                if rest.is_empty() && count >= code {
                    code = 0;
                }
            } else {
                flush(&mut paste, text, &mut lines, &mut plain);
                if let Some(format) = pasted_name(rest) {
                    open = Some(Open {
                        name: rest.to_owned(),
                        format,
                        count,
                        line: start,
                        content: at,
                    });
                } else {
                    code = count;
                }
            }
        }
    }
    flush(&mut paste, text, &mut lines, &mut plain);
    paste.open = open.map(|block| (block.name, block.count));
    if !paste.blocks.is_empty() || paste.open.is_some() {
        paste.parts.push((&text[plain..], None));
    }
    paste
}

fn flush<'a>(
    paste: &mut Paste<'a>,
    text: &'a str,
    lines: &mut Vec<(usize, usize)>,
    plain: &mut usize,
) {
    let (mut buf, mut ends) = (Vec::new(), [0; 101]);
    while paste.blocks.len() < MAX_BLOCKS {
        let Some((first, last, delimiter, rule)) = tabular(lines, text, &mut buf, &mut ends) else {
            break;
        };
        let csv = csv_text(
            text,
            &lines[first..last],
            delimiter,
            rule.map(|index| index - first),
            &mut buf,
            &mut ends,
        );
        let used: usize = paste
            .blocks
            .iter()
            .map(|(_, _, content)| content.len())
            .sum();
        if used + csv.len() > LIMIT {
            break;
        }
        paste.parts.push((&text[*plain..lines[first].0], None));
        paste.parts.push(("", Some(paste.blocks.len())));
        paste.tables += 1;
        paste.blocks.push((
            format!("table-{}.csv", paste.tables),
            "csv",
            Cow::Owned(csv),
        ));
        *plain = lines[last - 1].1;
        lines.drain(..last);
    }
    lines.clear();
}

fn tabular(
    lines: &[(usize, usize)],
    text: &str,
    buf: &mut Vec<u8>,
    ends: &mut [usize; 101],
) -> Option<(usize, usize, u8, Option<usize>)> {
    let mut first = 0;
    while first < lines.len() {
        let head = &text[lines[first].0..lines[first].1];
        if head.trim_start().starts_with(['{', '[']) {
            first += 1;
            continue;
        }
        let found = DELIMITERS.iter().copied().find_map(|delimiter| {
            run(lines, text, first, delimiter, buf, ends).map(|run| (delimiter, run))
        });
        let Some((delimiter, run)) = found else {
            first += 1;
            continue;
        };
        let rows = run.last - first - usize::from(run.rule.is_some());
        if run.refused || !run.solid || rows > MAX_ROWS {
            first = run.last;
        } else if rows >= MIN_ROWS {
            return Some((first, run.last, delimiter, run.rule));
        } else {
            first += 1;
        }
    }
    None
}

struct Run {
    last: usize,
    rule: Option<usize>,
    rows: usize,
    solid: bool,
    spaced: usize,
    refused: bool,
}

fn run(
    lines: &[(usize, usize)],
    text: &str,
    first: usize,
    delimiter: u8,
    buf: &mut Vec<u8>,
    ends: &mut [usize; 101],
) -> Option<Run> {
    let head = &text[lines[first].0..lines[first].1];
    if delimiter == b'|' && !head.trim_start().starts_with('|') {
        return None;
    }
    let Cells::Row(columns) = width(head, delimiter, buf, ends) else {
        return None;
    };
    let mut run = Run {
        last: first + 1,
        rule: None,
        rows: 1,
        solid: ends[0] != 0,
        spaced: usize::from(delimiter == b';' && spaced(head, ';')),
        refused: false,
    };
    while run.last < lines.len() {
        let line = &text[lines[run.last].0..lines[run.last].1];
        if delimiter == b'|' && run.last == first + 1 && alignment(line) {
            run.rule = Some(run.last);
            run.last += 1;
            continue;
        }
        match width(line, delimiter, buf, ends) {
            Cells::Row(count) if count == columns => {
                run.solid |= ends[0] != 0;
                run.rows += 1;
                run.spaced += usize::from(delimiter == b';' && spaced(line, ';'));
                run.last += 1;
                continue;
            }
            Cells::Other => run.refused = raw(line, delimiter) == Some(columns),
            Cells::Refused => run.refused = true,
            Cells::Row(_) => {}
        }
        break;
    }
    run.refused |= delimiter == b';' && run.spaced == run.rows;
    Some(run)
}

enum Cells {
    Row(usize),
    Other,
    Refused,
}

fn width(line: &str, delimiter: u8, buf: &mut Vec<u8>, ends: &mut [usize; 101]) -> Cells {
    use csv_core::ReadRecordResult::*;
    if !line.contains(delimiter as char) {
        return Cells::Other;
    }
    if delimiter == b',' {
        let plain = unquoted(line);
        if spaced(&plain, ',') {
            return Cells::Other;
        }
        if grouped(&plain) {
            return Cells::Refused;
        }
    }
    let Some(body) = body(line, delimiter) else {
        return Cells::Other;
    };
    let mut reader = csv_core::ReaderBuilder::new().delimiter(delimiter).build();
    buf.clear();
    buf.resize(body.len() + 1, 0);
    let (mut state, mut written, mut count) = (InputEmpty, 0, 0);
    for input in [body.as_bytes(), b"\n"] {
        let (next, _, more, cells) =
            reader.read_record(input, &mut buf[written..], &mut ends[count..]);
        (state, written, count) = (next, written + more, count + cells);
        if state != InputEmpty {
            break;
        }
    }
    match state {
        Record if (2..=100).contains(&count) => Cells::Row(count),
        InputEmpty => Cells::Refused,
        _ => Cells::Other,
    }
}

fn body(line: &str, delimiter: u8) -> Option<&str> {
    let line = line.trim_end_matches(['\r', '\n']);
    let body = if delimiter == b'\t' {
        line.trim_end()
    } else {
        line.trim()
    };
    let body = match delimiter {
        b'\t' => body,
        b'|' => body.trim_matches('|').trim(),
        _ => body
            .strip_suffix(delimiter as char)
            .unwrap_or(body)
            .trim_end(),
    };
    (!body.is_empty()).then_some(body)
}

fn raw(line: &str, delimiter: u8) -> Option<usize> {
    Some(body(line, delimiter)?.split(delimiter as char).count())
}

fn unquoted(line: &str) -> String {
    let mut quoted = false;
    line.chars()
        .filter(|c| match c {
            '"' => {
                quoted = !quoted;
                false
            }
            _ => !quoted,
        })
        .collect()
}

fn spaced(plain: &str, delimiter: char) -> bool {
    plain
        .match_indices(delimiter)
        .any(|(at, _)| plain[at + 1..].starts_with([' ', '\t']))
}

fn grouped(plain: &str) -> bool {
    let plain = plain.as_bytes();
    (1..plain.len()).any(|at| {
        let before = plain[..at]
            .iter()
            .rev()
            .take_while(|byte| byte.is_ascii_digit() || **byte == b'.')
            .count();
        let after = plain[at + 1..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        plain[at] == b','
            && before > 0
            && plain
                .get(at - before - 1)
                .is_none_or(u8::is_ascii_whitespace)
            && (2..=3).contains(&after)
    })
}

fn alignment(line: &str) -> bool {
    let cells: Vec<&str> = line
        .trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect();
    line.contains('|')
        && cells
            .iter()
            .all(|cell| cell.contains('-') && cell.chars().all(|c| c == '-' || c == ':'))
}

fn csv_text(
    text: &str,
    lines: &[(usize, usize)],
    delimiter: u8,
    rule: Option<usize>,
    buf: &mut Vec<u8>,
    ends: &mut [usize; 101],
) -> String {
    let mut out = String::new();
    for (index, (start, end)) in lines.iter().enumerate() {
        if Some(index) == rule {
            continue;
        }
        let Cells::Row(cells) = width(&text[*start..*end], delimiter, buf, ends) else {
            continue;
        };
        let mut from = 0;
        for (position, stop) in ends[..cells].iter().enumerate() {
            if position > 0 {
                out.push(',');
            }
            let value = std::str::from_utf8(&buf[from..*stop]).unwrap_or_default();
            let value = if delimiter == b'\t' {
                value
            } else {
                value.trim()
            };
            if value.contains([',', '"', '\r', '\n']) {
                out.push('"');
                out.push_str(&value.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(value);
            }
            from = *stop;
        }
        out.push('\n');
    }
    out
}

impl Paste<'_> {
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    fn with(&self, notes: &[String]) -> String {
        let mut text = String::new();
        for (position, (part, index)) in self.parts.iter().enumerate() {
            text.push_str(part);
            if let Some(index) = index {
                text.push_str(&notes[*index]);
                if self.parts[position + 1..]
                    .iter()
                    .any(|(tail, next)| !tail.is_empty() || next.is_some())
                {
                    text.push('\n');
                }
            }
        }
        text
    }
}

#[derive(Serialize)]
struct PastedFile<'a> {
    name: &'a str,
    path: String,
    artifact: i64,
    format: &'static str,
    tables: Vec<String>,
    bytes: usize,
}

pub fn paste(tx: &Connection, session: &str, turn: i64, text: &str) -> Result<Option<String>> {
    let parsed = split(text);
    if parsed.is_empty() {
        return Ok(None);
    }
    if let Some((name, count)) = &parsed.open {
        return Err(
            format!("the file block {name} has no closing line with {count} backticks").into(),
        );
    }
    let size: usize = parsed
        .blocks
        .iter()
        .map(|(_, _, content)| content.len())
        .sum();
    if parsed.blocks.len() > MAX_BLOCKS {
        return Err(format!("one message can hold at most {MAX_BLOCKS} file blocks").into());
    }
    if size > LIMIT {
        return Err("the file blocks of one message need at most 8 MB in total".into());
    }
    crate::runtime::log(tx, session, turn, "paste", &deser_json::to_string(text)?)?;
    let mut notes = Vec::new();
    let mut files = Vec::new();
    for (name, format, content) in &parsed.blocks {
        if *format == "xlsx" {
            return Err(format!(
                "file block {name}: a pasted block holds text only; attach the workbook as a file"
            )
            .into());
        }
        let data = content.replace("\r\n", "\n");
        let bytes = data.len();
        let saved = Attachment {
            name: name.clone(),
            format: format.to_string(),
            data: data.into_bytes(),
        }
        .keep(tx, Some((session, turn)))
        .map_err(|e| format!("file block {name}: {e}"))?;
        let mut detail = format!("{bytes} bytes");
        if let [table] = saved.tables.as_slice() {
            let rows: i64 = tx.scalar(&format!("SELECT count(*) FROM {}", ident(table)), [])?;
            let headings: String =
                tx.scalar("SELECT headings FROM _inputs WHERE table_name=?", [table])?;
            let names: Vec<String> = deser_json::from_str(&headings)?;
            let columns = names
                .iter()
                .enumerate()
                .map(|(i, name)| format!("c{} {name}", i + 1))
                .collect::<Vec<_>>()
                .join(", ");
            detail = format!(
                "CSV table {table} with {}; columns {}",
                row_label(rows),
                crate::local::clip(&columns, 200)
            );
        }
        notes.push(format!(
            "Pasted file: /workspace{} (artifact {}; {detail})",
            saved.path, saved.id
        ));
        files.push(PastedFile {
            name,
            path: saved.path,
            artifact: saved.id,
            format,
            tables: saved.tables,
            bytes,
        });
    }
    crate::runtime::log(
        tx,
        session,
        turn,
        "paste_files",
        &deser_json::to_string(&files)?,
    )?;
    let shown = parsed.with(&notes);
    tx.execute(
        "UPDATE _log SET body=? WHERE id=?",
        params![deser_json::to_string(&shown)?, turn],
    )?;
    Ok(Some(shown))
}

pub fn pasted(db: &Connection) -> Result<Option<String>> {
    let mut items = Vec::new();
    for (path, tables) in db.tuples::<(String, String)>(
        &format!(
            "SELECT f.value->>'path',f.value->>'tables' FROM
               (SELECT id,body FROM _log WHERE kind='paste_files' ORDER BY id DESC LIMIT {RECENT}) p,
               json_each(p.body) f
             WHERE EXISTS(SELECT 1 FROM fs_entries e WHERE e.path=f.value->>'path' AND e.kind='file')
             ORDER BY p.id DESC,f.key LIMIT {RECENT}",
        ),
        [],
    )? {
        let tables: Vec<String> = deser_json::from_str(&tables)?;
        let mut counts = Vec::new();
        for table in &tables {
            if db.scalar::<bool>(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
                [table],
            )? {
                let rows: i64 = db.scalar(&format!("SELECT count(*) FROM {}", ident(table)), [])?;
                counts.push(format!("{table}, {}", row_label(rows)));
            }
        }
        items.push(if counts.is_empty() {
            path
        } else {
            format!("{path} ({})", counts.join("; "))
        });
    }
    Ok((!items.is_empty()).then(|| items.join(", ")))
}

pub fn ingest(db: &mut Connection, path: &str) -> Result<String> {
    let file = Attachment::load(path)?;
    let tx = db.immediate()?;
    let result = file.save(&tx)?;
    tx.commit()?;
    Ok(result)
}

pub fn read(db: &Connection, id: i64) -> Result<Vec<u8>> {
    Ok(db.scalar("SELECT content FROM _artifacts WHERE id=?", [id])?)
}

pub fn command(cmd: &str, args: &[String]) -> Result<()> {
    let mut db = store::open()?;
    match (cmd, args) {
        ("import", paths) if !paths.is_empty() => {
            for path in paths {
                println!("{}", ingest(&mut db, path)?);
            }
        }
        ("artifacts", []) => Output::Raw.show(&db, LIST, [])?,
        ("artifacts", [id]) => Output::Table.show(
            &db,
            "SELECT a.id AS id,a.name AS name,a.format AS format,a.source_url AS url,a.session AS session,a.turn_id AS turn,a.digest AS sha256,a.created_at AS created,(SELECT group_concat(input_id) FROM _provenance WHERE artifact_id=a.id) AS input_ids FROM _artifacts a WHERE id=?",
            [id.parse::<i64>()?],
        )?,
        ("export", [id, path]) => {
            let data = read(&db, id.parse()?)?;
            if matches!(extension(Path::new(path)).as_str(), "html" | "htm" | "svg") {
                eprintln!(
                    "This file can contain active content. Inspect it as text before opening it in a browser."
                )
            }
            crate::workspace::staged(Path::new(path), |file| Ok(file.write_all(&data)?))?
                .0
                .persist_noclobber(path)
                .map_err(|e| std::io::Error::other(e.to_string()))?;
        }
        _ => return Err("usage: walnut <import PATH...|artifacts [ID]|export ID PATH>".into()),
    }
    Ok(())
}

pub fn copy_selected(source: &Connection, dest: &Connection, id: i64) -> Result<()> {
    let (name, format, data): (String, String, Vec<u8>) = source.tuple(
        "SELECT name,format,content FROM _artifacts WHERE id=?",
        [id],
    )?;
    if Path::new(&name).file_name().and_then(|s| s.to_str()) != Some(name.as_str()) {
        return Err("use a plain filename".into());
    }
    Attachment { name, format, data }.save(dest)?;
    Ok(())
}
