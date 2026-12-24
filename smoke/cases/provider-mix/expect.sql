SELECT value->>'$[1]', value->>'$[4].authorization', value->>'$[3].model' FROM json_each(walnut_routes());
SELECT value->>'path', value->>'$.body.model', value->>'$.body.tools[0].type' FROM json_each(walnut_requests());
SELECT kind, model, count(*) FROM _usage GROUP BY kind, model ORDER BY kind, model;
SELECT session, body->>'answer' FROM _log WHERE kind='end' ORDER BY id;
