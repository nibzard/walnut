SELECT id, kind, substr(CASE kind WHEN 'model' THEN coalesce(json_extract(body,'$[0].content[0].text'), json_extract(body,'$[0].arguments')) WHEN 'revision' THEN body WHEN 'end' THEN json_extract(body,'$.answer') WHEN 'user' THEN json_extract(body,'$') WHEN 'result' THEN json_extract(body,'$.output') ELSE '' END,1,60) FROM _log ORDER BY id;
SELECT call_id, substr(question,1,60), answer FROM _decisions ORDER BY rowid;
SELECT length(value) FROM _decisions, json_each(input,'$.evidence') WHERE call_id LIKE 'internal:review%' ORDER BY _decisions.rowid, key;
