SELECT id, kind, substr(CASE kind WHEN 'model' THEN json_extract(body,'$[0].content[0].text') WHEN 'revision' THEN body WHEN 'edits' THEN body WHEN 'summary' THEN json_extract(body,'$.text') WHEN 'end' THEN json_extract(body,'$.answer') ELSE '' END,1,80) FROM _log ORDER BY id;
SELECT kind FROM _usage ORDER BY rowid;
SELECT substr(i.value->>'content',1,200) FROM json_each(walnut_requests()) r, json_each(r.value,'$.body.input') i WHERE i.value->>'content' LIKE 'The list of changes was not applied%' ORDER BY r.key;
