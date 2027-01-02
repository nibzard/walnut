WITH target AS (
  SELECT CASE
    WHEN EXISTS(SELECT 1 FROM skills WHERE skill=?1) THEN ?1
    WHEN EXISTS(SELECT 1 FROM _proposals WHERE skill=?2 AND verified IS NOT NULL) THEN ?2
    WHEN EXISTS(SELECT 1 FROM skills WHERE skill=?2 AND section='lua') AND json_valid(?4) THEN ?2
    ELSE ?3 END AS name
)
SELECT name,p.id,p.current AND p.schema_hash=(SELECT digest FROM _replay_schema),
       count(s.section),s.section,s.body
FROM target LEFT JOIN _verified_programs p ON p.skill=name
LEFT JOIN skills s ON s.skill=name AND s.section IN ('sql','reads','python','lua','wasm','wat','wasi')
GROUP BY name
