WITH catalog AS (
  SELECT s.skill,s.section,
    CASE WHEN s.section IN ('python','reads','sql')
      THEN substr(d.body,1,160) END AS description,
    lower(replace(replace(s.skill,'-',' '),'_',' ')) AS name
  FROM skills s LEFT JOIN skills d ON d.skill=s.skill AND d.section='description'
  WHERE s.section NOT IN ('description','lua')
    AND length(s.skill) BETWEEN 1 AND 160 AND length(s.section)<=240
), ranked AS (
  SELECT skill,section,description,
    max(lower(skill)=term.value) AS exact,
    sum(CASE WHEN instr(' '||name,' '||term.value)>0 THEN 3 ELSE 1 END) AS relevance
  FROM catalog JOIN json_each(?1) term ON
    instr(' '||name,' '||term.value)>0 OR
    instr(' '||lower(coalesce(description,section)),' '||term.value)>0
  GROUP BY skill,section
  ORDER BY exact DESC,relevance DESC,skill,section LIMIT 5
)
SELECT json_group_array(json_array(skill,section,description)) FROM ranked
