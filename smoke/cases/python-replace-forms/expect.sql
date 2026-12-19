SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT id, v FROM p ORDER BY id;
SELECT id, pid, w FROM c ORDER BY id;
SELECT count(*) FROM _undo
