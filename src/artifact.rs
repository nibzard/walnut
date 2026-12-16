use crate::store::Query;
use crate::{Result, store, terminal::Output};
use calamine::{DataRef, Reader, Xlsx};
use chrono::Datelike;
use rusqlite::{Connection, params, params_from_iter, types::Value};
use std::{
    fs::File,
    io::{Cursor, Read, Write},
    path::Path,
};

const LIMIT: usize = 8_000_000;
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
    text.push_str(&format!(
        "{}:{:02}:{:02}",
        time / 3_600_000,
        time / 60_000 % 60,
        time / 1000 % 60
    ));
    if time % 1000 != 0 {
        text.push_str(&format!(".{:03}000", time % 1000));
    }
    text
}

fn cell(value: &DataRef<'_>, heading: bool) -> Value {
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
            let Some(date) = (-700_000.0..3_000_000.0)
                .contains(&d.as_f64())
                .then(|| d.as_datetime())
                .flatten()
                .filter(|date| (1..=9999).contains(&date.year()))
            else {
                return Value::Text("#VALUE!".into());
            };
            Value::Text(
                if (0.0..1.0).contains(&d.as_f64())
                    && (d.as_f64() * 86_400_000.0).round() < 86_400_000.0
                {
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
    let mut tables = Vec::new();
    for (i, sheet) in sheets.iter().enumerate() {
        let mut reader = book.worksheet_cells_reader(sheet)?;
        let mut rows: Vec<Vec<Value>> = Vec::new();
        while let Some(c) = reader.next_cell()? {
            let (r, col) = c.get_position();
            if r > 20000 || col >= 100 {
                return Err("sheet exceeds 20000 rows or 100 columns".into());
            }
            if rows.len() <= r as usize {
                rows.resize_with(r as usize + 1, Vec::new)
            }
            let row = &mut rows[r as usize];
            if row.len() <= col as usize {
                row.resize(col as usize + 1, Value::Null)
            }
            row[col as usize] = cell(c.get_value(), r == 0);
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
        if !matches!(
            format.as_str(),
            "csv"
                | "xlsx"
                | "txt"
                | "md"
                | "json"
                | "xml"
                | "html"
                | "svg"
                | "yaml"
                | "yml"
                | "toml"
                | "log"
                | "py"
                | "sql"
        ) {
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
        let Self { name, format, data } = self;
        let turn = crate::undo::owner_turn(tx, &format!("import {name}"))?;
        let id = Artifact {
            name: &name,
            format: &format,
            content: &data,
            source: None,
            inputs: &[],
        }
        .save(tx, None, None)?;
        tx.execute(
            "INSERT INTO _undo(turn,sql) VALUES(?,?)",
            params![turn, format!("DELETE FROM _artifacts WHERE id={id}")],
        )?;
        let mut u = crate::undo::Undo::new(tx, turn, true)?;
        u.cover(tx, &["fs_blobs".into(), "fs_entries".into()])?;
        crate::wasm::vfs::write_bytes(tx, &format!("/{name}"), &data)?;
        u.reset(tx)?;
        let mut result = vec![id.to_string()];
        let tables = match format.as_str() {
            "csv" => vec![table(tx, id, 1, csv(&data))?],
            "xlsx" => workbook(tx, id, &data)?,
            _ => Vec::new(),
        };
        for tbl in tables {
            tx.execute(
                "INSERT INTO _undo(turn,sql) VALUES(?,?)",
                params![
                    turn,
                    format!(
                        "DELETE FROM _inputs WHERE table_name={}",
                        crate::undo::literal(&tbl)
                    )
                ],
            )?;
            tx.execute(
                "INSERT INTO _undo(turn,sql) VALUES(?,?)",
                params![
                    turn,
                    format!("DROP TABLE IF EXISTS {}", crate::undo::ident(&tbl))
                ],
            )?;
            result.push(tbl);
        }
        Ok(result.join("\t"))
    }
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
            let parent = Path::new(path).parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let mut file = tempfile::NamedTempFile::new_in(parent)?;
            file.write_all(&data)?;
            file.as_file().sync_all()?;
            file.persist_noclobber(path).map_err(|e| std::io::Error::other(e.to_string()))?;
        }
        _ => return Err("usage: walnut <import PATH...|artifacts [ID]|export ID PATH>".into()),
    }
    Ok(())
}
