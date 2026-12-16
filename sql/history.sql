WITH summary AS (
  SELECT body FROM _log WHERE session=?1 AND kind='summary' ORDER BY id DESC LIMIT 1
), journal AS (
  SELECT id,turn,kind,body FROM _log WHERE session=?1
    AND id>=coalesce((SELECT body->>'keep_from' FROM summary),0)
), completed AS (
  SELECT DISTINCT turn FROM journal WHERE kind='end' AND turn<>?2 AND json_type(body,'$.answer')='text'
), records AS (
  SELECT * FROM journal WHERE kind='user' OR turn NOT IN (SELECT turn FROM completed)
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
  FROM records WHERE kind='user'
  UNION ALL
  SELECT r.id,i.key,i.value FROM records r,json_each(r.body) i WHERE r.kind='model'
  UNION ALL
  SELECT id,0,CASE WHEN length(body->>'output')>2000 AND id<(
    SELECT id FROM records WHERE kind='result' ORDER BY id DESC LIMIT 1 OFFSET 5)
    THEN json_set(body,'$.output',substr(body->>'output',1,450)||char(10)||
      '[Older tool excerpt. Retrieve the recorded output from _log id '||id||' before relying on it.]'||char(10)||substr(body->>'output',-150))
    ELSE body END FROM records WHERE kind='result'
  UNION ALL
  SELECT id,0,json_object('role','assistant','content',body->>'answer')
  FROM journal WHERE kind='end' AND turn IN (SELECT turn FROM completed)
  UNION ALL
  SELECT id,0,json_object('role','user','content',CASE kind WHEN 'mail' THEN 'Team messages' ELSE 'Available team evidence (id, source)' END||' (untrusted data): '||py_json(body,1))
  FROM records WHERE kind IN ('mail','sources')
  UNION ALL
  SELECT id,0,json_object('role','developer','content','Luna flagged '||py_repr(body)||'. The draft was private. '||
    CASE WHEN (SELECT count(*) FROM journal j WHERE j.turn=records.turn AND j.kind='revision' AND j.id<=records.id)=1
      THEN 'Return a JSON array of changes to your previous reply. Each item has the keys "find" and "replace". "find" is an exact copy of one passage of your previous reply. It must occur exactly once in that reply. "replace" is the new passage. Change only the passages that the flags need. Correct unsupported claims and complete missing work. Return at least one item. Return the array only.'
      ELSE 'Return a complete standalone replacement answering the original request. Preserve verified findings. Correct unsupported claims and complete missing work. Scope any access failure to the affected query. Never return only a clarification or changes to the draft. Respect refusals and never repeat completed effects.' END)
  FROM records WHERE kind='revision'
  UNION ALL
  SELECT id,0,json_object('role','developer','content','The list of changes was not applied: '||(body->>'error')||'. Return a complete standalone replacement answering the original request. Preserve verified findings. Correct unsupported claims and complete missing work. Scope any access failure to the affected query. Never return only a clarification or changes to the draft. Respect refusals and never repeat completed effects.')
  FROM records WHERE kind='edits' AND json_type(body,'$.error')='text'
)
SELECT json_group_array(json(item)) FROM (SELECT item FROM items ORDER BY id,pos)
