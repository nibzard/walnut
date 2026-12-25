SELECT state, count(*) FROM _team_tasks GROUP BY state;
SELECT body->>'answer' FROM _log WHERE session='agent-parent' AND kind='end';
