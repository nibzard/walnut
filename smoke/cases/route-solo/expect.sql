SELECT body->>'$.context."Luna delegation suggestion"' FROM _log WHERE kind='route';
SELECT count(*) FROM json_each(walnut_requests()) r, json_each(CASE WHEN r.value->>'path'='/responses' THEN r.value END,'$.body.input') i
WHERE i.value->>'content' LIKE '%Luna delegation suggestion%solo%';
