SELECT session, body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
