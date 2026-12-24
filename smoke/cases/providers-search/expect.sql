SELECT value->>'$[3].method', value->>'$[3].params.name', value->>'$[3].params.arguments', value->>'$[4].authorization' FROM json_each(walnut_routes()) WHERE value->>'$[3].method' LIKE 'tools/%';
SELECT session, body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT kind, model, tok_in, count(*) FROM _usage WHERE kind='search' GROUP BY model ORDER BY model;
SELECT name, headers, policy, auto FROM _mcp_servers;
SELECT name FROM _secrets;
