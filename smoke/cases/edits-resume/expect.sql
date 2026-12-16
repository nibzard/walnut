SELECT id, kind, substr(CASE kind WHEN 'model' THEN coalesce(json_extract(body,'$[0].content[0].text'), json_extract(body,'$[0].arguments')) WHEN 'revision' THEN body WHEN 'edits' THEN body WHEN 'end' THEN json_extract(body,'$.answer') WHEN 'error' THEN body ELSE '' END,1,90) FROM _log ORDER BY id;
SELECT call_id, substr(question,1,60), answer FROM _decisions ORDER BY rowid;
SELECT json_extract(input,'$.draft') FROM _decisions WHERE call_id LIKE 'internal:recheck%';
