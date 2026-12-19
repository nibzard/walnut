SELECT v.key, v.value->>'$[0]', v.value->>'$[1]', v.value->>'$[3]', json_extract(v.value, '$[4].authorization')
FROM json_each(walnut_routes()) v;
SELECT * FROM seen;
SELECT name, headers FROM _mcp_servers ORDER BY name;
SELECT * FROM _mcp_oauth;
