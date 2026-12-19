SELECT task, path LIKE '%/work' FROM _team_roots ORDER BY task;
SELECT id, owner, agent, state, result FROM _team_tasks ORDER BY id;
SELECT session, kind, body FROM _log WHERE kind = 'permissions' ORDER BY id;
SELECT session, kind, body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
