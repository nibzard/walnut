SELECT body->>'answer' FROM _log WHERE kind = 'end' ORDER BY id;
SELECT label, state, diff_summary FROM _wasm_branches ORDER BY rowid;
SELECT id, v FROM p ORDER BY id;
SELECT id, pid, w FROM c ORDER BY id;
SELECT group_concat(name, ',') FROM pragma_table_info('p');
SELECT group_concat(name, ',') FROM pragma_table_info('c');
SELECT type, name, "sql" FROM sqlite_schema WHERE name IN ('pv','p_v','p_id','p_extra') ORDER BY type, name;
SELECT tbl_name FROM sqlite_schema WHERE type='trigger' ORDER BY name;
SELECT count(*) FROM _undo
