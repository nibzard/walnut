SELECT count(*) FROM receipt;
SELECT id,kind,CASE kind WHEN 'result' THEN substr(body->>'output',1,60) WHEN 'summary' THEN body->>'text' END FROM _log WHERE kind IN ('result','summary') ORDER BY id;
SELECT length(body->>'output') BETWEEN 2000 AND 2100, instr(body->>'output','blue731')>0 FROM _log WHERE kind='result' AND body->>'call_id'='read';
SELECT count(*) FROM json_each(walnut_requests()) r WHERE instr(r.value->>'$.body.input','Recent result IDs, newest first: 5.')>0
