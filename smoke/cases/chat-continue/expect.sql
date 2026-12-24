SELECT count(*) FROM _log WHERE kind='user' AND session NOT LIKE 'agent-%';
SELECT state, attempts FROM _team_tasks;
SELECT body->>'answer' FROM _log WHERE kind='end' ORDER BY id;
