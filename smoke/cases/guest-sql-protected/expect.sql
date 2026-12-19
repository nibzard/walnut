SELECT turn, seq, kind, ok, request->>'kind', response FROM _wasm_effects ORDER BY turn, seq;
SELECT kind, body->>'output', body->>'answer', body->>'owner' FROM _log WHERE session = 'agent-s' AND kind IN ('result','end') ORDER BY id;
SELECT count(*) FROM _log WHERE body = 'x';
SELECT count(*) FROM _undo;
