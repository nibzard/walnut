SELECT value->>'$[0]', value->>'$[1]', value->>'$[4].authorization', value->>'$[3].model' FROM json_each(walnut_routes());
SELECT value->>'path', value->>'$.body.model' FROM json_each(walnut_requests());
SELECT k, v FROM _config WHERE k IN ('model','luna','search_model','team_model','route','direct','luna_review') ORDER BY k;
SELECT name, replace(url, walnut_url(), '$URL'), secret FROM _providers ORDER BY name;
SELECT name, value, hosts FROM _secrets ORDER BY name;
SELECT walnut_mode();
