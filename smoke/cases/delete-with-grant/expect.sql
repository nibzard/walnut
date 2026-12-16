SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT count(*) FROM notes
