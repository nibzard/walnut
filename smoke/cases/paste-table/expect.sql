SELECT id, turn, kind, length(body) FROM _log WHERE kind IN ('user','paste','paste_files') ORDER BY id;
SELECT body FROM _log WHERE kind = 'user' ORDER BY id;
SELECT body FROM _log WHERE kind = 'paste_files' ORDER BY id;
SELECT body->>'call_id', body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT count(*) FROM json_each(walnut_requests()) r WHERE r.value->>'$.body' LIKE '%2026-10-01\tbreakfast\t380%';
SELECT count(*) FROM json_each(walnut_requests()) r WHERE r.value->>'$.body' LIKE '%| Mon | 5000 |%';
SELECT count(*) FROM json_each(walnut_requests()) r WHERE r.value->>'$.body' LIKE '%1;apple;1.20%';
SELECT count(*) FROM json_each(walnut_requests()) r WHERE r.value->>'$.body' LIKE '%Smith, John%';
SELECT count(*) FROM json_each(walnut_requests()) r WHERE r.value->>'$.body' LIKE '%Pasted files in /workspace%';
SELECT count(*) FROM json_each(walnut_requests()) r WHERE instr(r.value->>'$.body', 'r1\t19') > 0;
SELECT count(*) FROM json_each(walnut_requests()) r WHERE instr(r.value->>'$.body', 'r12\t130') > 0;
SELECT count(*) FROM json_each(walnut_requests()) r WHERE r.value->>'$.body' LIKE '%Pasted file: /workspace/table-8%';
SELECT a.id, a.session, a.turn_id, a.name, a.format, length(a.content), walnut_sha256(b.data) = a.digest,
       (SELECT path FROM fs_entries e WHERE e.blob_sha256 = a.digest ORDER BY path LIMIT 1)
FROM _artifacts a JOIN fs_blobs b ON b.sha256 = a.digest ORDER BY a.id;
SELECT path, size FROM fs_entries ORDER BY path;
SELECT table_name, artifact_id, headings FROM _inputs ORDER BY artifact_id;
SELECT c1, sum(cast(c3 AS INTEGER)) FROM input_1_1 WHERE c1 <> 'date' GROUP BY c1 ORDER BY c1;
SELECT c1, c3 FROM input_3_1 WHERE c2 = 'fig' ORDER BY cast(c1 AS INTEGER);
SELECT c1, c2 FROM input_8_1 ORDER BY cast(c2 AS INTEGER), c1 LIMIT 3;
SELECT c1, c4 FROM input_6_1 ORDER BY rowid LIMIT 3;
SELECT turn, count(*) FROM _undo GROUP BY turn ORDER BY turn;
SELECT kind, count(*) FROM _log WHERE turn >= 64 GROUP BY kind;
SELECT name FROM sqlite_schema WHERE name LIKE 'input_1%' ORDER BY name;
SELECT count(*) FROM json_each(walnut_requests()) r WHERE instr(r.value->>'$.body', '"Lee, Ann",35') > 0;
SELECT walnut_sha256(json_extract(body, '$')) FROM _log WHERE kind = 'paste' ORDER BY id;
