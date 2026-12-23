SELECT id, request_key, state, result FROM _team_tasks ORDER BY id;
SELECT task, needs FROM _team_dependencies ORDER BY task, needs;
SELECT body->'dependency results' FROM _log WHERE session = 'agent-team-3' AND kind = 'context';
SELECT body->>'output' FROM _log WHERE session = 'agent-parent' AND kind = 'result' ORDER BY id;
