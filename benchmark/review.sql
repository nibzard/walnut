WITH request AS (
  SELECT json_extract(body,'$') AS prompt FROM _log WHERE id=?1
), results AS (
  SELECT id,body->>'output' AS output,
    EXISTS(SELECT 1 FROM _log w WHERE w.turn=?1 AND w.kind='waiting'
      AND w.body->>'call_id'=r.body->>'call_id') AS team
  FROM _log r WHERE turn=?1 AND kind='result'
), bounds AS (
  SELECT count(*) AS n,coalesce(sum(length(output)),0) AS size FROM results
), variants(cap,slots) AS (
  SELECT 40000,n FROM bounds WHERE size<=40000 AND n<=500
  UNION ALL SELECT 2000,12
  UNION ALL SELECT 500,8
  UNION ALL SELECT 120,4
), payloads AS (
  SELECT json_object(
    'request',CASE WHEN length(prompt)>2000 THEN substr(prompt,1,2000)||' [request cut]' ELSE prompt END,
    'draft',CASE WHEN length(?2)<=6000 THEN ?2 ELSE substr(?2,1,3000)||' [excerpt omitted] '||substr(?2,-3000) END,
    'draft_sha256',?3,
    'omitted_results',max(n-slots,0),
    'evidence',json((SELECT json_group_array(json_object(
      'id',id,'team',team,'output',CASE WHEN length(output)>cap
        THEN substr(output,1,cap)||' [result cut]' ELSE output END))
      FROM (SELECT * FROM (SELECT *,row_number() OVER (ORDER BY team DESC,id DESC) AS position FROM results)
            WHERE position<=slots ORDER BY id)))) AS payload,cap
  FROM request,bounds,variants
)
SELECT payload FROM payloads WHERE length(payload)<=50000 ORDER BY cap DESC LIMIT 1
