SELECT id, request_key, agent, session, state, result FROM _team_tasks ORDER BY id;
SELECT task, needs FROM _team_dependencies ORDER BY task, needs;
SELECT count(*) FROM _log WHERE session = 'agent-team-1' AND kind = 'user';
SELECT body->>'output' FROM _log WHERE session = 'agent-parent' AND kind = 'result' ORDER BY id;
