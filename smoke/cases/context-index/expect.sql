SELECT session,body->>'output' FROM _log WHERE kind='result' AND id<>5 ORDER BY id;
SELECT count(*) FROM receipt
