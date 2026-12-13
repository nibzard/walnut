use crate::Result;
use rusqlite::Connection;

pub fn ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
fn literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn old_value(column: &str) -> String {
    format!(
        "CASE WHEN typeof(OLD.{column})='text' AND instr(OLD.{column},char(0))>0 THEN 'CAST(' || quote(CAST(OLD.{column} AS BLOB)) || ' AS TEXT)' ELSE quote(OLD.{column}) END"
    )
}

pub fn clear(db: &Connection) -> Result<()> {
    let names = db
        .prepare(
            "SELECT name FROM sqlite_temp_schema WHERE type='trigger' AND name GLOB '_undo_*'",
        )?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for name in names {
        db.execute_batch(&format!("DROP TRIGGER temp.{}", ident(&name)))?;
    }
    Ok(())
}

pub fn install(db: &Connection, turn: i64, destructive: bool) -> Result<String> {
    clear(db)?;
    let prefix: String = db.query_row("SELECT '_undo_'||hex(randomblob(16))||'_'", [], |r| {
        r.get(0)
    })?;
    let mut stmt=db.prepare("SELECT name,wr FROM pragma_table_list WHERE schema='main' AND type='table' AND name NOT GLOB '_*' AND name NOT GLOB 'sqlite_*'")?;
    for (i, pair) in stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))?
        .enumerate()
    {
        let (table, without) = pair?;
        let t = ident(&table);
        if !destructive || table.eq_ignore_ascii_case("outbox") {
            db.execute_batch(&format!("CREATE TEMP TRIGGER {prefix}{i}_guard BEFORE DELETE ON main.{t} BEGIN SELECT raise(ABORT,'delete denied'); END"))?;
        }
        if without {
            continue;
        }
        let cols = db
            .prepare("SELECT name FROM pragma_table_info(?)")?
            .query_map([&table], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let Some(rowid) = ["rowid", "_rowid_", "oid"]
            .into_iter()
            .find(|alias| !cols.iter().any(|c| c.eq_ignore_ascii_case(alias)))
        else {
            continue;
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
    }
    Ok(prefix)
}
