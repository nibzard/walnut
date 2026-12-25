SELECT r.value->>'path' FROM json_each(walnut_requests()) r;
SELECT kind, substr(body,1,90) FROM _log WHERE kind IN ('error','end') ORDER BY id;
