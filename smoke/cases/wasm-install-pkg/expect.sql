SELECT path, kind, mode, size FROM fs_entries ORDER BY path;
SELECT count(*), sum(size) FROM fs_blobs;
SELECT turn, sql FROM _undo ORDER BY id;
SELECT type, name FROM sqlite_schema WHERE name LIKE '%undo%' ORDER BY name;
