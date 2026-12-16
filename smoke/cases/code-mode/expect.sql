SELECT count(*), count(*) FILTER (WHERE EXISTS (
  SELECT 1 FROM json_each(r.value, '$.body.input') i
  WHERE i.value->>'role' = 'developer'
    AND i.value->>'content' LIKE '%prefer one Python program%gather and filter evidence%Use direct SQL for simple aggregates%'
)) FROM json_each(walnut_requests()) r;
SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id
