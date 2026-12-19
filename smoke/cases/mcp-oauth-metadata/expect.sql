SELECT v.key, v.value->>'$[0]', v.value->>'$[1]', v.value->>'$[3]' FROM json_each(walnut_routes()) v;
SELECT name, argv IS NULL, policy FROM _mcp_servers;
SELECT count(*) FROM _mcp_oauth;
