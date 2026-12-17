SELECT id, turn, length(body->>'output') AS characters,
       substr(body->>'output',1,2000) AS excerpt
FROM _log
WHERE id=:value AND kind='result'
  AND session=(SELECT session FROM _log WHERE id=:turn AND kind='user')
