SELECT id, turn, kind, length(body) FROM _log WHERE kind IN ('user','paste','paste_files') ORDER BY id;
SELECT id, name, length(content) FROM _artifacts ORDER BY id;
SELECT table_name, artifact_id, headings FROM _inputs ORDER BY artifact_id;
SELECT body->>'output' FROM _log WHERE kind = 'result' ORDER BY id;
SELECT count(*) FROM input_1_1;
