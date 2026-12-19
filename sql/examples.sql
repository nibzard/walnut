WITH eligible AS NOT MATERIALIZED (
  SELECT e.*,d.query FROM _read_examples e JOIN _team_drafts d ON d.id=e.draft
  {finished}
  WHERE EXISTS(SELECT 1 FROM sqlite_schema WHERE name=e.source AND sql=e.ddl)
)
SELECT a.template,a.source,a.ddl,a.draft,b.draft,a.query,a.value,b.query,b.value
FROM eligible a JOIN eligible b USING(template,ddl)
WHERE a.turn=? AND b.turn<>a.turn AND a.value<>b.value
  AND NOT EXISTS(SELECT 1 FROM _specializations x WHERE x.template=a.template AND x.ddl=a.ddl AND x.retired IS NULL)
ORDER BY b.turn DESC,a.draft,b.draft LIMIT 1
