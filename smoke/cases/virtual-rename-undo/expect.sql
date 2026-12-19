SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT count(*) FROM fts WHERE fts MATCH 'hello';
SELECT count(*) FROM sqlite_schema WHERE name GLOB 'fts2*';
SELECT count(*) FROM _undo
