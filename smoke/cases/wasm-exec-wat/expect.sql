SELECT turn, kind, substr(body->>'output', 1, 47) FROM _log WHERE session = 'wasm-cli' AND kind IN ('result', 'end') ORDER BY id;
