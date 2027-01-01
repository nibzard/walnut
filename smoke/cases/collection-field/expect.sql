SELECT body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT sql FROM _undo ORDER BY id;
