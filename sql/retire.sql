WITH status AS MATERIALIZED (
  SELECT x.skill, CASE
    WHEN NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE name=x.source AND sql=x.ddl) THEN 'schema changed'
    WHEN NOT EXISTS(SELECT 1 FROM skills WHERE skill=x.skill AND section='reads' AND body=x.template) THEN 'skill changed'
  END AS reason FROM _specializations x
  WHERE retired IS NULL OR retired IN ('schema changed','skill changed')
)
UPDATE _specializations AS x SET retired=status.reason FROM status
WHERE x.skill=status.skill AND x.retired IS NOT status.reason
