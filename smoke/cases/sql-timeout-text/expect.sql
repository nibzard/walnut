SELECT id, turn, kind, substr(CASE kind WHEN 'user' THEN json_extract(body,'$') WHEN 'model' THEN json_extract(body,'$[0].content[0].text') WHEN 'end' THEN json_extract(body,'$.answer') ELSE body END,1,90) FROM _log WHERE kind <> 'system' ORDER BY id;
SELECT count(*) FROM _usage;
SELECT session, until = 0 FROM _runs ORDER BY session;
