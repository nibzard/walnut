SELECT id, kind, CASE kind WHEN 'summary' THEN body->>'keep_from' || ' ' || json_extract(body,'$.text') WHEN 'user' THEN json_extract(body,'$') WHEN 'end' THEN json_extract(body,'$.answer') ELSE '' END FROM _log ORDER BY id;
SELECT key, (SELECT count(*) FROM json_each(r.value, '$.body.input') i WHERE i.value->>'content' LIKE '%MAILBODY-INSIDE%') FROM json_each(walnut_requests()) r;
SELECT kind FROM _usage ORDER BY rowid;
