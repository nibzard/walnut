SELECT id, request_key, model, state, result FROM _team_tasks ORDER BY id;
SELECT session, model FROM _usage WHERE session LIKE 'agent-team-%' AND kind = 'model' ORDER BY session, id;
SELECT body->>'output' FROM _log WHERE session = 'agent-parent' AND kind = 'result' ORDER BY id;
