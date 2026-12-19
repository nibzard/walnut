SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT group_concat(name, ',') FROM pragma_table_info('p');
SELECT name, seq FROM sqlite_sequence ORDER BY name;
SELECT name FROM sqlite_schema WHERE name GLOB 'fts*' ORDER BY name;
SELECT count(*) FROM _undo;
