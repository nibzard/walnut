SELECT idx, ok, output FROM scored ORDER BY idx;
SELECT body->>'call_id',
  CASE WHEN json_valid(body->>'output') THEN json_remove(json(body->>'output'), '$.elapsed_ms') ELSE body->>'output' END
FROM _log WHERE kind='result' ORDER BY id;
