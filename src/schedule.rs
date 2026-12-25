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
        match (self.every, self.cadence.as_deref(), self.zone.as_deref(), self.wall.as_deref()) {
            (None, None, None, None) => Ok((self.due, None)),
            (Some(every), None, None, None) if every > 0 => {
                let due = now - (now.checked_sub(self.due).ok_or("invalid due time")? % every);
                Ok((due, Some(due.checked_add(every).ok_or("interval overflow")?)))
            }
            (None, Some(cadence @ ("daily" | "weekly")), Some(zone), Some(wall)) => {
                let anchor: DateTime = wall.parse()?;
                let today = Timestamp::from_second(now)?.in_tz(zone)?.date();
                let days = anchor.date().until(today)?.get_days().max(0);
                let period = if cadence == "daily" { 1 } else { 7 };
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
                Ok((at(steps)?, Some(at(steps + 1)?)))
            }
            _ => Err("invalid schedule shape; use one time, an interval, or a calendar cadence with zone and wall time".into()),
        }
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
    store::add_column(
        db,
        "_schedules",
        "closed TEXT CHECK (closed IN ('finished','cancelled'))",
    )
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
    validate(&prompt, every, due)?;
    db.execute("INSERT INTO _schedules(due_at,prompt,repeat_seconds,cadence,zone,wall) VALUES(?,?,?,?,?,?)",params![due,prompt,every,cadence,zone,wall])?;
    Ok(db.last_insert_rowid())
}

pub fn validate(prompt: &str, every: Option<i64>, due: i64) -> Result<()> {
    if prompt.trim().is_empty() {
        return Err("the prompt must contain text".into());
    }
    if let Some(n) = every {
        due.max(Timestamp::now().as_second())
            .checked_add(n)
            .ok_or("interval exceeds the supported schedule range")?;
        if n <= 0 {
            return Err("the interval must be positive".into());
        }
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
            db.execute("DELETE FROM _schedule_retries WHERE schedule=?", [id])?;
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
    let due=tx.prepare("SELECT s.id,s.due_at,s.repeat_seconds,s.cadence,s.zone,s.wall,CASE WHEN t.schedule IS NULL THEN NULL ELSE json_object('agent',t.agent,'task',s.prompt) END FROM _schedules s LEFT JOIN _team_schedules t ON t.schedule=s.id WHERE s.due_at<=?1 AND (t.schedule IS NULL OR NOT EXISTS(SELECT 1 FROM _schedule_retries r WHERE r.schedule=s.id AND (r.retry_at IS NULL OR r.retry_at>?1))) ORDER BY t.schedule IS NULL,s.due_at,s.id")?.query_map([now],|r|Ok((r.get::<_,i64>(0)?,Schedule{due:r.get(1)?,every:r.get(2)?,cadence:r.get(3)?,zone:r.get(4)?,wall:r.get(5)?},r.get::<_,Option<String>>(6)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, schedule, args) in due {
        let Some((occurrence, next)) = occurrence(&tx, id, &schedule, now)? else {
            failed = true;
            continue;
        };
        if let Some(args) = args {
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
                tx.execute("INSERT INTO _schedule_retries(schedule,attempts,retry_at) VALUES(?1,1,?2+30)
                    ON CONFLICT(schedule) DO UPDATE SET attempts=attempts+1,retry_at=CASE WHEN attempts=1 THEN ?2+120 END", params![id,now])?;
                tx.execute(
                    "UPDATE _schedules SET error=substr(?,1,500) WHERE id=?",
                    params![error.to_string(), id],
                )?;
                eprintln!("team schedule {id} failed: {error}");
                continue;
            }
            point.commit()?;
            tx.execute("DELETE FROM _schedule_retries WHERE schedule=?", [id])?;
        } else {
            tx.execute("INSERT INTO _jobs(schedule_id,due_at) VALUES(?,?) ON CONFLICT(schedule_id,due_at) DO NOTHING",[id,occurrence])?;
        }
        tx.execute(
            "UPDATE _schedules SET due_at=?1,error=NULL,closed=CASE WHEN ?1 IS NULL THEN 'finished' END WHERE id=?2",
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
    if let Some(answer)=runtime::run(db,&session,turn)? && db.execute("UPDATE _jobs SET done=1,error=NULL WHERE id=? AND done=0 AND EXISTS(SELECT 1 FROM _log WHERE turn=_jobs.turn_id AND kind='end')",[id])?==1{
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
    tx.execute(
        "INSERT INTO _job_failures(job,attempt,error) VALUES(?,?,substr(?,1,500))",
        params![id, attempts, error],
    )?;
    if attempts >= 3 {
        tx.execute("UPDATE _jobs SET done=1 WHERE id=?", [id])?;
        if let Some(turn) = turn {
            let session = format!("scheduled-{id}");
            tx.execute("DELETE FROM _wakeups WHERE turn_id=?", [turn])?;
            if runtime::open_turn(&tx, &session)? == Some(turn) {
                let end =
                    store::json_answer(&tx, &format!("Job failed after 3 attempts: {error}"))?;
                runtime::log(&tx, &session, turn, "end", &end)?;
            }
        }
        eprintln!("job {id} stopped after {attempts} failed attempts");
    }
    tx.commit()?;
    Ok(())
}

fn wake(db: &mut Connection, session: &str, turn: i64, due: i64) -> Result<bool> {
    if db.scalar::<bool>(
        "SELECT EXISTS(SELECT 1 FROM _wakeup_retries WHERE turn=? AND due_at=? AND (retry_at IS NULL OR retry_at>unixepoch()))",
        [turn, due],
    )? {
        return Ok(true);
    }
    let error = match runtime::run(db, session, turn) {
        Ok(answer) => {
            if let Some(answer) = answer {
                println!("{answer}");
            }
            db.execute("DELETE FROM _wakeup_retries WHERE turn=?", [turn])?;
            return Ok(true);
        }
        Err(e) => e.to_string(),
    };
    if error == "session busy" {
        return Ok(true);
    }
    eprintln!("{session}: {error}");
    if error == "interrupted" {
        return Ok(false);
    }
    let stopped: bool = db.scalar(
        "INSERT INTO _wakeup_retries(turn,due_at,attempts,retry_at) VALUES(?,?,1,unixepoch()+30)
         ON CONFLICT(turn) DO UPDATE SET due_at=excluded.due_at,
           attempts=CASE WHEN due_at=excluded.due_at THEN attempts+1 ELSE 1 END,
           retry_at=CASE WHEN due_at!=excluded.due_at THEN excluded.retry_at WHEN attempts=1 THEN unixepoch()+120 END
         RETURNING retry_at IS NULL",
        [turn, due],
    )?;
    if stopped {
        eprintln!(
            "{session}: the worker stopped after 3 failed attempts. Correct the problem, then run walnut resume"
        );
    }
    Ok(false)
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
    let awake=db.tuples::<(String, i64, i64)>("SELECT l.session,w.turn_id,w.due_at FROM _wakeups w JOIN _log l ON l.id=w.turn_id WHERE w.due_at<=? AND NOT EXISTS(SELECT 1 FROM _team_tasks WHERE session=l.session) AND l.session NOT GLOB 'scheduled-*' ORDER BY w.due_at,w.turn_id",[now])?;
    for (session, turn, due) in awake {
        failed |= !wake(db, &session, turn, due)?;
    }
    if failed {
        return Err("scheduled work failed".into());
    }
    Ok(())
}

pub fn cancel(db: &mut Connection, id: i64) -> Result<()> {
    let tx = db.immediate()?;
    let Some(active) = tx
        .scalar::<bool>("SELECT due_at IS NOT NULL FROM _schedules WHERE id=?", [id])
        .optional()?
    else {
        return Err(format!("unknown schedule {id}").into());
    };
    let jobs = tx.execute(
        "UPDATE _jobs SET done=1,error=NULL WHERE schedule_id=? AND turn_id IS NULL AND done=0",
        [id],
    )?;
    if !active && jobs == 0 {
        return Err(format!("schedule {id} is already inactive and has no queued jobs").into());
    }
    tx.execute(
        "UPDATE _schedules SET due_at=NULL,error=NULL,closed='cancelled' WHERE id=?",
        [id],
    )?;
    tx.execute("DELETE FROM _schedule_retries WHERE schedule=?", [id])?;
    tx.commit()?;
    Ok(())
}

pub const LIST: &str = "SELECT s.id,CASE WHEN s.closed IS NOT NULL THEN s.closed
      WHEN s.due_at IS NULL AND s.error IS NOT NULL THEN 'disabled' WHEN s.due_at IS NULL THEN 'closed'
      WHEN r.schedule IS NOT NULL AND r.retry_at IS NULL THEN 'suspended' WHEN r.schedule IS NOT NULL THEN 'retrying'
      WHEN s.error IS NOT NULL THEN 'retry enabled' ELSE 'waiting' END AS state,
    datetime(s.due_at,'unixepoch') AS [next UTC],s.repeat_seconds AS [interval seconds],s.cadence,s.zone,s.prompt,s.error AS [last error],
    datetime(r.retry_at,'unixepoch') AS [retry UTC]
    FROM _schedules s LEFT JOIN _schedule_retries r ON r.schedule=s.id ORDER BY s.due_at IS NULL,s.due_at,s.id";

pub const JOBS: &str = "SELECT j.id AS Job,j.schedule_id AS Schedule,
    CASE WHEN j.done AND j.turn_id IS NULL AND j.error IS NULL THEN 'cancelled'
    WHEN j.done AND j.error IS NOT NULL THEN 'failed' WHEN j.done THEN 'done'
    WHEN j.error IS NOT NULL THEN 'retrying' WHEN j.turn_id IS NULL THEN 'queued' ELSE 'open' END AS State,
    j.attempts AS Failures,substr(coalesce(j.error,l.body->>'answer'),1,150) AS Result FROM _jobs j
    LEFT JOIN _log l ON l.session='scheduled-'||j.id AND l.turn=j.turn_id AND l.kind='end'
    ORDER BY j.id DESC LIMIT 15";

pub fn command(cmd: &str, args: &[String], grants: &[String]) -> Result<()> {
    let (cmd, args) = match (cmd, args) {
        ("schedule", [op, rest @ ..]) if op == "list" => ("schedules", rest),
        ("schedule", [op, rest @ ..]) if op == "cancel" => ("cancel-schedule", rest),
        ("worker", [op]) if op == "--once" => ("tick", &args[..0]),
        _ => (cmd, args),
    };
    if cmd == "schedule"
        && args
            .iter()
            .take_while(|a| a.as_str() != "--")
            .any(|a| matches!(a.as_str(), "-h" | "--help"))
    {
        println!(
            "walnut schedule WHEN [--every SECONDS | --calendar daily|weekly --zone ZONE] PROMPT\nwalnut schedule list\nwalnut schedule cancel ID\nwalnut schedule retry ID"
        );
        return Ok(());
    }
    let mut db = store::open()?;
    install(&mut db)?;
    let permissions: Vec<_> = grants.iter().filter(|s| *s == "local").cloned().collect();
    match cmd {
        "schedule" if args.len() == 2 && args[0] == "retry" => {
            let id = args[1].parse::<i64>()?;
            if db.execute("DELETE FROM _schedule_retries WHERE schedule=? AND EXISTS(SELECT 1 FROM _schedules WHERE id=schedule AND due_at IS NOT NULL)", [id])? == 0 {
                return Err("no failed team schedule with that ID".into());
            }
            let last: Option<String> =
                db.scalar("SELECT error FROM _schedules WHERE id=?", [id])?;
            println!(
                "retry enabled for schedule {id}{}",
                last.map(|e| format!("; last error: {e}"))
                    .unwrap_or_default()
            );
        }
        "schedule" => println!("{}", add(&db, args)?),
        "schedules" if args.is_empty() => Output::Table.show(&db, LIST, [])?,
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
