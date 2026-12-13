SELECT d.id,d.query FROM _team_drafts d JOIN _team_reuse u ON d.id=u.draft
JOIN _log l ON l.turn=u.turn AND l.kind='end' LEFT JOIN _team_tasks t ON t.turn=u.turn
WHERE d.promoted IS NULL AND (t.id IS NULL OR t.state='done')
  AND NOT EXISTS(SELECT 1 FROM _read_examples e JOIN _specializations x USING(template,ddl)
    WHERE e.draft=d.id AND e.turn=?1 AND x.retired IS NULL)
  AND d.id IN (SELECT draft FROM _team_reuse WHERE turn=?1)
GROUP BY d.id HAVING count(DISTINCT u.turn)>=(SELECT reuses FROM _learning_policy)
