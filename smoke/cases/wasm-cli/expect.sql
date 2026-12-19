SELECT name, abi, source_lang, source_sha256, source IS NULL, precompiled_key IS NOT NULL FROM _wasm_artifacts ORDER BY name;
SELECT skill, section FROM skills WHERE skill IN ('nopy', 'readskill', 'scalarpy', 'watskill') ORDER BY skill, section;
SELECT turn, kind, substr(body->>'output', 1, 47) FROM _log WHERE session = 'wasm-cli' AND kind IN ('result', 'end') ORDER BY id;
