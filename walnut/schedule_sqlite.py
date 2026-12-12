from .schedule import Schedule

SCHEMA = """
CREATE TABLE IF NOT EXISTS _schedules (
    id INTEGER PRIMARY KEY,
    due_at INTEGER,
    prompt TEXT NOT NULL,
    repeat_seconds INTEGER CHECK (repeat_seconds > 0),
    cadence TEXT,
    zone TEXT,
    wall TEXT
) STRICT;

CREATE INDEX IF NOT EXISTS _schedules_due ON _schedules(due_at, id) WHERE due_at IS NOT NULL;

CREATE TABLE IF NOT EXISTS _jobs (
    id INTEGER PRIMARY KEY,
    schedule_id INTEGER NOT NULL REFERENCES _schedules(id),
    due_at INTEGER NOT NULL,
    turn_id INTEGER REFERENCES _log(id),
    done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
    UNIQUE (schedule_id, due_at)
) STRICT;

CREATE INDEX IF NOT EXISTS _jobs_pending ON _jobs(due_at, id) WHERE done = 0;
"""


class ScheduleStore:
    def __init__(self, store):
        self.store = store
        self.db = store.db
        with store.tx():
            for sql in SCHEMA.strip().split(";")[:-1]:
                self.db.execute(sql)
            columns = {row[1] for row in self.db.execute("PRAGMA table_info(_schedules)")}
            for column in ("cadence", "zone", "wall"):
                if column not in columns:
                    self.db.execute(f"ALTER TABLE _schedules ADD COLUMN {column} TEXT")

    def add(self, schedule):
        with self.store.tx():
            return self.db.execute(
                "INSERT INTO _schedules(due_at, prompt, repeat_seconds, cadence, zone, wall) VALUES (?, ?, ?, ?, ?, ?)",
                (
                    schedule.due_at,
                    schedule.prompt,
                    schedule.repeat_seconds,
                    schedule.cadence,
                    schedule.zone,
                    schedule.wall,
                ),
            ).lastrowid

    def schedules(self):
        return self.db.execute(
            "SELECT id, datetime(due_at, 'unixepoch'), repeat_seconds, cadence, zone, prompt "
            "FROM _schedules ORDER BY due_at IS NULL, due_at, id"
        ).fetchall()

    def cancel(self, schedule_id):
        with self.store.tx():
            if not self.db.execute("UPDATE _schedules SET due_at = NULL WHERE id = ?", (schedule_id,)).rowcount:
                raise ValueError(f"unknown schedule {schedule_id}")
            self.db.execute(
                "UPDATE _jobs SET done = 1 WHERE schedule_id = ? AND turn_id IS NULL",
                (schedule_id,),
            )

    def enqueue_due(self, now):
        if not self.db.execute("SELECT 1 FROM _schedules WHERE due_at<=? LIMIT 1", (now,)).fetchone():
            return
        with self.store.tx():
            rows = self.db.execute(
                "SELECT id, due_at, prompt, repeat_seconds, cadence, zone, wall FROM _schedules WHERE due_at <= ? ORDER BY due_at, id",
                (now,),
            ).fetchall()
            for schedule_id, *definition in rows:
                occurrence, next_due = Schedule(*definition).occurrence(now)
                assigned = self.db.execute(
                    "SELECT agent FROM _team_schedules WHERE schedule=?", (schedule_id,)
                ).fetchone()
                if assigned:
                    from .team import spawn

                    spawn(
                        self.store,
                        "owner",
                        f"schedule:{schedule_id}:{occurrence}",
                        {"agent": assigned[0], "task": definition[1]},
                    )
                    self.db.execute("UPDATE _schedules SET due_at=? WHERE id=?", (next_due, schedule_id))
                    continue
                self.db.execute(
                    "INSERT INTO _jobs(schedule_id, due_at) VALUES (?, ?) ON CONFLICT(schedule_id, due_at) DO NOTHING",
                    (schedule_id, occurrence),
                )
                self.db.execute("UPDATE _schedules SET due_at = ? WHERE id = ?", (next_due, schedule_id))

    def pending(self, now):
        return [
            row[0]
            for row in self.db.execute(
                "SELECT id FROM _jobs j WHERE done=0 AND NOT EXISTS "
                "(SELECT 1 FROM _wakeups w WHERE w.turn_id=j.turn_id AND w.due_at>?) ORDER BY due_at,id",
                (now,),
            )
        ]

    def start(self, job_id, make_agent):
        with self.store.tx():
            row = self.db.execute(
                "SELECT j.turn_id, s.prompt FROM _jobs j JOIN _schedules s ON s.id = j.schedule_id "
                "WHERE j.id = ? AND j.done = 0",
                (job_id,),
            ).fetchone()
            if row is None:
                return None
            turn_id, prompt = row
            agent = make_agent(f"scheduled-{job_id}")
            if turn_id is None:
                turn_id = agent.start(prompt)
                previous = self.db.execute(
                    "SELECT j.id,datetime(j.due_at,'unixepoch'),substr(json_extract(l.body,'$.answer'),1,2000) "
                    "FROM _jobs j JOIN _log l ON l.session='scheduled-'||j.id AND l.turn=j.turn_id AND l.kind='end' "
                    "WHERE j.schedule_id=(SELECT schedule_id FROM _jobs WHERE id=?) AND j.id<? AND j.done=1 ORDER BY j.id DESC LIMIT 1",
                    (job_id, job_id),
                ).fetchone()
                if previous:
                    self.store.log(agent.session, turn_id, "context", {"previous run (job, due UTC, result)": previous})
                self.db.execute("UPDATE _jobs SET turn_id = ? WHERE id = ?", (turn_id, job_id))
            return agent, turn_id

    def finish(self, job_id):
        with self.store.tx():
            return bool(
                self.db.execute(
                    "UPDATE _jobs SET done = 1 WHERE id = ? AND done = 0 AND EXISTS "
                    "(SELECT 1 FROM _log WHERE turn = _jobs.turn_id AND kind = 'end')",
                    (job_id,),
                ).rowcount
            )
