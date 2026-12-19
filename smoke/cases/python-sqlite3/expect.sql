SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT rowid, k, v FROM public ORDER BY rowid;
SELECT ok, count(*), sum(json_extract(response,'$.rowcount') > 0) FROM _wasm_effects WHERE kind = 'db_query' GROUP BY ok;
SELECT count(*) FROM _wasm_effects WHERE kind <> 'db_query';
