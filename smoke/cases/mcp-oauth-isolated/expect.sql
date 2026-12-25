SELECT server, access_token, refresh_token, expires_at>unixepoch() FROM _mcp_oauth;
SELECT v.value->>'$[1]', json_extract(v.value,'$[4].authorization') FROM json_each(walnut_routes()) v WHERE v.value->>'$[0]'='POST';
SELECT state, result FROM _team_tasks;
SELECT i.value->>'output' FROM json_each(walnut_requests()) r, json_each(r.value,'$.body.input') i WHERE i.value->>'call_id'='add';
