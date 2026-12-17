SELECT count(*), min(length(i.value->>'output')), count(DISTINCT i.value)
FROM json_each(walnut_requests()) r, json_each(r.value,'$.body.input') i
WHERE i.value->>'call_id'='a' AND i.value->>'type'='function_call_output';
SELECT sum(cached), sum(cache_write_tokens), count(cache_write_tokens) FROM _usage;
SELECT count(*) FROM json_each(walnut_requests(),'$[0].body.input') WHERE value->>'content' LIKE '%Batch independent reads%0 to 5 context lines%';
