SELECT json_array_length(walnut_requests());
SELECT session, kind, body FROM _log WHERE kind IN ('error','end') ORDER BY id;
