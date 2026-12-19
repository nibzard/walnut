SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT id, v, w FROM p ORDER BY id;
SELECT id, t, n FROM q ORDER BY id;
SELECT type, name FROM sqlite_schema WHERE tbl_name = 'q' AND name = 'q_n';
SELECT count(*) FROM _undo;
