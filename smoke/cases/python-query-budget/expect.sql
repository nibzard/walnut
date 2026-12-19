SELECT id, replace(json_extract(body,'$.output'), char(10), ' | ') FROM _log WHERE kind='result' ORDER BY id;
SELECT call_id, seq, ok, length(response) FROM _wasm_effects ORDER BY turn, call_id, seq;
