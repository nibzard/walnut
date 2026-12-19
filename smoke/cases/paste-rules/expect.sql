SELECT id, turn, kind, replace(body, char(10), ' | ') FROM _log WHERE kind = 'user' AND session = 'agent-r' ORDER BY id;
SELECT id, turn, kind, replace(body, char(10), ' | ') FROM _log WHERE kind IN ('paste','paste_files') ORDER BY id;
SELECT id, session, turn_id, name, format, cast(content AS TEXT) FROM _artifacts ORDER BY id;
SELECT path, e.size, cast(b.data AS TEXT) FROM fs_entries e JOIN fs_blobs b ON b.sha256 = e.blob_sha256 WHERE e.kind = 'file' ORDER BY path;
SELECT turn, count(*) FROM _undo GROUP BY turn ORDER BY turn;
SELECT count(*) FROM _log WHERE session = 'agent-r' AND kind IN ('user','paste','paste_files','system','model')
  AND turn > (SELECT max(turn) FROM _log WHERE kind = 'user' AND session = 'agent-r');
SELECT r.key,
       (SELECT count(*) FROM json_each(r.value, '$.body.input') i
        WHERE i.value->>'role' = 'developer' AND i.value->>'content' LIKE '%Pasted files in /workspace%'),
       (SELECT substr(i.value->>'content', instr(i.value->>'content', 'Pasted files')) FROM json_each(r.value, '$.body.input') i
        WHERE i.value->>'content' LIKE '%Pasted files in /workspace%')
FROM json_each(walnut_requests()) r WHERE r.key < 9 ORDER BY r.key;
SELECT r.key, r.value->>'$.body' LIKE '%a-8-2.csv%' FROM json_each(walnut_requests()) r WHERE r.key >= 7;
SELECT count(*) FROM json_each(walnut_requests()) r, json_each(r.value, '$.body.input') i
WHERE i.value->>'role' = 'user' AND i.value->>'content' LIKE '%Pasted file:%'
  AND (i.value->>'content' LIKE '%```%' OR i.value->>'content' LIKE '%taken%');
SELECT count(*) FROM json_each(walnut_requests()) r, json_each(r.value, '$.body.input') i
WHERE i.value->>'role' = 'user' AND i.value->>'content' LIKE '%```night.csv%';
SELECT session, kind, replace(substr(body, 1, 80), char(10), ' | ') FROM _log WHERE session LIKE 'scheduled-%' AND kind IN ('user', 'paste', 'paste_files', 'end') ORDER BY id;
SELECT count(*) FROM _artifacts WHERE name = 'night.csv';
SELECT session, turn, kind, length(body), body LIKE '%```helper.csv%' FROM _log
WHERE session LIKE 'agent-team-%' AND kind IN ('user', 'paste', 'paste_files', 'end') ORDER BY id;
SELECT count(*) FROM _artifacts WHERE name = 'helper.csv';
SELECT count(*) FROM fs_entries WHERE path LIKE '%helper%';
