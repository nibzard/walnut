SELECT session, body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT * FROM diary ORDER BY id;
SELECT type, name FROM sqlite_master WHERE name = 'plan';
SELECT count(*) FROM _undo;
