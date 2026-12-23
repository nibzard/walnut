SELECT turn, body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT turn, kind, body FROM _log WHERE kind IN ('permissions','approved') ORDER BY id;
