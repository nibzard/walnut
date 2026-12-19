SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT id, v FROM p ORDER BY id;
SELECT id, pid, w FROM c ORDER BY id;
SELECT type, name FROM sqlite_schema WHERE name IN ('p_v','pv','c_add') ORDER BY type;
SELECT count(*) FROM _undo
