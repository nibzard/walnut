SELECT label, state, parent_turn, diff_summary FROM _wasm_branches ORDER BY rowid;
SELECT seq, kind, ok FROM _wasm_effects ORDER BY turn, seq;
SELECT kind, body->>'output' FROM _log WHERE kind IN ('result','end') ORDER BY id;
SELECT count(*) FROM _undo;
