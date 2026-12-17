SELECT kind, CASE kind WHEN 'result' THEN body->>'output' WHEN 'summary' THEN body->>'text' END FROM _log ORDER BY id;
SELECT count(*) FROM json_each(walnut_requests()) WHERE value->>'$.body.tool_choice'='none'
