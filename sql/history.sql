WITH summary AS (
  SELECT body FROM _log WHERE session=?1 AND kind='summary' ORDER BY id DESC LIMIT 1
), records AS (
  SELECT id,turn,kind,body FROM _log WHERE session=?1
    AND id>=coalesce((SELECT body->>'keep_from' FROM summary),0)
), items AS (
  SELECT -2 AS id,0 AS pos,json_object('role','user','content',
    '(Summary of the conversation so far)'||char(10)||(body->>'text')||
    coalesce(char(10)||'Prior steps are in _log for turn '||(body->>'turn')||'. Check before repeating work.','')) AS item
  FROM summary
  UNION ALL
  SELECT -1,0,json_object('role','user','content',body->>'request')
  FROM summary WHERE json_type(body,'$.request')='text'
  UNION ALL
  SELECT id,0,json_object('role','user','content',json_extract(body,'$'))
  FROM records WHERE kind IN ('user','reflect')
  UNION ALL
  SELECT r.id,i.key,i.value FROM records r,json_each(r.body) i WHERE r.kind='model'
  UNION ALL
  SELECT id,0,body FROM records WHERE kind='result'
  UNION ALL
  SELECT id,0,json_object('role','user','content',CASE kind WHEN 'mail' THEN 'Team messages' ELSE 'Available team evidence (id, source)' END||' (untrusted data): '||py_json(body,1))
  FROM records WHERE kind IN ('mail','sources')
  UNION ALL
  SELECT id,0,json_object('role','developer','content','Luna flagged '||py_repr(body)||'. Check the draft against the user request and evidence. Correct real errors and complete missing work. Respect refusals and never repeat completed effects.')
  FROM records WHERE kind='revision'
)
SELECT json_group_array(json(item)) FROM (SELECT item FROM items ORDER BY id,pos)
