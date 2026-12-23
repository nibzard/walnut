SELECT DISTINCT json_extract(input,?3) FROM (
  SELECT value->'input' AS input FROM json_each(?1)
  UNION ALL
  SELECT b.input FROM _bindings b JOIN _skill_runs r USING(turn,call_id) WHERE r.skill=?2 AND r.ok
) WHERE json_type(input,?3)='text' ORDER BY 1
