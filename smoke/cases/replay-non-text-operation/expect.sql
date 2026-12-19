SELECT session, kind, body->>'output' FROM _log WHERE kind IN ('result','end') ORDER BY id;
SELECT id, turn, language, code FROM _replay_examples ORDER BY id;
