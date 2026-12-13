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
