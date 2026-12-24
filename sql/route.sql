WITH selected AS (
  SELECT v.value->>0 AS skill,v.value->>1 AS section,v.value->>2 AS description,
    CASE WHEN s.section NOT IN ('python','lua','reads','sql','wasm','wat','wasi') THEN substr(s.body,1,1201) END AS body
  FROM json_each(?1,'$."matching skills"') v JOIN skills s ON s.skill=v.value->>0 AND s.section=v.value->>1
  WHERE CAST(v.key AS TEXT)=?2->>'$.skill.choice'
), filtered AS (
  SELECT json_group_object(key,CASE WHEN type IN ('object','array') THEN json(value) ELSE value END) AS data FROM json_each(?1)
  WHERE key!='imports'
  AND (key NOT LIKE 'past chats%' OR coalesce(?2->>'$.memory.probability',1)>=0.25)
  AND (key!='matching skills' OR (coalesce(?2->>'$.skill.choice','')!='none' AND NOT EXISTS(SELECT 1 FROM selected)))
), context AS (
  SELECT json_patch(json_patch(data,coalesce((SELECT CASE WHEN body IS NULL THEN
    json_object('executable skill',json_object('language','skill','code',skill,'description',description))
    ELSE json_object(CASE WHEN length(body)>1200 THEN 'skill excerpt' ELSE 'skill' END,
    json_array(skill,section,substr(body,1,1200))) END FROM selected),'{}')),
    json_object('import tables and headings (c1,c2,... in order)',
      CASE WHEN coalesce(?2->>'$.schema.probability',1)>=0.4 THEN json(?1->'imports') END,
    'Luna delegation suggestion',?2->>'$.delegation.choice')) AS data
  FROM filtered
), swarm AS (
  SELECT CASE ?2->>'$.swarm.choice' WHEN 'team' THEN 4 WHEN 'fleet' THEN 16 WHEN 'massive' THEN 32 END AS workers,
    CASE ?2->>'$.swarm.choice' WHEN 'team' THEN 8 WHEN 'fleet' THEN 64 WHEN 'massive' THEN 1000 END AS agents
  WHERE ?2->>'$.swarm.choice' IN ('team','fleet','massive') AND coalesce(?2->>'$.delegation.choice','')!='solo'
), tier AS (
  SELECT CASE ?2->>'$.worker.choice' WHEN 'cheap' THEN (SELECT trim(v) FROM _config WHERE k='team_model_cheap')
    WHEN 'strong' THEN (SELECT trim(v) FROM _config WHERE k='team_model_strong') END AS name
  WHERE NOT EXISTS(SELECT 1 FROM _config WHERE k='team_model' AND nullif(trim(v),'') IS NOT NULL)
), plan AS (
  SELECT min(32,max(1,coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='team_workers'),workers))) AS workers,
    coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='team_max_agents'),
      CASE WHEN coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='team_swarm_max_agents'),0)>0
        THEN min(agents,(SELECT CAST(v AS INTEGER) FROM _config WHERE k='team_swarm_max_agents'))
        ELSE agents END) AS max_agents,
    coalesce((SELECT nullif(trim(v),'') FROM _config WHERE k='team_model'),(SELECT name FROM tier
      WHERE nullif(trim(name),'') IS NOT NULL AND (nullif(trim((SELECT v FROM _config WHERE k='team_models')),'') IS NULL
        OR instr(','||replace((SELECT v FROM _config WHERE k='team_models'),' ','')||',', ','||name||',')>0))) AS model
  FROM swarm
)
SELECT json_patch(json_object('effort',coalesce(?2->>'$.effort.choice',(SELECT v FROM _config WHERE k='effort'),'medium'),
  'confidence',?2->>'$.effort.confidence','context',json(data),
  'compact',json(CASE WHEN ?2->>'$.compact.probability'>=0.8 THEN 'true' ELSE 'false' END),
  'retain',?2->>'$.retain.choice'),
  coalesce((SELECT json_object('swarm',json_object('choice',?2->>'$.swarm.choice','workers',workers,'max_agents',max_agents,'model',model)) FROM plan),'{}')) FROM context
