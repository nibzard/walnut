SELECT r.skill,i.value,
  coalesce((SELECT body FROM skills WHERE skill=r.skill AND section='description'),''),
  l.body->>'output'
FROM _skill_runs r
JOIN _skill_inputs i ON i.turn=r.turn AND i.call_id=r.call_id
JOIN _log l ON l.id=r.result_id
WHERE r.turn=?1 AND r.ok=1 AND r.language='reads'
  AND r.skill NOT IN (SELECT value FROM json_each(?2))
  AND EXISTS(SELECT 1 FROM skills s WHERE s.skill=r.skill AND s.section='reads' AND s.body=r.code)
ORDER BY r.rowid DESC LIMIT 1
