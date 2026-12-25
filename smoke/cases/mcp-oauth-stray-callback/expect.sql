SELECT v.value->>'$[3]' FROM json_each(walnut_routes()) v WHERE v.value->>'$[1]'='/token';
SELECT server, access_token FROM _mcp_oauth;
