SELECT turn, body->>'output' FROM _log WHERE session = 'wasm-cli' AND kind = 'result' ORDER BY id;
SELECT turn, call_id, seq, kind, ok FROM _wasm_effects ORDER BY turn, seq;
SELECT path, kind, size FROM fs_entries ORDER BY path;
