SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT id, t FROM notes ORDER BY id;
SELECT count(*) FROM _undo
