SELECT turn, substr(body->>'output', 1, 54) FROM _log WHERE session = 'wasm-cli' AND kind = 'result' ORDER BY id;
SELECT turn, substr(body->>'output', max(1, length(body->>'output') - 59)),
       (SELECT count(*) FROM _wasm_effects e WHERE e.turn = _log.turn AND e.call_id = 'cli-' || _log.turn)
FROM _log WHERE session = 'wasm-cli' AND kind = 'result' ORDER BY id;
