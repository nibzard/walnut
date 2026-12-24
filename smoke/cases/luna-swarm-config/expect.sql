SELECT b.id, CASE WHEN l.session LIKE 'agent-%' THEN l.session ELSE 'chat' END, b.max_agents, b.max_depth,
  l.body->>'$.swarm.choice', l.body->>'$.swarm.workers', l.body->>'$.swarm.max_agents', l.body->>'$.swarm.model'
FROM _team_budgets b JOIN _log l ON l.turn=CAST(substr(b.scope,6) AS INTEGER) AND l.kind='route' ORDER BY b.id;
SELECT b.id, t.model, t.state, count(*) FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget GROUP BY 1,2,3 ORDER BY 1,2,3;
SELECT b.id, u.model, count(*) FROM _usage u JOIN _usage_turns m ON m.usage=u.id JOIN _team_tasks t ON t.turn=m.turn
JOIN _team_budgets b ON b.id=t.budget WHERE u.kind='model' GROUP BY 1,2 ORDER BY 1,2;
WITH parents AS (
  SELECT CASE WHEN r.value->>'$.body.prompt_cache_key' GLOB 'agent-*' THEN r.value->>'$.body.prompt_cache_key' ELSE 'chat' END AS who, i.value->>'content' AS c
  FROM json_each(walnut_requests()) r, json_each(r.value->>'$.body.input') i
  WHERE r.value->>'path'='/responses' AND r.value->>'$.body.prompt_cache_key' NOT GLOB 'agent-team-*')
SELECT DISTINCT who,
  CASE WHEN instr(c,'The swarm profile')>0 THEN substr(c, instr(c,'The swarm profile'), instr(c,' at a time.')-instr(c,'The swarm profile')) END,
  CASE WHEN instr(c,'Default worker model')>0 THEN substr(substr(c, instr(c,'Default worker model')), 1, instr(substr(c, instr(c,'Default worker model')),'.')) END
FROM parents WHERE c LIKE '%Turn permissions%' ORDER BY who;
SELECT r.value->>'$.body.input', (SELECT group_concat(q.value->>'name', ',') FROM json_each(r.value,'$.body.questions') q)
FROM json_each(walnut_requests()) r WHERE r.value->>'path'='/decisions' AND json_array_length(r.value->>'$.body.questions')>2 ORDER BY r.key;
SELECT count(*) FROM json_each(walnut_requests()) r WHERE r.value->>'path'='/decisions';
