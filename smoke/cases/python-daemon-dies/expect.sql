SELECT id, note FROM runs;
SELECT body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
