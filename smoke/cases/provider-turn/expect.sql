SELECT value->>'$[1]', value->>'$[4].authorization', value->>'$[3].model' FROM json_each(walnut_routes());
SELECT value->>'path', value->>'$.body.model' FROM json_each(walnut_requests());
SELECT session, kind, model FROM _usage ORDER BY id;
SELECT body->>'answer' FROM _log WHERE kind='end' ORDER BY id;
SELECT name, secret FROM _providers;
SELECT walnut_mode();
