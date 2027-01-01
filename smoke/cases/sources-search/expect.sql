SELECT session, turn, kind, body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT session, turn, kind, body->>'answer' FROM _log WHERE kind = 'end' ORDER BY id;
SELECT session, kind, tok_in, cached, tok_out FROM _usage ORDER BY id;
SELECT coalesce(json_extract(r.value, '$[3].prompt_cache_key'), '-'), json_extract(r.value, '$[3].tools[0].type')
FROM json_each(walnut_routes(), '$') r;
SELECT session, json_extract(body,'$') FROM _log WHERE kind='links' ORDER BY id;
