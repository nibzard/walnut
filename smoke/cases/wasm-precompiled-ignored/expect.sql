SELECT name, length(wasm) > 0, precompiled IS NULL, precompiled_key IS NULL FROM _wasm_artifacts ORDER BY name;
SELECT count(DISTINCT precompiled) FROM _wasm_artifacts WHERE name IN ('rev', 'r42');
