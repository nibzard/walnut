SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT count(*) FROM sqlite_schema WHERE name GLOB 'fts2*' OR name GLOB 'fts3*';
SELECT count(*) FROM _undo
