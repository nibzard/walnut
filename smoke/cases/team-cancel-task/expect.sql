SELECT id, owner, agent, session, state, result FROM _team_tasks ORDER BY id;
SELECT session, kind, substr(body->>'output', 1, 110) FROM _log WHERE kind IN ('result') ORDER BY id;
SELECT id, sender, recipient, kind, body FROM _team_messages ORDER BY id;
SELECT topic, sender, body FROM _team_events ORDER BY id;
