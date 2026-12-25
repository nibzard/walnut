// ABOUTME: Run approved queries on imported files in an isolated database.
// ABOUTME: Record each result and resume work after an owner answers.
use crate::{Result, artifact, sandbox, sha256, store::Query, terminal::Output};
use rusqlite::{Connection, OptionalExtension, params};

pub const USAGE: &str = "walnut routine load NAME PATH.sql
walnut routine preview NAME SAMPLE_ID
walnut routine enable NAME SAMPLE_ID GLOB
walnut routine pause NAME
walnut routine list | receipt ID | answer ID TEXT | replace ID FILE_ID | retry ID
The sample is an imported CSV artifact. Review the query before enabling it.";

pub fn installed(db: &Connection) -> Result<bool> {
    Ok(db.scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='_routines' AND type='table')",
        [],
    )?)
}

pub fn imported(db: &Connection, id: i64) -> Result<()> {
    if installed(db)? {
        db.execute(
            "INSERT INTO _routine_events(routine,artifact,filename,digest)
          SELECT r.id,a.id,a.name,a.digest FROM _routines r CROSS JOIN _artifacts a
          WHERE a.id=? AND a.format='csv' AND r.enabled AND a.name GLOB r.pattern
          ON CONFLICT(routine,digest) DO NOTHING",
            [id],
        )?;
    }
    Ok(())
}

fn evaluate(bytes: &[u8], query: &str, answer: Option<&str>) -> Result<String> {
    let mut db = Connection::open_in_memory()?;
    db.execute_batch(
        "CREATE TABLE _inputs(table_name,artifact_id,headings);
        CREATE TABLE _config(k,v);
        CREATE TABLE response(answer TEXT);",
    )?;
    db.execute("INSERT INTO response VALUES(?)", [answer])?;
    artifact::routine_input(&db, bytes)?;
    sandbox::typed_query(&mut db, query, "[]", 256 * 1024)
}

fn pause(db: &Connection, name: &str) -> Result<()> {
    db.execute("UPDATE _routine_events SET state='cancelled',finished=unixepoch()
        WHERE state IN ('queued','waiting') AND routine IN (SELECT id FROM _routines WHERE name=? AND enabled)",[name])?;
    db.execute(
        "UPDATE _routines SET enabled=0 WHERE name=? AND enabled",
        [name],
    )?;
    Ok(())
}

pub fn command(db: &mut Connection, args: &[&str]) -> Result<()> {
    db.execute_batch(include_str!("../sql/routines.sql"))?;
    match args {
        ["load", name, path] => {
            use std::io::Read;
            let mut query = String::new();
            std::fs::File::open(path)?
                .take(64001)
                .read_to_string(&mut query)?;
            if query.len() > 64000 || query.trim().is_empty() {
                return Err("select a SQL file of 1–64000 bytes".into());
            }
            db.execute(
                "INSERT INTO skills VALUES(?,'routine',?)",
                params![name, query],
            )?;
        }
        ["retry", id] => {
            let changed = db.execute(
                "UPDATE _routine_events SET state='queued',finished=NULL
                 WHERE id=? AND state='failed' AND attempts<3
                 AND routine IN (SELECT id FROM _routines WHERE enabled)",
                [id.parse::<i64>()?],
            )?;
            if changed == 0 {
                return Err("select a failed run with fewer than three attempts".into());
            }
        }
        [op @ ("preview" | "enable"), name, id, tail @ ..]
            if tail.len() == usize::from(*op == "enable") =>
        {
            let tx = db.immediate()?;
            let query: String = tx
                .scalar(
                    "SELECT body FROM skills WHERE skill=? AND section='routine'",
                    [name],
                )
                .optional()?
                .ok_or("save a SELECT in the skill's routine section first")?;
            let id = id.parse::<i64>()?;
            let (bytes, headers, digest): (Vec<u8>, String, String) = tx
                .tuple("SELECT content,headings,digest FROM _artifacts a JOIN _inputs i ON a.id=i.artifact_id
                        WHERE a.format='csv' AND a.id=?", [id])
                .optional()?.ok_or("select an imported CSV artifact")?;
            let result = evaluate(&bytes, &query, None)?;
            let rev = sha256(&query);
            println!(
                "{}",
                crate::terminal::show(&format!("{name} {rev} {headers}\n{query}\n{result}"))
            );
            if let [pattern] = tail {
                if pattern.is_empty() || pattern.len() > 256 {
                    return Err("use a filename pattern of 1–256 bytes".into());
                }
                if !tx.scalar::<bool>("SELECT EXISTS(SELECT 1 FROM _routine_previews WHERE name=? AND artifact=? AND digest=? AND revision=?)",params![name,id,digest,rev])? {
                    return Err("preview this revision and sample first".into())
                }
                if tx.scalar::<bool>("SELECT EXISTS(SELECT 1 FROM _routines WHERE enabled AND name=? AND pattern=? AND revision=? AND headings=?)",params![name,pattern,rev,headers])? {
                    return Ok(())
                }
                pause(&tx, name)?;
                tx.execute("INSERT INTO _routines(name,pattern,query,revision,headings,enabled) VALUES(?,?,?,?,?,1)",params![name,pattern,query,rev,headers])?;
            } else {
                tx.execute(
                    "INSERT OR REPLACE INTO _routine_previews VALUES(?,?,?,?)",
                    params![name, id, digest, rev],
                )?;
            }
            tx.commit()?;
        }
        ["pause", name] => {
            let tx = db.immediate()?;
            pause(&tx, name)?;
            tx.commit()?;
        }
        ["list"] | [] => {
            Output::Table.show(db, "SELECT * FROM walnut_capabilities", [])?;
            Output::Table.show(
                db,
                "SELECT * FROM walnut_tasks ORDER BY id DESC LIMIT 50",
                [],
            )?;
        }
        ["receipt", id] => Output::Table.show(
            db,
            "SELECT * FROM walnut_runs WHERE id=?",
            [id.parse::<i64>()?],
        )?,
        ["answer", id, words @ ..] if !words.is_empty() => {
            let answer = words.join(" ");
            if db.execute("UPDATE _routine_events SET answer=?1,state=CASE WHEN ?1='skip' THEN 'skipped' ELSE 'queued' END,
              finished=CASE WHEN ?1='skip' THEN unixepoch() END WHERE id=?2 AND state='waiting'
              AND (?1='skip' OR needs_file=0)",params![answer,id.parse::<i64>()?])?==0{
                return Err("select a waiting task. For missing columns use replace or answer ID skip".into())
            }
        }
        ["replace", id, file] => {
            let tx = db.immediate()?;
            let id = id.parse::<i64>()?;
            let file = file.parse::<i64>()?;
            let routine: i64 = tx.scalar(
                "SELECT routine FROM _routine_events WHERE id=? AND state='waiting' AND needs_file=1",
                [id],
            )?;
            tx.execute("INSERT INTO _routine_events(routine,artifact,filename,digest)
                SELECT r.id,a.id,a.name,a.digest FROM _routines r JOIN _artifacts a JOIN _inputs i ON i.artifact_id=a.id
                WHERE r.id=? AND r.enabled AND a.id=? AND a.format='csv' AND a.name GLOB r.pattern AND i.headings=r.headings
                ON CONFLICT(routine,digest) DO NOTHING",[routine,file])?;
            if !tx.scalar::<bool>("SELECT EXISTS(SELECT 1 FROM _routine_events e JOIN _routines r ON r.id=e.routine JOIN _inputs i ON i.artifact_id=e.artifact WHERE e.routine=? AND e.artifact=? AND i.headings=r.headings AND e.id<>?)",[routine,file,id])?{
                return Err("use a matching file with the approved headings".into())
            }
            tx.execute("UPDATE _routine_events SET state='replaced',answer=?,finished=unixepoch() WHERE id=?",[file,id])?;
            tx.commit()?;
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

pub fn tick(db: &mut Connection) -> Result<()> {
    if !installed(db)? {
        return Ok(());
    }
    for _ in 0..32 {
        let tx = db.immediate()?;
        let Some(id) = tx
            .scalar::<i64>(
                "SELECT id FROM _routine_events WHERE state='queued' ORDER BY id LIMIT 1",
                [],
            )
            .optional()?
        else {
            break;
        };
        let (query, expected, answer, name): (String, String, Option<String>, String) = tx.tuple(
            "SELECT query,headings,answer,name FROM _routine_events e
             JOIN _routines r ON e.routine=r.id WHERE e.id=?",
            [id],
        )?;
        let input: Option<(Vec<u8>, String)> = tx
            .tuple(
                "SELECT content,headings FROM _routine_events e
             JOIN _artifacts a ON a.id=e.artifact AND a.digest=e.digest
             JOIN _inputs i ON i.artifact_id=a.id WHERE e.id=?",
                [id],
            )
            .optional()?;
        let needs_file = input
            .as_ref()
            .is_some_and(|(_, headings)| *headings != expected);
        let mut result = None;
        let (state, detail) = match input {
            None => ("cancelled", Some("Input removed".to_string())),
            Some((_, actual)) if expected != actual => (
                "waiting",
                Some(format!(
                    "Expected headings {expected}, received {actual}. Replace the file or skip."
                )),
            ),
            Some((bytes, _)) => match evaluate(&bytes, &query, answer.as_deref()) {
                Err(e) => ("failed", Some(e.to_string())),
                Ok(json) => {
                    let count: i64 = tx.scalar("SELECT json_array_length(?,'$.rows')", [&json])?;
                    let question: Option<String> = tx.scalar(
                        "SELECT CASE WHEN json_extract(?1,'$.columns[0]')='question'
                         AND json_type(?1,'$.rows[0][0]')='text'
                         THEN nullif(trim(json_extract(?1,'$.rows[0][0]')),'') END",
                        [&json],
                    )?;
                    result = Some(json);
                    if question.is_some() {
                        ("waiting", question)
                    } else if count == 0 {
                        ("quiet", None)
                    } else {
                        ("alert", None)
                    }
                }
            },
        };
        tx.execute(
            "UPDATE _routine_events SET state=?,detail=?,result=?,needs_file=?,
             finished=unixepoch(),attempts=attempts+1 WHERE id=?",
            params![state, detail, result, needs_file, id],
        )?;
        tx.execute(
            "INSERT INTO _routine_attempts(event,attempt,state,detail,answer,result)
             SELECT id,attempts,state,detail,answer,result FROM _routine_events WHERE id=?",
            [id],
        )?;
        tx.commit()?;
        if matches!(state, "alert" | "waiting" | "failed") {
            println!(
                "Routine {id} {} {state}: {}",
                crate::terminal::show(&name),
                crate::terminal::show(detail.as_deref().or(result.as_deref()).unwrap_or_default())
            );
        }
    }
    Ok(())
}
