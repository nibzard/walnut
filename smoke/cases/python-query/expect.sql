SELECT json_extract(body,'$.output') FROM _log WHERE kind='result' ORDER BY id;
SELECT seq, kind, ok, length(response), length(request) FROM _wasm_effects ORDER BY seq;
