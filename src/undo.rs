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

fn old_value(column: &str) -> String {
    format!(
        "CASE WHEN typeof(OLD.{column})='text' AND instr(OLD.{column},char(0))>0 THEN 'CAST(' || quote(CAST(OLD.{column} AS BLOB)) || ' AS TEXT)' ELSE quote(OLD.{column}) END"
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
    destructive: bool,
    tables: &[&str],
    run: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    let mut u = Undo::new(db, turn, destructive)?;
    u.cover(db, tables)?;
    let out = run(db);
    u.reset(db)?;
    out
}

pub struct Undo {
    turn: i64,
    destructive: bool,
    prefix: String,
    covered: std::collections::HashSet<String>,
    next: usize,
}

impl Undo {
    pub fn new(db: &Connection, turn: i64, destructive: bool) -> Result<Self> {
        clear(db)?;
        Ok(Self {
            turn,
            destructive,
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
            let name = name.as_ref();
            if !self.covered.insert(name.to_lowercase()) {
                continue;
            }
            let found = db
                .tuple::<(String, bool)>(
                    "SELECT name,wr FROM pragma_table_list WHERE schema='main' AND type='table' AND name=? COLLATE NOCASE AND name NOT GLOB '_*' AND name NOT GLOB 'sqlite_*'",
                    [name],
                )
                .optional()?;
            if let Some((table, without)) = found {
                self.next += 1;
                self.table(db, self.next, &table, without)?;
            }
        }
        Ok(())
    }

    fn table(&self, db: &Connection, i: usize, table: &str, without: bool) -> Result<()> {
        let (prefix, turn) = (&self.prefix, self.turn);
        let t = ident(table);
        let outbox = table.eq_ignore_ascii_case("outbox");
        if (!self.destructive
            && !table.eq_ignore_ascii_case("fs_entries")
            && !table.eq_ignore_ascii_case("fs_blobs"))
            || outbox
        {
            let denied = if outbox {
                "cannot delete from outbox. A turn can only add a pending delivery with --allow-delivery".to_string()
            } else {
                format!(
                    "cannot delete rows from {table}. Start a new turn with --allow-destructive"
                )
            };
            db.execute_batch(&format!(
                "CREATE TEMP TRIGGER {prefix}{i}_guard BEFORE DELETE ON main.{t} BEGIN SELECT raise(ABORT,{}); END",
                literal(&denied)
            ))?;
        }
        let cols = db.column::<String>("SELECT name FROM pragma_table_info(?)", [table])?;
        let alias = ["rowid", "_rowid_", "oid"]
            .into_iter()
            .find(|alias| !cols.iter().any(|c| c.eq_ignore_ascii_case(alias)))
            .filter(|_| !without);
        let keys = match alias {
            Some(alias) => vec![alias.to_string()],
            None => db.column::<String>(
                "SELECT name FROM pragma_table_info(?) WHERE pk>0 ORDER BY pk",
                [table],
            )?,
        };
        if keys.is_empty() {
            for op in ["INSERT", "UPDATE", "DELETE"] {
                db.execute_batch(&format!("CREATE TEMP TRIGGER {prefix}{i}_{op} BEFORE {op} ON main.{t} BEGIN SELECT raise(ABORT,'undo cannot track this table; add a primary key'); END"))?;
            }
            return Ok(());
        }
        let names = cols.iter().map(|c| ident(c)).collect::<Vec<_>>();
        let values = names
            .iter()
            .map(|c| old_value(c))
            .collect::<Vec<_>>()
            .join(" || ',' || ");
        let sets = names
            .iter()
            .map(|c| format!("{} || {}", literal(&format!("{c} = ")), old_value(c)))
            .collect::<Vec<_>>()
            .join(" || ', ' || ");
        let locate = |side: &str| {
            keys.iter()
                .map(|k| {
                    let k = if alias.is_some() { k.clone() } else { ident(k) };
                    format!("{} || quote({side}.{k})", literal(&format!("{k} = ")))
                })
                .collect::<Vec<_>>()
                .join(" || ' AND ' || ")
        };
        let (insert, restore) = match alias {
            Some(rowid) => (
                format!(
                    "{} || OLD.{rowid} || ',' || {values} || ')'",
                    literal(&format!(
                        "INSERT INTO {t} ({rowid}, {}) VALUES (",
                        names.join(", ")
                    ))
                ),
                format!(", {rowid} = ' || OLD.{rowid} || '"),
            ),
            None => (
                format!(
                    "{} || {values} || ')'",
                    literal(&format!("INSERT INTO {t} ({}) VALUES (", names.join(", ")))
                ),
                String::new(),
            ),
        };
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
