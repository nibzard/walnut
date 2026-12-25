SELECT body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT count(*) FROM sqlite_schema WHERE name='won';
