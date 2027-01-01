SELECT body->>'call_id', CASE WHEN instr(body->>'output','host_call denied') THEN 'host_call denied' ELSE body->>'output' END FROM _log WHERE kind='result' ORDER BY id;
SELECT count(*) FROM _artifacts;
SELECT count(*) FROM json_each(walnut_routes());
