SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT rowid, k FROM public ORDER BY rowid;
SELECT count(*) FROM _undo
