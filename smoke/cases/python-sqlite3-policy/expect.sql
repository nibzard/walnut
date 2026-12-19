SELECT session, turn, body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT count(*) FROM sqlite_schema WHERE name LIKE 'notes%';
SELECT kind, body FROM _log WHERE kind = 'permissions' ORDER BY id;
SELECT turn, seq, ok, substr(response, 1, 120) FROM _wasm_effects ORDER BY rowid;
