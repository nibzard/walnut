WITH offered AS (
  SELECT DISTINCT v.value->>0 AS skill FROM _log l, json_each(l.body,'$."matching skills"') v
  WHERE l.turn=?1 AND l.kind='context'
), programs AS (
  SELECT p.skill,p.language,p.code,
    (SELECT json_group_array(json_object('request',substr(u.body->>'$',1,400),'input',json(c.value->1)))
     FROM (SELECT value FROM json_each(q.spec,'$.cases') UNION ALL SELECT value FROM json_each(q.holdout,'$.cases')) c
     JOIN _log r ON r.id=c.value->>0 JOIN _log u ON u.id=r.turn) AS examples
  FROM offered JOIN _verified_programs p USING(skill) JOIN _proposals q ON q.id=p.id
  WHERE p.current AND p.language IN ('reads','python','lua') AND p.schema_hash=(SELECT digest FROM _replay_schema)
), shapes AS (
  SELECT skill,language,code,examples,
    (SELECT CASE WHEN count(DISTINCT shape)=1 THEN max(shape) END FROM (
      SELECT json_group_array(json_array(t.fullkey,t.type) ORDER BY t.id) AS shape
      FROM json_each(examples) e, json_tree(e.value->'input') t GROUP BY e.key)) AS shape
  FROM programs
)
SELECT skill,language,code,coalesce((SELECT body FROM skills WHERE skill=shapes.skill AND section='description'),''),examples,shape
FROM shapes WHERE shape IS NOT NULL ORDER BY skill
