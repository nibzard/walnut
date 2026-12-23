WITH journal AS (
  SELECT id,kind,body FROM _log WHERE turn=?1 AND (?2 IS NULL OR session=?2)
), totals AS (
  SELECT sum(tok_in+tok_out) AS tokens, sum(cached) AS cached, sum(tok_in) AS input,
         sum(secs) AS seconds FROM _usage_turns t JOIN _usage u ON u.id=t.usage WHERE t.turn=?1
), calls AS (
  SELECT j.id, i.key AS position, i.value->>'call_id' AS call_id,
    CASE WHEN json_valid(i.value->>'arguments') THEN json_extract(i.value->>'arguments','$.language') END AS language
  FROM journal j, json_each(j.body) i WHERE j.kind IN ('model','direct') AND i.value->>'type'='function_call'
), report AS (
  SELECT id, -1 AS position, 'turn' AS action,
    CASE WHEN EXISTS(SELECT 1 FROM journal WHERE kind='end' AND json_type(body,'$.answer')='text')
      THEN 'complete' ELSE 'unfinished' END AS state,
    printf('%d calls, %d tokens, %.1f%% cached, %.2fs model time',
      (SELECT count(*) FROM calls),tokens,100.0*cached/nullif(input,0),seconds) AS details
  FROM journal,totals WHERE kind='user'
  UNION ALL
  SELECT c.id,c.position,
    CASE WHEN language IN ('reads','sql','python','lua','skill','wasm','wat','wasi') THEN language ELSE 'tool' END,
    CASE WHEN r.id IS NULL THEN 'pending' WHEN r.body->>'output' LIKE 'error:%' THEN 'error' ELSE 'returned' END,
    CASE WHEN r.id IS NOT NULL THEN printf('result %d, %d characters',r.id,length(r.body->>'output')) END
  FROM calls c LEFT JOIN journal r ON r.kind='result' AND r.body->>'call_id'=c.call_id
    AND r.id>c.id AND NOT EXISTS(SELECT 1 FROM journal m WHERE m.kind IN ('model','direct') AND m.id BETWEEN c.id+1 AND r.id)
  UNION ALL
  SELECT d.id,i.key,'direct',i.value->>'state',coalesce((i.value->>'skill')||coalesce(': '||(i.value->>'reason'),''),i.value->>'reason')
  FROM journal d,json_each(d.body) i WHERE d.kind='direct' AND i.value->>'type'='dispatch'
  UNION ALL
  SELECT id,0,'summary','saved',NULL FROM journal WHERE kind='summary'
)
SELECT id AS Journal,action AS Action,state AS State,details AS Details FROM report ORDER BY id,position
