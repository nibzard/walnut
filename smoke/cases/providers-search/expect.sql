SELECT value->>'$[3].method', value->>'$[3].params.name', value->>'$[3].params.arguments', value->>'$[4].authorization' FROM json_each(walnut_routes()) WHERE value->>'$[3].method' LIKE 'tools/%';
SELECT session, body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT kind, model, count(*) FROM _usage WHERE kind IN ('search','mcp') GROUP BY kind, model ORDER BY kind, model;
SELECT name, headers, policy, auto, title FROM _mcp_servers;
SELECT server, attached, count(*) FROM _mcp_chats GROUP BY server, attached;
SELECT k, v FROM _config WHERE k LIKE 'search%' ORDER BY k;
SELECT name FROM _secrets;
