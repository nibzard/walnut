SELECT session, body->>'call_id', body->>'output' FROM _log WHERE kind='result' AND body->>'call_id'!='ask' ORDER BY session, id;
SELECT session, json_extract(body,'$') FROM _log WHERE kind='links' ORDER BY id;
