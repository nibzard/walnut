CREATE TABLE IF NOT EXISTS _schedules (
    id INTEGER PRIMARY KEY,
    due_at INTEGER,
    prompt TEXT NOT NULL,
    repeat_seconds INTEGER CHECK (repeat_seconds > 0),
    cadence TEXT,
    zone TEXT,
    wall TEXT,
    error TEXT,
    closed TEXT CHECK (closed IN ('finished','cancelled')),
    CHECK ((repeat_seconds IS NULL AND cadence IS NULL AND zone IS NULL AND wall IS NULL)
      OR (repeat_seconds IS NOT NULL AND cadence IS NULL AND zone IS NULL AND wall IS NULL)
      OR (repeat_seconds IS NULL AND cadence IN ('daily','weekly') AND zone IS NOT NULL AND wall IS NOT NULL))
) STRICT;

CREATE INDEX IF NOT EXISTS _schedules_due ON _schedules(due_at, id) WHERE due_at IS NOT NULL;

CREATE TABLE IF NOT EXISTS _jobs (
    id INTEGER PRIMARY KEY,
    schedule_id INTEGER NOT NULL REFERENCES _schedules(id),
    due_at INTEGER NOT NULL,
    turn_id INTEGER REFERENCES _log(id),
    done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
    attempts INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    UNIQUE (schedule_id, due_at)
) STRICT;

CREATE INDEX IF NOT EXISTS _jobs_pending ON _jobs(due_at, id) WHERE done = 0;

CREATE TABLE IF NOT EXISTS _schedule_retries (
    schedule INTEGER PRIMARY KEY REFERENCES _schedules(id) ON DELETE CASCADE,
    attempts INTEGER NOT NULL,
    retry_at INTEGER
) STRICT;

CREATE TABLE IF NOT EXISTS _job_failures (
    job INTEGER REFERENCES _jobs(id) ON DELETE CASCADE,
    attempt INTEGER NOT NULL,
    error TEXT NOT NULL,
    at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY(job,attempt)
) STRICT;

CREATE TABLE IF NOT EXISTS _wakeup_retries (
    turn INTEGER PRIMARY KEY REFERENCES _log(id) ON DELETE CASCADE,
    due_at INTEGER NOT NULL,
    attempts INTEGER NOT NULL,
    retry_at INTEGER
) STRICT;
