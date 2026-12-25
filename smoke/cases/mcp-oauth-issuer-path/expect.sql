SELECT v.key, v.value->>'$[0]', v.value->>'$[1]' FROM json_each(walnut_routes()) v;
SELECT server, access_token FROM _mcp_oauth ORDER BY server;
