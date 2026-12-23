SELECT session, kind, body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT turn, call_id, seq, kind, ok, length(response) > 262144 AS over_256k FROM _wasm_effects ORDER BY turn, call_id, seq;
SELECT path, size FROM fs_entries WHERE kind = 'file' ORDER BY path;
