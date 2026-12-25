SELECT body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT path, kind, size FROM fs_entries ORDER BY path;
