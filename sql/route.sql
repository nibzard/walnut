WITH selected AS (
  SELECT v.value->>0 AS skill,v.value->>1 AS section,v.value->>2 AS description,
    CASE WHEN s.section NOT IN ('python','reads','sql','wasm','wat','wasi','cpython') THEN substr(s.body,1,1201) END AS body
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
    'Luna delegation suggestion',nullif(?2->>'$.delegation.choice','solo'))) AS data
  FROM filtered
)
SELECT json_object('effort',coalesce(?2->>'$.effort.choice',(SELECT v FROM _config WHERE k='effort'),'medium'),
  'confidence',?2->>'$.effort.confidence','context',json(data),
  'compact',json(CASE WHEN ?2->>'$.compact.probability'>=0.8 THEN 'true' ELSE 'false' END),
  'retain',?2->>'$.retain.choice') FROM context
