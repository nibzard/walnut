SELECT id, turn, kind, substr(CASE kind WHEN 'user' THEN json_extract(body,'$') WHEN 'model' THEN json_extract(body,'$[0].content[0].text') WHEN 'end' THEN json_extract(body,'$.answer') ELSE body END,1,70) FROM _log ORDER BY id;
SELECT session, until = 0 FROM _runs ORDER BY session;
