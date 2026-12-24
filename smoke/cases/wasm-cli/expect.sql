SELECT name, abi, source_lang, source_sha256, source IS NULL, precompiled_key IS NOT NULL FROM _wasm_artifacts ORDER BY name;
SELECT turn, kind, substr(body->>'output', 1, 47) FROM _log WHERE session = 'wasm-cli' AND kind IN ('result', 'end') ORDER BY id;
