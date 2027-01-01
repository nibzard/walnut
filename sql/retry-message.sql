CREATE TEMP TABLE _retry AS
WITH transcript AS (
  SELECT id AS original,
         (SELECT max(id) FROM _log) + row_number() OVER (ORDER BY id) AS id,
         CASE kind WHEN 'question' THEN 'end' WHEN 'clarification' THEN 'user' ELSE kind END AS kind,
         CASE
           WHEN id=?2 AND ?3 IS NOT NULL THEN json_quote(?3)
           WHEN kind='question' THEN json_object('answer',json_extract(body,'$'))
           WHEN kind='clarification' THEN json_quote(substr(json_extract(body,'$'),instr(json_extract(body,'$'),': ')+2))
           ELSE body
         END AS body,
         CASE WHEN id=?2 THEN unixepoch('subsec') ELSE at END AS at
  FROM _log
  WHERE session=?1 AND id<=?2 AND kind IN ('system','user','question','clarification','layout','view','end')
)
SELECT *, coalesce(max(id) FILTER (WHERE kind='user') OVER (ORDER BY id),0) AS turn
FROM transcript
