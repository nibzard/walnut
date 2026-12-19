SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT id, v FROM p ORDER BY id;
SELECT id, pid, w FROM c ORDER BY id;
SELECT tbl_name FROM sqlite_schema WHERE type='trigger' ORDER BY name;
SELECT count(*) FROM _undo
