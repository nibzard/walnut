SELECT turn, group_concat(kind, ' ') FROM (SELECT turn, kind FROM _log WHERE kind NOT IN ('system','context','decision') ORDER BY id) GROUP BY turn;
SELECT id, kind, body FROM _log WHERE kind IN ('edits','revision') ORDER BY id;
SELECT turn, json_extract(body,'$.answer') FROM _log WHERE kind='end' ORDER BY id;
SELECT count(*) FROM json_each(walnut_requests()) r WHERE EXISTS(SELECT 1 FROM json_each(r.value,'$.body.input') i WHERE i.value->>'content' LIKE '%Return a JSON array of changes%');
SELECT count(*) FROM json_each(walnut_requests()) r WHERE EXISTS(SELECT 1 FROM json_each(r.value,'$.body.input') i WHERE i.value->>'content' LIKE '%The list of changes was not applied%');
