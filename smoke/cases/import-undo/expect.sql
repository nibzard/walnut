SELECT turn, sql FROM _undo ORDER BY id;
SELECT id, name, format FROM _artifacts ORDER BY id;
SELECT table_name, artifact_id FROM _inputs ORDER BY table_name;
SELECT path, kind FROM fs_entries ORDER BY path;
SELECT count(*) FROM fs_blobs;
SELECT name FROM sqlite_schema WHERE name LIKE 'input_%' ORDER BY name;
SELECT kind, body FROM _log WHERE kind = 'owner' ORDER BY id;
