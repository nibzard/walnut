SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT * FROM pv ORDER BY id;
SELECT type, name, "sql" FROM sqlite_schema WHERE name IN ('pv','p_v') ORDER BY type;
SELECT count(*) FROM _undo
