SELECT r.key,
  EXISTS(SELECT 1 FROM json_each(r.value,'$.body.input') i WHERE i.value->>'content' LIKE 'Current workspace snapshot.%'),
  EXISTS(SELECT 1 FROM json_each(r.value,'$.body.input') i WHERE i.value->>'content' LIKE '%MAILBODY-INSIDE%')
FROM json_each(walnut_requests()) r
