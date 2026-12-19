use crate::Result;
use crate::store::Query;
use rusqlite::{Connection, OptionalExtension};

pub fn ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
pub fn literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

pub fn owner_turn(tx: &Connection, action: &str) -> Result<i64> {
    crate::runtime::log(tx, "owner", 0, "owner", &deser_json::to_string(&action)?)
}

fn value(source: &str, column: &str) -> String {
    format!(
        "CASE WHEN typeof({source}.{column})='text' AND instr({source}.{column},char(0))>0 THEN 'CAST(' || quote(CAST({source}.{column} AS BLOB)) || ' AS TEXT)' ELSE quote({source}.{column}) END"
    )
}

pub fn clear(db: &Connection) -> Result<()> {
    let names = db.column::<String>(
        "SELECT name FROM sqlite_temp_schema WHERE type='trigger' AND name GLOB '_undo_*'",
        [],
    )?;
    for name in names {
        db.execute_batch(&format!("DROP TRIGGER temp.{}", ident(&name)))?;
    }
    Ok(())
}

pub const FS: [&str; 2] = ["fs_blobs", "fs_entries"];

pub fn record(tx: &Connection, turn: i64, sql: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO _undo(turn,sql) VALUES(?,?)",
        rusqlite::params![turn, sql],
    )?;
    Ok(())
}

pub fn track<T>(
    db: &Connection,
    turn: i64,
    tables: &[&str],
    run: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    let mut u = Undo::new(db, turn)?;
    u.cover(db, tables)?;
    let out = run(db);
    u.reset(db)?;
    out
}

fn ordinary(db: &Connection, name: &str) -> Result<Option<(String, bool)>> {
    Ok(db.tuple::<(String, bool)>(
        "SELECT name,wr FROM pragma_table_list WHERE schema='main' AND type='table' AND name=? COLLATE NOCASE AND name NOT GLOB '_*' AND name NOT GLOB 'sqlite_*'",
        [name],
    )
    .optional()?)
}

fn stage(db: &Connection, sql: &str) -> Result<()> {
    db.execute("INSERT INTO temp._undo_stage(sql) VALUES(?)", [sql])?;
    Ok(())
}

pub fn flush(db: &Connection, turn: i64) -> Result<()> {
    db.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS _undo_stage(ord INTEGER PRIMARY KEY, sql TEXT NOT NULL)",
    )?;
    db.execute(
        "INSERT INTO _undo(turn,sql) SELECT ?1,sql FROM temp._undo_stage ORDER BY ord",
        [turn],
    )?;
    db.execute("DELETE FROM temp._undo_stage", [])?;
    Ok(())
}

pub fn discard(db: &Connection) -> Result<()> {
    db.execute_batch("DROP TABLE IF EXISTS temp._undo_stage")?;
    Ok(())
}

pub fn restore(db: &Connection, name: &str) -> Result<()> {
    db.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS _undo_stage(ord INTEGER PRIMARY KEY, sql TEXT NOT NULL)",
    )?;
    let Some((table, without)) = ordinary(db, name)? else {
        return Ok(());
    };
    let shape = Shape::of(db, &table, without)?;
    let part = |kind: &str| {
        db.column::<String>(
            "SELECT sql FROM sqlite_schema WHERE tbl_name=?1 COLLATE NOCASE AND type=?2 AND sql IS NOT NULL ORDER BY name",
            [table.as_str(), kind],
        )
    };
    for sql in part("trigger")? {
        stage(db, &sql)?;
    }
    let name = literal(&table);
    if db.scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='sqlite_sequence')",
        [],
    )? && let Some(seq) = db
        .scalar::<i64>("SELECT seq FROM sqlite_sequence WHERE name=?", [&table])
        .optional()?
    {
        stage(
            db,
            &format!(
                "INSERT INTO sqlite_sequence(name,seq) SELECT {name},{seq} WHERE NOT EXISTS(SELECT 1 FROM sqlite_sequence WHERE name={name})"
            ),
        )?;
        stage(
            db,
            &format!("UPDATE sqlite_sequence SET seq={seq} WHERE name={name}"),
        )?;
    }
    let source = format!("main.{}", shape.quoted);
    db.execute(
        &format!(
            "INSERT INTO temp._undo_stage(sql) SELECT {} FROM {source}",
            shape.insert(&source)
        ),
        [],
    )?;
    for sql in part("index")? {
        stage(db, &sql)?;
    }
    let create: String = db.scalar(
        "SELECT sql FROM sqlite_schema WHERE type='table' AND name=? COLLATE NOCASE",
        [&table],
    )?;
    stage(db, &create)
}

pub fn virtual_table(db: &Connection, name: &str) -> Result<bool> {
    Ok(db.scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_list WHERE schema='main' AND type='virtual' AND name=?1 COLLATE NOCASE)",
        [name],
    )?)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Content {
    Regular,
    External,
    Contentless(bool),
}

fn setting(arg: &str, key: &str) -> Option<String> {
    let arg = arg.trim();
    let (name, rest) = arg.split_once('=')?;
    let name = name
        .trim()
        .trim_matches(|c| matches!(c, '"' | '`' | '[' | ']'));
    if !name.eq_ignore_ascii_case(key) {
        return None;
    }
    let rest = rest.trim();
    let quote = rest.bytes().next()?;
    let bare = !matches!(quote, b'\'' | b'"' | b'`');
    let end = rest[1..]
        .find(quote as char)
        .filter(|_| !bare)
        .map_or(rest.len(), |i| i + 1);
    Some(rest[if bare { 0 } else { 1 }..end].to_string())
}

fn option(args: &str, key: &str) -> Option<String> {
    let bytes = args.as_bytes();
    let (mut quote, mut depth, mut start) = (0u8, 0i32, 0usize);
    for i in 0..=bytes.len() {
        let c = bytes.get(i).copied().unwrap_or(b',');
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
            continue;
        }
        match c {
            b'\'' | b'"' | b'`' => quote = c,
            b'[' => quote = b']',
            b'(' => depth += 1,
            b')' => depth -= 1,
            b',' if depth == 0 => {
                if let Some(value) = setting(&args[start..i], key) {
                    return Some(value);
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    None
}

pub fn keyed(db: &Connection, table: &str) -> Result<bool> {
    Ok(db.scalar::<bool>(
        "SELECT NOT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE lower(name) IN ('rowid','_rowid_','oid'))",
        [table],
    )?)
}

pub fn content(db: &Connection, table: &str) -> Result<Content> {
    let sql: String = db.scalar(
        "SELECT sql FROM sqlite_schema WHERE type='table' AND name=?1 COLLATE NOCASE",
        [table],
    )?;
    let args = sql
        .split_once('(')
        .filter(|(head, _)| head.to_ascii_lowercase().contains("using fts5"))
        .and_then(|(_, rest)| rest.trim_end().strip_suffix(')'))
        .unwrap_or("");
    Ok(match option(args, "content") {
        None => Content::Regular,
        Some(value) if value.is_empty() => {
            Content::Contentless(option(args, "contentless_delete").is_some_and(|v| v == "1"))
        }
        Some(_) => Content::External,
    })
}

pub fn snapshot(db: &Connection, table: &str) -> Result<Option<String>> {
    let shape = Shape::of(db, table, false)?;
    if shape.rowid.is_none() || shape.names.is_empty() {
        return Ok(None);
    }
    let name: String = db.scalar("SELECT '_undo_'||hex(randomblob(8))", [])?;
    let names = shape.names.join(", ");
    db.execute_batch(&format!(
        "DROP TABLE IF EXISTS temp.{name};
        CREATE TEMP TABLE {name} AS SELECT {names} FROM main.{} WHERE 0;
        INSERT INTO temp.{name}(rowid,{names}) SELECT rowid,{names} FROM main.{}",
        shape.quoted, shape.quoted
    ))?;
    let filled = shape
        .names
        .iter()
        .map(|c| format!("{c} IS NOT NULL"))
        .collect::<Vec<_>>()
        .join(" OR ");
    let readable: bool = db.scalar(
        &format!(
            "SELECT NOT EXISTS(SELECT 1 FROM temp.{name}) OR EXISTS(SELECT 1 FROM temp.{name} WHERE {filled})"
        ),
        [],
    )?;
    if !readable {
        db.execute_batch(&format!("DROP TABLE temp.{name}"))?;
    }
    Ok(readable.then_some(name))
}

pub fn rediff(db: &Connection, table: &str, name: &str) -> Result<Vec<String>> {
    let shape = Shape::of(db, table, false)?;
    let (t, s) = (shape.quoted.as_str(), format!("temp.{}", ident(name)));
    let differs = shape
        .names
        .iter()
        .map(|c| format!("t.{c} IS NOT s.{c}"))
        .collect::<Vec<_>>()
        .join(" OR ");
    let sets = shape
        .names
        .iter()
        .map(|c| format!("{} || {}", literal(&format!("{c} = ")), value("s", c)))
        .collect::<Vec<_>>()
        .join(" || ', ' || ");
    Ok(db.column(
        &format!(
            "SELECT {} FROM {s} s WHERE NOT EXISTS(SELECT 1 FROM main.{t} t WHERE t.rowid=s.rowid)
            UNION ALL SELECT {} || {sets} || ' WHERE rowid = ' || s.rowid FROM {s} s JOIN main.{t} t ON t.rowid=s.rowid WHERE {differs}
            UNION ALL SELECT 'DELETE FROM {t} WHERE rowid = ' || t.rowid FROM main.{t} t WHERE NOT EXISTS(SELECT 1 FROM {s} s WHERE s.rowid=t.rowid)",
            shape.insert("s"),
            literal(&format!("UPDATE {t} SET ")),
        ),
        [],
    )?)
}

pub fn forget(db: &Connection, turn: i64, table: &str) -> Result<()> {
    let t = ident(table);
    let starts = [
        format!("INSERT INTO {t} ("),
        format!("DELETE FROM {t}"),
        format!("UPDATE {t} SET"),
        format!("ALTER TABLE {t} "),
    ];
    let ids: Vec<i64> = db
        .tuples::<(i64, String)>("SELECT id,sql FROM _undo WHERE turn=?1", [turn])?
        .into_iter()
        .filter(|(_, sql)| starts.iter().any(|start| sql.starts_with(start)))
        .map(|(id, _)| id)
        .collect();
    if !ids.is_empty() {
        db.execute(
            "DELETE FROM _undo WHERE id IN (SELECT value FROM json_each(?1))",
            [deser_json::to_string(&ids)?],
        )?;
    }
    Ok(())
}

pub fn keep(db: &Connection, turn: i64, kind: &str, name: &str, dropped: &[String]) -> Result<()> {
    let sql = db
        .scalar::<String>(
            "SELECT sql FROM sqlite_schema WHERE type=? AND name=? COLLATE NOCASE",
            [kind, name],
        )
        .optional()?;
    let Some(sql) = sql else {
        return Ok(());
    };
    let owner = db
        .scalar::<String>(
            "SELECT tbl_name FROM sqlite_schema WHERE type='trigger' AND name=?1 COLLATE NOCASE",
            [name],
        )
        .optional()?;
    match owner {
        Some(owner)
            if kind == "trigger" && dropped.iter().any(|d| d.eq_ignore_ascii_case(&owner)) =>
        {
            Ok(())
        }
        _ => record(db, turn, &sql),
    }
}

pub struct Undo {
    turn: i64,
    prefix: String,
    covered: std::collections::HashSet<String>,
    next: usize,
}

impl Undo {
    pub fn new(db: &Connection, turn: i64) -> Result<Self> {
        clear(db)?;
        Ok(Self {
            turn,
            prefix: db.scalar("SELECT '_undo_'||hex(randomblob(16))||'_'", [])?,
            covered: Default::default(),
            next: 0,
        })
    }

    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    pub fn reset(&mut self, db: &Connection) -> Result<()> {
        clear(db)?;
        self.covered.clear();
        Ok(())
    }

    pub fn cover(&mut self, db: &Connection, tables: &[impl AsRef<str>]) -> Result<()> {
        for name in tables {
            let Some((table, without)) = ordinary(db, name.as_ref())? else {
                continue;
            };
            if self.covered.insert(table.to_lowercase()) {
                self.next += 1;
                self.table(db, self.next, &table, without)?;
            }
        }
        Ok(())
    }

    pub fn covers(&self, name: &str) -> bool {
        self.covered.contains(&name.to_lowercase())
    }

    fn table(&self, db: &Connection, i: usize, table: &str, without: bool) -> Result<()> {
        let (prefix, turn) = (&self.prefix, self.turn);
        let t = ident(table);
        if table.eq_ignore_ascii_case("outbox") {
            db.execute_batch(&format!(
                "CREATE TEMP TRIGGER {prefix}{i}_guard BEFORE DELETE ON main.{t} BEGIN SELECT raise(ABORT,{}); END",
                literal("cannot delete from outbox. A turn can only add a pending delivery with --allow-delivery")
            ))?;
        }
        let shape = Shape::of(db, table, without)?;
        if shape.keys.is_empty() {
            for op in ["INSERT", "UPDATE", "DELETE"] {
                db.execute_batch(&format!("CREATE TEMP TRIGGER {prefix}{i}_{op} BEFORE {op} ON main.{t} BEGIN SELECT raise(ABORT,'undo cannot track this table; add a primary key'); END"))?;
            }
            return Ok(());
        }
        let names = &shape.names;
        let sets = names
            .iter()
            .map(|c| format!("{} || {}", literal(&format!("{c} = ")), value("OLD", c)))
            .collect::<Vec<_>>()
            .join(" || ', ' || ");
        let locate = |side: &str| {
            shape
                .keys
                .iter()
                .map(|k| {
                    let k = if shape.rowid.is_some() {
                        k.clone()
                    } else {
                        ident(k)
                    };
                    format!("{} || quote({side}.{k})", literal(&format!("{k} = ")))
                })
                .collect::<Vec<_>>()
                .join(" || ' AND ' || ")
        };
        let insert = shape.insert("OLD");
        let restore = shape
            .rowid
            .as_ref()
            .map(|rowid| format!(", {rowid} = ' || OLD.{rowid} || '"))
            .unwrap_or_default();
        let delete = literal(&format!("DELETE FROM {t} WHERE "));
        let update = literal(&format!("UPDATE {t} SET "));
        for (op, expr) in [
            ("INSERT", format!("{delete} || {}", locate("NEW"))),
            ("DELETE", insert),
            (
                "UPDATE",
                format!(
                    "{update} || {sets} || '{restore} WHERE ' || {}",
                    locate("NEW")
                ),
            ),
        ] {
            db.execute_batch(&format!("CREATE TEMP TRIGGER {prefix}{i}_{op} AFTER {op} ON main.{t} BEGIN INSERT INTO _undo(turn,sql) VALUES({turn},{expr}); END"))?;
        }
        Ok(())
    }
}

struct Shape {
    quoted: String,
    rowid: Option<String>,
    keys: Vec<String>,
    names: Vec<String>,
}

impl Shape {
    fn of(db: &Connection, table: &str, without: bool) -> Result<Self> {
        let cols = db.column::<String>("SELECT name FROM pragma_table_info(?)", [table])?;
        let rowid = ["rowid", "_rowid_", "oid"]
            .into_iter()
            .find(|alias| !cols.iter().any(|c| c.eq_ignore_ascii_case(alias)))
            .filter(|_| !without)
            .map(str::to_string);
        let keys = match &rowid {
            Some(alias) => vec![alias.clone()],
            None => db.column::<String>(
                "SELECT name FROM pragma_table_info(?) WHERE pk>0 ORDER BY pk",
                [table],
            )?,
        };
        Ok(Self {
            quoted: ident(table),
            rowid,
            keys,
            names: cols.iter().map(|c| ident(c)).collect(),
        })
    }

    fn insert(&self, source: &str) -> String {
        let values = self
            .names
            .iter()
            .map(|c| value(source, c))
            .collect::<Vec<_>>()
            .join(" || ',' || ");
        match &self.rowid {
            Some(rowid) => format!(
                "{} || {source}.{rowid} || ',' || {values} || ')'",
                literal(&format!(
                    "INSERT INTO {} ({rowid}, {}) VALUES (",
                    self.quoted,
                    self.names.join(", ")
                ))
            ),
            None => format!(
                "{} || {values} || ')'",
                literal(&format!(
                    "INSERT INTO {} ({}) VALUES (",
                    self.quoted,
                    self.names.join(", ")
                ))
            ),
        }
    }
}
