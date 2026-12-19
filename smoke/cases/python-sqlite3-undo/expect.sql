SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT rowid, k, v FROM public ORDER BY rowid;
SELECT count(*) FROM _undo;
SELECT ok, count(*) FROM _wasm_effects GROUP BY ok;
