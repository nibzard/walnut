SELECT turn, body->>'output' FROM _log WHERE session = 'wasm-cli' AND kind = 'result' ORDER BY id;
SELECT turn, seq, request FROM _wasm_effects WHERE kind = 'wasi_fs_commit' ORDER BY turn;
SELECT path, kind, mode, size FROM fs_entries ORDER BY path;
SELECT turn, CASE WHEN sql LIKE 'INSERT%' THEN 'INSERT ' || substr(sql, instr(sql, '''') + 1, instr(substr(sql, instr(sql, '''') + 1), '''') - 1) ELSE 'DELETE' END AS undo FROM _undo WHERE sql LIKE '%fs_entries%' ORDER BY id;
