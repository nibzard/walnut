WITH active AS (
  SELECT coalesce((SELECT body->>'keep_from' FROM _log
    WHERE turn=:turn AND kind='summary' ORDER BY id DESC LIMIT 1), :turn) AS first
)
SELECT id, body->>'call_id' AS call_id, length(body->>'output') AS characters,
       (length(body->>'output')+3)/4 AS approx_tokens
FROM _log, active
WHERE turn=:turn AND kind='result' AND id>=first
ORDER BY characters DESC, id LIMIT 30
