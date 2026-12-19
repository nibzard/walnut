SELECT c1, c2, c3, c4, c5, c6 FROM input_1_1 ORDER BY rowid;
SELECT c1, c2, c3, c4, c5 FROM input_1_2 ORDER BY rowid;
SELECT c1, c2, c3, c4, c5, c6 FROM input_2_1 ORDER BY rowid;
SELECT c1, c2, c3, c4, c5 FROM input_2_2 ORDER BY rowid;
SELECT table_name, artifact_id, headings FROM _inputs ORDER BY table_name;
SELECT turn, sql FROM _undo ORDER BY id;
SELECT name, format, length(content) FROM _artifacts ORDER BY id;
SELECT path, kind, size FROM fs_entries ORDER BY path;
