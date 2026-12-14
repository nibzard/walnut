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

    pub fn cover(&mut self, db: &Connection, tables: &[String]) -> Result<()> {
        for name in tables {
            if !self.covered.insert(name.to_lowercase()) {
                continue;
            }
            let found: Option<(String, bool)> = db
                .query_row(
                    "SELECT name,wr FROM pragma_table_list WHERE schema='main' AND type='table' AND name=? COLLATE NOCASE AND name NOT GLOB '_*' AND name NOT GLOB 'sqlite_*'",
                    [name],
                    |r| Ok((r.get(0)?, r.get(1)?)),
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
        if (!self.destructive
            && !table.eq_ignore_ascii_case("fs_entries")
            && !table.eq_ignore_ascii_case("fs_blobs"))
            || table.eq_ignore_ascii_case("outbox")
        {
            db.execute_batch(&format!("CREATE TEMP TRIGGER {prefix}{i}_guard BEFORE DELETE ON main.{t} BEGIN SELECT raise(ABORT,'delete denied'); END"))?;
        }
        if without {
            return Ok(());
        }
        let cols = db.column::<String>("SELECT name FROM pragma_table_info(?)", [table])?;
        let Some(rowid) = ["rowid", "_rowid_", "oid"]
            .into_iter()
            .find(|alias| !cols.iter().any(|c| c.eq_ignore_ascii_case(alias)))
        else {
            return Ok(());
        };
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
        let delete = literal(&format!("DELETE FROM {t} WHERE {rowid} = "));
        let insert = literal(&format!(
            "INSERT INTO {t} ({rowid}, {}) VALUES (",
            names.join(", ")
        ));
        let update = literal(&format!("UPDATE {t} SET "));
        for (op, expr) in [
            ("INSERT", format!("{delete} || NEW.{rowid}")),
            (
                "DELETE",
                format!("{insert} || OLD.{rowid} || ',' || {values} || ')'"),
            ),
            (
                "UPDATE",
                format!(
                    "{update} || {sets} || ', {rowid} = ' || OLD.{rowid} || ' WHERE {rowid} = ' || NEW.{rowid}"
                ),
            ),
        ] {
            db.execute_batch(&format!("CREATE TEMP TRIGGER {prefix}{i}_{op} AFTER {op} ON main.{t} BEGIN INSERT INTO _undo(turn,sql) VALUES({turn},{expr}); END"))?;
        }
        Ok(())
    }
}
