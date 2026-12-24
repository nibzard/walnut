SELECT state, attempts, error FROM _team_tasks;
SELECT body->>'answer' FROM _log WHERE session='agent-parent' AND kind='end';
