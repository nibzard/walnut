SELECT turn, body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT skill, ok, input, proposal FROM _skill_runs LEFT JOIN _bindings USING(turn,call_id) ORDER BY result_id;
