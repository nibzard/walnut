use crate::{Result, outbox, owner, runtime, store};
use jiff::{Timestamp, ToSpan, civil::DateTime};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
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
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    install_in(&tx)?;
    tx.commit()?;
    Ok(())
}

pub fn install_in(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("../sql/schedule.sql"))?;
    for col in ["cadence", "zone", "wall"] {
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('_schedules') WHERE name=?)",
            [col],
            |r| r.get::<_, bool>(0),
        )? {
            db.execute_batch(&format!("ALTER TABLE _schedules ADD COLUMN {col} TEXT"))?;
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
    if prompt.trim().is_empty() {
        return Err("the prompt must contain text".into());
    }
    if every.is_some_and(|n| n <= 0) {
        return Err("the interval must be positive".into());
    }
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

fn enqueue(db: &mut Connection, now: i64) -> Result<bool> {
    let mut failed = false;
    let mut tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let due=tx.prepare("SELECT id,due_at,repeat_seconds,cadence,zone,wall FROM _schedules WHERE due_at<=? AND NOT EXISTS(SELECT 1 FROM _team_schedules WHERE schedule=_schedules.id) ORDER BY due_at,id")?.query_map([now],|r|Ok((r.get::<_,i64>(0)?,Schedule{due:r.get(1)?,every:r.get(2)?,cadence:r.get(3)?,zone:r.get(4)?,wall:r.get(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let assigned=tx.prepare("SELECT s.id,s.due_at,s.repeat_seconds,s.cadence,s.zone,s.wall,s.prompt,t.agent FROM _schedules s JOIN _team_schedules t ON t.schedule=s.id WHERE s.due_at<=? ORDER BY s.due_at,s.id")?.query_map([now],|r|Ok((r.get::<_,i64>(0)?,Schedule{due:r.get(1)?,every:r.get(2)?,cadence:r.get(3)?,zone:r.get(4)?,wall:r.get(5)?},r.get::<_,String>(6)?,r.get::<_,String>(7)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, schedule, prompt, agent) in assigned {
        let (occurrence, next) = schedule.occurrence(now)?;
        let args: String = tx.query_row(
            "SELECT json_object('agent',?,'task',?)",
            params![agent, prompt],
            |r| r.get(0),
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
        let (occurrence, next) = schedule.occurrence(now)?;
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
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let Some((turn,prompt))=tx.query_row("SELECT j.turn_id,s.prompt FROM _jobs j JOIN _schedules s ON s.id=j.schedule_id WHERE j.id=? AND j.done=0",[id],|r|Ok((r.get::<_,Option<i64>>(0)?,r.get::<_,String>(1)?))).optional()? else{return Ok(())};
    let turn = match turn {
        Some(turn) => turn,
        None => {
            let turn = runtime::start_in(&tx, &session, &prompt, permissions)?;
            let previous:Option<String>=tx.query_row("SELECT json_object('previous run (job, due UTC, result)',json_array(j.id,datetime(j.due_at,'unixepoch'),substr(l.body->>'answer',1,2000)))
            FROM _jobs j JOIN _log l ON l.session='scheduled-'||j.id AND l.turn=j.turn_id AND l.kind='end'
            WHERE j.schedule_id=(SELECT schedule_id FROM _jobs WHERE id=?1) AND j.id<?1 AND j.done=1 ORDER BY j.id DESC LIMIT 1",[id],|r|r.get(0)).optional()?;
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

fn tick(db: &mut Connection, permissions: &[String]) -> Result<()> {
    let (_, errors) = crate::peers::sync(db)?;
    for error in &errors {
        eprintln!("{error}");
    }
    let now = Timestamp::now().as_second();
    let mut failed = enqueue(db, now)? || !errors.is_empty();
    let pending=db.prepare("SELECT id FROM _jobs j WHERE done=0 AND NOT EXISTS(SELECT 1 FROM _wakeups w WHERE w.turn_id=j.turn_id AND w.due_at>?) ORDER BY due_at,id")?.query_map([now],|r|r.get::<_,i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for id in pending {
        if let Err(e) = job(db, id, permissions)
            && e.to_string() != "session busy"
        {
            eprintln!("job {id}: {e}");
            failed = true
        }
    }
    if let Err(e) = crate::team::run_due(db) {
        eprintln!("team: {e}");
        failed = true;
    }
    let awake=db.prepare("SELECT l.session,w.turn_id FROM _wakeups w JOIN _log l ON l.id=w.turn_id WHERE w.due_at<=? AND NOT EXISTS(SELECT 1 FROM _team_tasks WHERE session=l.session) AND l.session NOT GLOB 'scheduled-*' ORDER BY w.due_at,w.turn_id")?.query_map([now],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for (session, turn) in awake {
        match runtime::run(db, &session, turn) {
            Ok(Some(answer)) => println!("{answer}"),
            Err(e) if e.to_string() != "session busy" => {
                eprintln!("{session}: {e}");
                failed = true
            }
            _ => (),
        }
    }
    if failed {
        return Err("scheduled work failed".into());
    }
    Ok(())
}

pub fn cancel(db: &mut Connection, id: i64) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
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
        "schedules" if args.is_empty() => owner::rows(
            &db,
            "SELECT id,datetime(due_at,'unixepoch'),repeat_seconds,cadence,zone,prompt FROM _schedules ORDER BY due_at IS NULL,due_at,id",
            [],
            "id\tnext UTC\tinterval seconds\tcadence\tzone\tprompt",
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
                std::thread::sleep(Duration::from_secs(10));
            }
        }
        _ => return Err("invalid schedule arguments".into()),
    }
    Ok(())
}
