SELECT body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT json_extract(body,'$') FROM _log WHERE kind='links' ORDER BY id;
