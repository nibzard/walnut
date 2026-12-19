SELECT id, replace(json_extract(body,'$.output'), char(10), ' | ') FROM _log WHERE kind='result' ORDER BY id;
SELECT call_id, seq, kind, ok, length(response) FROM _wasm_effects ORDER BY turn, call_id, seq;
SELECT count(*) AS undo_rows FROM _undo;
SELECT name FROM sqlite_schema WHERE name='x';
SELECT count(*) AS rows, sum(price) AS total FROM items;
