SELECT c.value->>'label', c.value->>'ok', c.value->>'detail' FROM _log l, json_each(l.body->>'output','$.candidates') c WHERE l.kind='result' AND l.body->>'call_id'='race';
SELECT body->>'output' FROM _log WHERE kind='result' AND body->>'call_id'='check';
SELECT count(*) FROM _local_edits;
SELECT count(*) FROM sqlite_schema WHERE name='seen';
SELECT label, state FROM _wasm_branches ORDER BY label;
