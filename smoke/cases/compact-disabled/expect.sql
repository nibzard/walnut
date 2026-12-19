SELECT body->>'output' FROM _log WHERE kind='result';
SELECT count(*) FROM _log WHERE kind IN ('compact_request','summary')
