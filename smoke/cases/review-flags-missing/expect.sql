SELECT id, kind, substr(CASE kind WHEN 'model' THEN coalesce(json_extract(body,'$[0].content[0].text'), json_extract(body,'$[0].arguments')) WHEN 'revision' THEN body WHEN 'edits' THEN body WHEN 'end' THEN json_extract(body,'$.answer') WHEN 'user' THEN json_extract(body,'$') WHEN 'result' THEN json_extract(body,'$.output') ELSE '' END,1,90) FROM _log ORDER BY id;
SELECT call_id, substr(question,1,60), answer FROM _decisions ORDER BY rowid;
SELECT json_extract(input,'$.draft') FROM _decisions WHERE call_id LIKE 'internal:recheck%';
SELECT count(*) FROM json_each(walnut_requests()) r WHERE EXISTS(SELECT 1 FROM json_each(r.value,'$.body.input') i WHERE i.value->>'content' LIKE '%Return a JSON array of changes%');
SELECT substr(i.value->>'content',1,150) FROM json_each(walnut_requests()) r, json_each(r.value,'$.body.input') i WHERE i.value->>'content' LIKE '%Luna flagged%' ORDER BY r.key, i.key;
