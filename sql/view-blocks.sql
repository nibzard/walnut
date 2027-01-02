WITH given AS (
  SELECT json_type(?1)='object' AND json_type(?1,'$.view') IS NOT NULL AS named
), body AS (
  SELECT named,CASE WHEN named THEN ?1->'view' ELSE ?1 END AS v FROM given
), list AS (
  SELECT named,CASE WHEN json_type(v)='object' AND (NOT named OR (SELECT count(*) FROM json_each(v)
      WHERE key IN ('stats','chart','table','image','draw','input','button'))=1)
    THEN json_array(json(v)) ELSE v END AS v FROM body
), checked AS (
  SELECT b.value->'text' IS NOT NULL AND (SELECT count(*) FROM json_each(b.value))=1 AS words,
    b.type='object' AND (
      b.value->>'chart' IS NOT NULL AND json_type(b.value,'$.data') IN ('array','object')
      OR json_type(b.value,'$.table') IN ('array','object') OR json_type(b.value,'$.stats')='array'
      OR json_type(b.value,'$.draw.shapes')='array'
      OR json_type(b.value,'$.input')='text' AND (b.value->'choices' IS NOT NULL OR b.value->'max' IS NOT NULL)
      OR json_type(b.value,'$.button')='text' AND b.value->>'say' IS NOT NULL) AS drawn
  FROM list,json_each(CASE WHEN json_type(list.v)='array' THEN list.v ELSE '[]' END) b
)
SELECT CASE WHEN named OR (SELECT coalesce(min(coalesce(drawn,0) OR words),0) AND max(coalesce(drawn,0)) FROM checked)
  THEN json_object('view',json(v)) END FROM list
