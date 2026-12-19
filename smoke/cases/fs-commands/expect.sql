SELECT path, kind, mode, size, target FROM fs_entries ORDER BY path;
SELECT sha256, size FROM fs_blobs ORDER BY sha256;
SELECT turn, count(*), sum(sql LIKE 'INSERT%'), sum(sql LIKE 'UPDATE%'), sum(sql LIKE '%fs_blobs%') FROM _undo GROUP BY turn;
SELECT id, session, turn, kind, body FROM _log WHERE session = 'owner' ORDER BY id;
SELECT type, name FROM sqlite_schema WHERE name LIKE '%undo%' ORDER BY type, name;
