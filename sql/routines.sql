-- ABOUTME: Save approved queries and queue matching imports.
-- ABOUTME: Expose routine state without workspace credentials.
CREATE TABLE IF NOT EXISTS _routine_previews(
 name TEXT PRIMARY KEY, artifact INTEGER NOT NULL, digest TEXT NOT NULL, revision TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS _routines(
 id INTEGER PRIMARY KEY, name TEXT NOT NULL, pattern TEXT NOT NULL,
 query TEXT NOT NULL, revision TEXT NOT NULL, headings TEXT NOT NULL,
 enabled INTEGER NOT NULL CHECK(enabled IN (0,1))
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS _active_routine ON _routines(name) WHERE enabled=1;
CREATE TABLE IF NOT EXISTS _routine_events(
 id INTEGER PRIMARY KEY, routine INTEGER NOT NULL REFERENCES _routines(id),
 artifact INTEGER NOT NULL, filename TEXT NOT NULL, digest TEXT NOT NULL,
 state TEXT NOT NULL DEFAULT 'queued', needs_file INTEGER DEFAULT 0, answer TEXT, result TEXT, detail TEXT,
 created INTEGER DEFAULT(unixepoch()), finished INTEGER, attempts INTEGER DEFAULT 0,
 UNIQUE(routine,digest)
) STRICT;
CREATE TABLE IF NOT EXISTS _routine_attempts(
 event INTEGER NOT NULL REFERENCES _routine_events(id), attempt INTEGER NOT NULL,
 state TEXT NOT NULL, detail TEXT, answer TEXT, result TEXT, at INTEGER DEFAULT(unixepoch()),
 PRIMARY KEY(event,attempt)
) STRICT;
CREATE INDEX IF NOT EXISTS _routine_queue ON _routine_events(state,id);
CREATE VIEW IF NOT EXISTS walnut_tasks AS
 SELECT e.id,r.name,e.filename,e.state,e.detail,e.created FROM _routine_events e JOIN _routines r ON r.id=e.routine;
CREATE VIEW IF NOT EXISTS walnut_runs AS
 SELECT e.id,r.name,r.revision,r.pattern,e.artifact,e.filename,e.digest,e.state,e.detail,
 e.attempts,e.created,e.finished,e.result,0 AS model_calls,0 AS model_cost
 FROM _routine_events e JOIN _routines r ON r.id=e.routine;
CREATE VIEW IF NOT EXISTS walnut_events AS
 SELECT id,'file.imported' AS kind,artifact,digest,created FROM _routine_events;
CREATE VIEW IF NOT EXISTS walnut_capabilities AS
 SELECT name,pattern,enabled,'read matching CSV only' AS permission FROM _routines;
CREATE VIEW IF NOT EXISTS walnut_skill_usage AS
 SELECT name,revision,state,count(*) AS runs FROM walnut_runs GROUP BY name,revision,state;
CREATE VIEW IF NOT EXISTS walnut_attempts AS
 SELECT event,attempt,state,detail,answer,result,at FROM _routine_attempts;
CREATE VIEW IF NOT EXISTS walnut_context AS
 SELECT session,turn,kind,length(body) AS characters FROM _log;
