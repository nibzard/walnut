SELECT body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT value->>'$.body.input' FROM json_each(walnut_requests()) WHERE value->>'$.body.tools[0].type'='web_search';
