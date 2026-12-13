WITH batches(data,held) AS (
  SELECT ?1,0 UNION ALL SELECT ?2,1 WHERE ?2 IS NOT NULL
), examples AS (
  SELECT held,CASE WHEN j.type='array' THEN j.value END AS pair
  FROM batches,json_each(data,'$.cases') j
  WHERE json_type(data,'$.cases')='array'
), cases AS (
  SELECT held,pair->>0 AS result,json(pair->1) AS input FROM examples
  WHERE json_array_length(pair)=2 AND json_type(pair,'$[0]')='integer'
)
SELECT result,input,held FROM cases ORDER BY held LIMIT 17
