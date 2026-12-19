SELECT session, kind, substr(body->>'output', -62) FROM _log WHERE kind IN ('result','end') ORDER BY id;
SELECT rowid, content FROM ft ORDER BY rowid;
SELECT label, state, diff_summary FROM _wasm_branches ORDER BY rowid;
SELECT call_id, seq, kind, ok,
       replace(replace(response, (SELECT id FROM _wasm_branches WHERE label='grow'), '<grow>'),
               (SELECT id FROM _wasm_branches WHERE label='trim'), '<trim>')
FROM _wasm_effects ORDER BY turn, call_id, seq;
SELECT count(*) FROM _undo;
