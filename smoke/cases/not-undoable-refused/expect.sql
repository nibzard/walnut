SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT group_concat(name, ',') FROM pragma_table_info('p');
SELECT name, seq FROM sqlite_sequence ORDER BY name;
SELECT body FROM fts ORDER BY rowid;
SELECT count(*) FROM fts WHERE fts MATCH 'more';
SELECT count(*) FROM _undo;
