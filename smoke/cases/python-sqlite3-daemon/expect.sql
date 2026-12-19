SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT k, v FROM public ORDER BY rowid;
SELECT seq, ok, json_extract(response,'$.rowcount') FROM _wasm_effects WHERE kind = 'db_query' ORDER BY seq;
