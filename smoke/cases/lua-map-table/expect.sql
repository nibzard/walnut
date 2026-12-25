SELECT * FROM copy ORDER BY idx;
SELECT body->>'call_id', CASE WHEN json_valid(body->>'output') THEN json_remove(json(body->>'output'),'$.elapsed_ms') ELSE body->>'output' END FROM _log WHERE kind='result' ORDER BY id;
SELECT 'after undo', idx, output FROM scores ORDER BY idx;
SELECT name FROM sqlite_schema WHERE name='fresh';
SELECT * FROM notes;
SELECT * FROM children;
