CREATE TEMP VIEW _skill_funnel AS
WITH offered AS (
  SELECT DISTINCT l.turn,v.value->>0 skill,v.value->>1 section
  FROM _log l,json_each(l.body,'$."matching skills"') v WHERE l.kind='context'
), selected AS (
  SELECT l.turn,coalesce(l.body->>'$.context.skill[0]',l.body->>'$.context."skill excerpt"[0]',
         l.body->>'$.context."executable skill".code') AS skill,
    coalesce(l.body->>'$.context.skill[1]',l.body->>'$.context."skill excerpt"[1]') AS section
  FROM _log l WHERE l.kind='route'
), runs AS (
  SELECT turn,skill,language section,count(*) attempts,sum(ok=1) successes
  FROM _skill_runs GROUP BY turn,skill,language
), targets AS (
  SELECT * FROM offered UNION SELECT turn,skill,section FROM runs
)
SELECT u.turn,t.skill,t.section,o.skill IS NOT NULL offered,s.skill IS NOT NULL selected,
  coalesce(r.attempts,0) attempts,coalesce(r.successes,0) successes
FROM _log u LEFT JOIN targets t ON t.turn=u.turn
LEFT JOIN offered o USING(turn,skill,section)
LEFT JOIN selected s ON s.turn=u.turn AND s.skill=t.skill AND (s.section IS NULL OR s.section=t.section)
LEFT JOIN runs r ON r.turn=u.turn AND r.skill=t.skill AND r.section=t.section
WHERE u.kind='user';
