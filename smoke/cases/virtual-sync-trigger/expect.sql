SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT id, body FROM notes ORDER BY id;
SELECT rowid, body FROM nf ORDER BY rowid;
SELECT count(*) FROM _undo;
