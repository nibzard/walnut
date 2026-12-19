SELECT v.key, v.value->>'$[0]', v.value->>'$[1]', v.value->>'$[2]', v.value->>'$[3]', json_extract(v.value, '$[4].authorization')
FROM json_each(walnut_routes()) v WHERE v.value->>'$[1]' != '/authorize';
SELECT v.key, v.value->>'$[2]' FROM json_each(walnut_routes()) v WHERE v.value->>'$[1]' = '/authorize';
SELECT server, replace(issuer, walnut_url(), '$URL'), replace(auth_url, walnut_url(), '$URL'),
       replace(token_url, walnut_url(), '$URL'), client_id, client_secret, scope, access_token, refresh_token,
       expires_at IS NOT NULL FROM _mcp_oauth;
SELECT skill, section, body FROM skills WHERE skill LIKE 'mcp-%';
