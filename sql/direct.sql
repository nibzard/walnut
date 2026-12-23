WITH offered AS (
  SELECT DISTINCT v.value->>0 AS skill FROM _log l, json_each(l.body,'$."matching skills"') v
  WHERE l.turn=?1 AND l.kind='context'
), programs AS (
  SELECT p.skill,1 AS json,p.language,p.code,
    (SELECT json_group_array(json_object('request',substr(u.body->>'$',1,400),'input',json(c.value->1)))
     FROM (SELECT value FROM json_each(q.spec,'$.cases') UNION ALL SELECT value FROM json_each(q.holdout,'$.cases')) c
     JOIN _log r ON r.id=c.value->>0 JOIN _log u ON u.id=r.turn) AS examples
  FROM offered JOIN _verified_programs p USING(skill) JOIN _proposals q ON q.id=p.id
  WHERE p.current AND p.language IN ('reads','python','lua') AND p.schema_hash=(SELECT digest FROM _replay_schema)
  UNION ALL
  SELECT x.skill,0,'reads',x.template,
    (SELECT json_group_array(json_object('request',substr(u.body->>'$',1,400),'input',e.value))
     FROM (SELECT turn,value FROM _read_examples WHERE template=x.template AND ddl=x.ddl ORDER BY turn LIMIT 4) e
     JOIN _log u ON u.id=e.turn)
  FROM offered JOIN _specializations x USING(skill)
  WHERE x.retired IS NULL
    AND EXISTS(SELECT 1 FROM skills WHERE skill=x.skill AND section='reads' AND body=x.template)
    AND EXISTS(SELECT 1 FROM sqlite_schema WHERE name=x.source AND sql=x.ddl)
  UNION ALL
  SELECT k.skill,0,'reads',d.query,
    (SELECT json_group_array(json_object('request',substr(u.body->>'$',1,400),'input',NULL))
     FROM (SELECT turn FROM _team_reuse WHERE draft=d.id ORDER BY turn LIMIT 4) e JOIN _log u ON u.id=e.turn)
  FROM offered JOIN _query_checks k USING(skill) JOIN _team_drafts d ON d.promoted=k.skill
  JOIN skills s ON s.skill=k.skill AND s.section='reads' AND s.body=d.query
  WHERE k.schema_hash=(SELECT digest FROM _replay_schema)
), shapes AS (
  SELECT skill,json,language,code,examples,
    (SELECT CASE WHEN count(DISTINCT shape)=1 THEN max(shape) END FROM (
      SELECT json_group_array(json_array(t.fullkey,t.type) ORDER BY t.id) AS shape
      FROM json_each(examples) e, json_tree(e.value->'input') t GROUP BY e.key)) AS shape
  FROM programs
)
SELECT skill,json,language,code,coalesce((SELECT body FROM skills WHERE skill=shapes.skill AND section='description'),''),examples,shape
FROM shapes WHERE shape IS NOT NULL ORDER BY skill
