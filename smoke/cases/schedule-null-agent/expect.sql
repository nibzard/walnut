SELECT id, closed, due_at > unixepoch(), repeat_seconds, error, prompt FROM _schedules ORDER BY id;
SELECT id, schedule_id, done, turn_id IS NOT NULL, attempts, error FROM _jobs ORDER BY id;
SELECT id, budget, owner, agent, substr(task, 1, 40), state, result FROM _team_tasks ORDER BY id;
SELECT name, substr(role, 1, 40), kind, active FROM _team_agents ORDER BY name;
SELECT session, kind, coalesce(body->>'output', body->>'answer') FROM _log WHERE kind IN ('result', 'end') ORDER BY id;
SELECT id, owner, substr(scope, 1, 10), max_agents, max_depth, max_tokens, tokens > 0 FROM _team_budgets ORDER BY id;
SELECT count(*) FROM _job_failures;
