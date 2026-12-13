use crate::store::Query;
use crate::{Result, outbox, runtime, store, terminal::Output};
use jiff::{Timestamp, ToSpan, civil::DateTime};
use rusqlite::{Connection, OptionalExtension, params};
use std::time::Duration;

struct Schedule {
    due: i64,
    every: Option<i64>,
    cadence: Option<String>,
    zone: Option<String>,
    wall: Option<String>,
}

impl Schedule {
    fn occurrence(&self, now: i64) -> Result<(i64, Option<i64>)> {
        if let Some(cadence) = &self.cadence {
            let zone = self.zone.as_deref().ok_or("missing zone")?;
            let anchor: DateTime = self.wall.as_deref().ok_or("missing wall time")?.parse()?;
            let today = Timestamp::from_second(now)?.in_tz(zone)?.date();
            let days = anchor.date().until(today)?.get_days().max(0);
            let period = match cadence.as_str() {
                "daily" => 1,
                "weekly" => 7,
                _ => return Err("invalid cadence".into()),
            };
            let mut steps = days / period;
            let at = |n: i32| -> Result<i64> {
                Ok(anchor
                    .checked_add((n * period).days())?
                    .in_tz(zone)?
                    .timestamp()
                    .as_second())
            };
            if at(steps)? > now {
                steps -= 1
            }
            return Ok((at(steps)?, Some(at(steps + 1)?)));
        }
        if let Some(every) = self.every {
            if every <= 0 {
                return Err("invalid interval".into());
            }
            let due = now - (now.checked_sub(self.due).ok_or("invalid due time")? % every);
            return Ok((
                due,
                Some(due.checked_add(every).ok_or("interval overflow")?),
            ));
        }
        Ok((self.due, None))
    }
}

pub fn install(db: &mut Connection) -> Result<()> {
    let tx = db.immediate()?;
    install_in(&tx)?;
    tx.commit()?;
    Ok(())
}

pub fn install_in(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("../sql/schedule.sql"))?;
    for (table, col, kind) in [
        ("_schedules", "cadence", "TEXT"),
        ("_schedules", "zone", "TEXT"),
        ("_schedules", "wall", "TEXT"),
        ("_schedules", "error", "TEXT"),
        ("_jobs", "attempts", "INTEGER NOT NULL DEFAULT 0"),
        ("_jobs", "error", "TEXT"),
    ] {
        if !db.scalar::<bool>(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info(?) WHERE name=?)",
            [table, col],
        )? {
            db.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {kind}"))?;
        }
    }
    Ok(())
}

fn add(db: &Connection, args: &[String]) -> Result<i64> {
    let mut args = args.iter();
    let mut words = Vec::new();
    let (mut every, mut cadence, mut zone) = (None, None, None);
    while let Some(arg) = args.next() {
        let (option, attached) = match arg.split_once('=') {
            Some((name @ ("--every" | "--calendar" | "--zone"), value)) => (name, Some(value)),
            _ => (arg.as_str(), None),
        };
        let mut value = || {
            attached
                .or_else(|| args.next().map(String::as_str))
                .ok_or_else(|| format!("missing value for {option}"))
        };
        match option {
            "--every" => every = Some(value()?.parse::<i64>()?),
            "--calendar" => cadence = Some(value()?),
            "--zone" => zone = Some(value()?),
            "--" => {
                words.extend(args.cloned());
                break;
            }
            _ if arg.starts_with("--") => return Err("unknown schedule option".into()),
            _ => words.push(arg.clone()),
        }
    }
    let (when, words) = words.split_first().ok_or("missing date and prompt")?;
    let prompt = words.join(" ");
    validate(&prompt, every)?;
    let (due, wall) = match (zone, cadence) {
        (Some(zone), Some("daily" | "weekly")) if every.is_none() => {
            if when
                .get(10..)
                .is_some_and(|s| s.contains(['+', '-', 'Z', 'z', '[']))
            {
                return Err("use local wall time without a UTC offset with --calendar".into());
            }
            let local: DateTime = when.parse()?;
            (
                local.in_tz(zone)?.timestamp().as_second(),
                Some(local.to_string()),
            )
        }
        (None, None) => (when.parse::<Timestamp>()?.as_second(), None),
        _ => return Err("use --every or --calendar daily|weekly with --zone".into()),
    };
    db.execute("INSERT INTO _schedules(due_at,prompt,repeat_seconds,cadence,zone,wall) VALUES(?,?,?,?,?,?)",params![due,prompt,every,cadence,zone,wall])?;
    Ok(db.last_insert_rowid())
}

pub fn validate(prompt: &str, every: Option<i64>) -> Result<()> {
    if prompt.trim().is_empty() {
        return Err("the prompt must contain text".into());
    }
    if every.is_some_and(|n| n <= 0) {
        return Err("the interval must be positive".into());
    }
    Ok(())
}

fn occurrence(
    db: &Connection,
    id: i64,
    schedule: &Schedule,
    now: i64,
) -> Result<Option<(i64, Option<i64>)>> {
    match schedule.occurrence(now) {
        Ok(found) => Ok(Some(found)),
        Err(error) => {
            eprintln!("schedule {id} disabled: {error}");
            db.execute(
                "UPDATE _schedules SET due_at=NULL,error=? WHERE id=?",
                params![error.to_string(), id],
            )?;
            Ok(None)
        }
    }
}

fn enqueue(db: &mut Connection, now: i64) -> Result<bool> {
    let mut failed = false;
    let mut tx = db.immediate()?;
    let due=tx.prepare("SELECT id,due_at,repeat_seconds,cadence,zone,wall FROM _schedules WHERE due_at<=? AND NOT EXISTS(SELECT 1 FROM _team_schedules WHERE schedule=_schedules.id) ORDER BY due_at,id")?.query_map([now],|r|Ok((r.get::<_,i64>(0)?,Schedule{due:r.get(1)?,every:r.get(2)?,cadence:r.get(3)?,zone:r.get(4)?,wall:r.get(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let assigned=tx.prepare("SELECT s.id,s.due_at,s.repeat_seconds,s.cadence,s.zone,s.wall,s.prompt,t.agent FROM _schedules s JOIN _team_schedules t ON t.schedule=s.id WHERE s.due_at<=? ORDER BY s.due_at,s.id")?.query_map([now],|r|Ok((r.get::<_,i64>(0)?,Schedule{due:r.get(1)?,every:r.get(2)?,cadence:r.get(3)?,zone:r.get(4)?,wall:r.get(5)?},r.get::<_,String>(6)?,r.get::<_,String>(7)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, schedule, prompt, agent) in assigned {
        let Some((occurrence, next)) = occurrence(&tx, id, &schedule, now)? else {
            failed = true;
            continue;
        };
        let args: String = tx.scalar(
            "SELECT json_object('agent',?,'task',?)",
            params![agent, prompt],
        )?;
        let point = tx.savepoint()?;
        if let Err(error) = crate::team::spawn(
            &point,
            "owner",
            &format!("schedule:{id}:{occurrence}"),
            &args,
            None,
        ) {
            point.finish()?;
            failed = true;
            eprintln!("team schedule {id} failed: {error}");
            continue;
        }
        point.commit()?;
        tx.execute(
            "UPDATE _schedules SET due_at=? WHERE id=?",
            params![next, id],
        )?;
    }
    for (id, schedule) in due {
        let Some((occurrence, next)) = occurrence(&tx, id, &schedule, now)? else {
            failed = true;
            continue;
        };
        tx.execute("INSERT INTO _jobs(schedule_id,due_at) VALUES(?,?) ON CONFLICT(schedule_id,due_at) DO NOTHING",[id,occurrence])?;
        tx.execute(
            "UPDATE _schedules SET due_at=? WHERE id=?",
            params![next, id],
        )?;
    }
    tx.commit()?;
    Ok(failed)
}

fn job(db: &mut Connection, id: i64, permissions: &[String]) -> Result<()> {
    let session = format!("scheduled-{id}");
    let tx = db.immediate()?;
    let Some((turn,prompt))=tx.tuple::<(Option<i64>, String)>("SELECT j.turn_id,s.prompt FROM _jobs j JOIN _schedules s ON s.id=j.schedule_id WHERE j.id=? AND j.done=0",[id]).optional()? else{return Ok(())};
    let turn = match turn {
        Some(turn) => turn,
        None => {
            let turn = runtime::start_in(&tx, &session, &prompt, permissions)?;
            let previous:Option<String>=tx.scalar("SELECT json_object('previous run (job, due UTC, result)',json_array(j.id,datetime(j.due_at,'unixepoch'),substr(l.body->>'answer',1,2000)))
            FROM _jobs j JOIN _log l ON l.session='scheduled-'||j.id AND l.turn=j.turn_id AND l.kind='end'
            WHERE j.schedule_id=(SELECT schedule_id FROM _jobs WHERE id=?1) AND j.id<?1 AND j.done=1 ORDER BY j.id DESC LIMIT 1",[id]).optional()?;
            if let Some(context) = previous {
                runtime::log(&tx, &session, turn, "context", &context)?;
            }
            tx.execute("UPDATE _jobs SET turn_id=? WHERE id=?", [turn, id])?;
            turn
        }
    };
    tx.commit()?;
    if let Some(answer)=runtime::run(db,&session,turn)? && db.execute("UPDATE _jobs SET done=1 WHERE id=? AND done=0 AND EXISTS(SELECT 1 FROM _log WHERE turn=_jobs.turn_id AND kind='end')",[id])?==1{
        println!("{answer}");
    }
    Ok(())
}

fn fail(db: &mut Connection, id: i64, error: &str) -> Result<()> {
    let tx = db.immediate()?;
    let Some((attempts, turn)) = tx
        .tuple::<(i64, Option<i64>)>(
            "UPDATE _jobs SET attempts=attempts+1,error=substr(?,1,500) WHERE id=? AND done=0 RETURNING attempts,turn_id",
            params![error, id],
        )
        .optional()?
    else {
        return Ok(());
    };
    if attempts >= 3 {
        tx.execute("UPDATE _jobs SET done=1 WHERE id=?", [id])?;
        if let Some(turn) = turn {
            let session = format!("scheduled-{id}");
            tx.execute("DELETE FROM _wakeups WHERE turn_id=?", [turn])?;
            if runtime::open_turn(&tx, &session)? == Some(turn) {
                let end: String = tx.scalar(
                    "SELECT json_object('answer','Job failed after 3 attempts: '||?)",
                    [error],
                )?;
                runtime::log(&tx, &session, turn, "end", &end)?;
            }
        }
        eprintln!("job {id} stopped after {attempts} failed attempts");
    }
    tx.commit()?;
    Ok(())
}

fn tick(db: &mut Connection, permissions: &[String]) -> Result<()> {
    let (_, errors) = crate::peers::sync(db)?;
    for error in &errors {
        eprintln!("{error}");
    }
    let now = Timestamp::now().as_second();
    let mut failed = enqueue(db, now)? || !errors.is_empty();
    let pending=db.column::<i64>("SELECT id FROM _jobs j WHERE done=0 AND NOT EXISTS(SELECT 1 FROM _wakeups w WHERE w.turn_id=j.turn_id AND w.due_at>?) ORDER BY due_at,id", [now])?;
    for id in pending {
        if let Err(e) = job(db, id, permissions)
            && !matches!(e.to_string().as_str(), "session busy" | "interrupted")
        {
            eprintln!("job {id}: {e}");
            fail(db, id, &e.to_string())?;
            failed = true
        }
    }
    if let Err(e) = crate::team::run_due(db) {
        eprintln!("team: {e}");
        failed = true;
    }
    let awake=db.tuples::<(String, i64)>("SELECT l.session,w.turn_id FROM _wakeups w JOIN _log l ON l.id=w.turn_id WHERE w.due_at<=? AND NOT EXISTS(SELECT 1 FROM _team_tasks WHERE session=l.session) AND l.session NOT GLOB 'scheduled-*' ORDER BY w.due_at,w.turn_id",[now])?;
    failed |= runtime::resume_turns(db, awake, false).is_err();
    if failed {
        return Err("scheduled work failed".into());
    }
    Ok(())
}

pub fn cancel(db: &mut Connection, id: i64) -> Result<()> {
    let tx = db.immediate()?;
    if tx.execute("UPDATE _schedules SET due_at=NULL WHERE id=?", [id])? == 0 {
        return Err(format!("unknown schedule {id}").into());
    }
    tx.execute(
        "UPDATE _jobs SET done=1 WHERE schedule_id=? AND turn_id IS NULL",
        [id],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn command(cmd: &str, args: &[String], grants: &[String]) -> Result<()> {
    if cmd == "schedule"
        && args
            .iter()
            .take_while(|a| a.as_str() != "--")
            .any(|a| matches!(a.as_str(), "-h" | "--help"))
    {
        println!(
            "walnut schedule WHEN [--every SECONDS | --calendar daily|weekly --zone ZONE] PROMPT"
        );
        return Ok(());
    }
    let (mut db, _) = store::open()?;
    install(&mut db)?;
    let permissions: Vec<_> = grants.iter().filter(|s| *s == "local").cloned().collect();
    match cmd {
        "schedule" => println!("{}", add(&db, args)?),
        "schedules" if args.is_empty() => Output::Table.show(
            &db,
            "SELECT id AS id,datetime(due_at,'unixepoch') AS [next UTC],repeat_seconds AS [interval seconds],cadence AS cadence,zone AS zone,prompt AS prompt,error AS error FROM _schedules ORDER BY due_at IS NULL,due_at,id",
            [],
        )?,
        "cancel-schedule" if args.len() == 1 => cancel(&mut db, args[0].parse::<i64>()?)?,
        "tick" if args.is_empty() => {
            let result = tick(&mut db, &permissions);
            outbox::deliver(&db)?;
            result?;
        }
        "worker" if args.is_empty() => {
            println!("Watching scheduled work every 10 seconds. Press Ctrl+C to stop.");
            loop {
                if let Err(e) = tick(&mut db, &permissions) {
                    eprintln!("{e}")
                }
                if let Err(e) = outbox::deliver(&db) {
                    eprintln!("{e}")
                }
                std::thread::sleep(Duration::from_secs(10));
            }
        }
        _ => return Err("invalid schedule arguments".into()),
    }
    Ok(())
}
