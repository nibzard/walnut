SELECT count(*) FROM json_each(walnut_routes());
SELECT session, kind, replace(body, walnut_url(), '$URL') FROM _log WHERE kind IN ('error','end') ORDER BY id;
