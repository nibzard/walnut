SELECT body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT kind, body FROM _log WHERE kind IN ('permissions','approved') ORDER BY id;
SELECT prompt FROM _schedules;
