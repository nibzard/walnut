WITH blocks AS (
  SELECT key+1 AS n,value AS b,CASE WHEN type<>'object' THEN NULL
    WHEN value->'image' IS NOT NULL THEN 'image'
    WHEN value->'chart' IS NOT NULL THEN 'chart' WHEN value->'table' IS NOT NULL THEN 'table'
    WHEN value->'stats' IS NOT NULL THEN 'stats' WHEN value->'draw' IS NOT NULL THEN 'draw'
    WHEN value->'input' IS NOT NULL THEN 'input' WHEN value->'button' IS NOT NULL THEN 'button'
    WHEN value->'text' IS NOT NULL THEN 'text' END AS kind
  FROM json_each(?1,'$.view')
), problems AS (
  SELECT 0 AS n,'view needs a list of 1 to 20 blocks, such as {view={{text=...},{table=rows}}}' AS problem WHERE json_type(?1,'$.view')<>'array' OR (SELECT count(*) FROM blocks) NOT BETWEEN 1 AND 20
  UNION ALL
  SELECT 0,'the view has '||length(?1)||' characters, the limit is 100000. Use LIMIT or an input' WHERE length(?1)>100000
  UNION ALL
  SELECT n,'each block needs one of stats, chart, table, image, text, input, button or draw' FROM blocks WHERE kind IS NULL
  UNION ALL
  SELECT n,'image needs an existing image artifact ID' FROM blocks WHERE kind='image'
    AND (json_type(b,'$.image')<>'integer' OR NOT EXISTS (
      SELECT 1 FROM main._artifacts WHERE id=b->>'image' AND lower(format) IN ('jpg','jpeg','png','webp','gif')))
  UNION ALL
  SELECT n,'stats needs a list of {label=...,value=...}' FROM blocks WHERE kind='stats'
    AND (json_type(b,'$.stats')<>'array' OR EXISTS(SELECT 1 FROM json_each(b,'$.stats') s
      WHERE s.type<>'object' OR s.value->>'label' IS NULL OR s.value->>'value' IS NULL))
  UNION ALL
  SELECT n,'chart must be bar, line, point, area or pie' FROM blocks WHERE kind='chart'
    AND coalesce(b->>'chart','') NOT IN ('bar','line','point','area','pie')
  UNION ALL
  SELECT n,'chart needs data=rows, x and y' FROM blocks WHERE kind='chart'
    AND (coalesce(json_type(b,'$.data'),'') NOT IN ('array','object') OR b->>'x' IS NULL OR b->>'y' IS NULL)
  UNION ALL
  SELECT n,'the data has no column '||c.value||'. It has '||(SELECT group_concat(DISTINCT v.key) FROM json_each(b,'$.data') r,json_each(r.value) v)
  FROM blocks,json_each(json_array(b->>'x',b->>'y',b->>'by')) c
  WHERE kind='chart' AND c.value IS NOT NULL AND json_array_length(b,'$.data')>0
    AND NOT EXISTS(SELECT 1 FROM json_each(b,'$.data') r,json_each(r.value) v WHERE v.key=c.value)
  UNION ALL
  SELECT n,'y must be a number in each row' FROM blocks WHERE kind='chart'
    AND EXISTS(SELECT 1 FROM json_each(b,'$.data') r,json_each(r.value) v WHERE v.key=b->>'y' AND v.type NOT IN ('integer','real','null'))
  UNION ALL
  SELECT n,'table needs a list of rows' FROM blocks WHERE kind='table'
    AND (json_type(b,'$.table') NOT IN ('array','object') OR EXISTS(SELECT 1 FROM json_each(b,'$.table') r WHERE r.type<>'object'))
  UNION ALL
  SELECT n,'input needs choices={...}, or numbers for min and max' FROM blocks WHERE kind='input'
    AND (json_type(b,'$.input')<>'text' OR coalesce(json_array_length(b,'$.choices'),0)=0
      AND NOT (coalesce(json_type(b,'$.min'),'') IN ('integer','real') AND coalesce(json_type(b,'$.max'),'') IN ('integer','real') AND b->>'min'<b->>'max'))
  UNION ALL
  SELECT n,'button needs a label and say="message"' FROM blocks WHERE kind='button'
    AND (json_type(b,'$.button')<>'text' OR coalesce(json_type(b,'$.say'),'')<>'text')
  UNION ALL
  SELECT n,'draw needs width, height and shapes' FROM blocks WHERE kind='draw'
    AND (coalesce(b->>'$.draw.width',0)<=0 OR coalesce(b->>'$.draw.height',0)<=0 OR coalesce(json_type(b,'$.draw.shapes'),'')<>'array')
  UNION ALL
  SELECT n,'each shape needs shape="rect", "ellipse", "circle", "line" or "text", with x and y as numbers' FROM blocks,json_each(b,'$.draw.shapes') s WHERE kind='draw'
    AND (s.type<>'object' OR coalesce(s.value->>'shape','') NOT IN ('rect','ellipse','circle','line','text')
      OR coalesce(json_type(s.value,'$.x'),'') NOT IN ('integer','real') OR coalesce(json_type(s.value,'$.y'),'') NOT IN ('integer','real'))
)
SELECT (SELECT CASE WHEN n>0 THEN 'view block '||n||': ' ELSE '' END||problem FROM problems ORDER BY n LIMIT 1),
  (SELECT group_concat(kind||CASE kind WHEN 'chart' THEN ' of '||json_array_length(b,'$.data')||' rows'
    WHEN 'table' THEN ' of '||json_array_length(b,'$.table')||' rows' ELSE '' END,', ') FROM blocks),
  ?1->'view'
