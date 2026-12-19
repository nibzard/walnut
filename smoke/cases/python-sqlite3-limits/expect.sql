SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT ok, substr(response, 1, 110) FROM _wasm_effects WHERE ok = 0 ORDER BY seq;
