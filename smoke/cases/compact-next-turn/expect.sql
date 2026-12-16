SELECT id, kind, CASE kind WHEN 'summary' THEN json_extract(body,'$.text') WHEN 'user' THEN json_extract(body,'$') WHEN 'end' THEN json_extract(body,'$.answer') ELSE '' END FROM _log ORDER BY id;
SELECT kind FROM _usage ORDER BY rowid;
SELECT k FROM note ORDER BY rowid;
