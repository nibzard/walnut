WITH RECURSIVE names(name,n) AS (
  SELECT ?1,1
  UNION ALL
  SELECT ?1||'-'||(n+1),n+1 FROM names
  WHERE EXISTS(SELECT 1 FROM skills WHERE skill=names.name
    UNION ALL SELECT 1 FROM _specializations WHERE skill=names.name
    UNION ALL SELECT 1 FROM _proposals WHERE skill=names.name AND verified IS NOT NULL)
)
SELECT name FROM names ORDER BY n DESC LIMIT 1
