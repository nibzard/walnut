SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT name FROM sqlite_schema WHERE type='table' AND name IN ('p','items') ORDER BY name;
SELECT group_concat(name, ',') FROM pragma_table_info('p');
SELECT id, v FROM p ORDER BY id;
SELECT count(*) FROM _undo
