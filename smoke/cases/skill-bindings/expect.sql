SELECT session, turn, body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT turn, call_id, skill, language, ok, result_id FROM _skill_runs ORDER BY result_id;
SELECT turn, call_id, value FROM _skill_inputs ORDER BY turn, call_id;
SELECT turn, call_id, proposal, input FROM _bindings ORDER BY turn, call_id;
SELECT id, skill, turn, frozen, verified, holdout, spec FROM _proposals ORDER BY id;
