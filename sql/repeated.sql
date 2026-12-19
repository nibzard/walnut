SELECT d.id,d.query FROM _team_drafts d JOIN _team_reuse e ON d.id=e.draft
{finished}
WHERE d.promoted IS NULL
  AND NOT EXISTS(SELECT 1 FROM _read_examples e JOIN _specializations x USING(template,ddl)
    WHERE e.draft=d.id AND e.turn=?1 AND x.retired IS NULL)
  AND d.id IN (SELECT draft FROM _team_reuse WHERE turn=?1)
GROUP BY d.id HAVING count(DISTINCT e.turn)>=(SELECT reuses FROM _learning_policy)
