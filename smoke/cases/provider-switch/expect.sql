SELECT 'zai', r.key, i.value->>'type', i.value->>'id', i.value->>'call_id' FROM json_each(walnut_routes()) r, json_each(r.value,'$[3].input') i WHERE i.value->>'type' IS NOT NULL ORDER BY r.key, i.key;
SELECT 'default', r.key, i.value->>'type', i.value->>'id', i.value->>'call_id' FROM json_each(walnut_requests()) r, json_each(r.value,'$.body.input') i WHERE i.value->>'type' IS NOT NULL ORDER BY r.key, i.key;
SELECT kind, body FROM _log WHERE kind IN ('error','end') ORDER BY id;
