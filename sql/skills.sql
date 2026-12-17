WITH catalog AS (
  SELECT s.skill,s.section,
    CASE WHEN s.section IN ('python','reads','sql','wasm','wat','wasi') THEN substr(d.body,1,160) END AS description,
    lower(replace(replace(s.skill,'-',' '),'_',' ')) AS name
  FROM skills s LEFT JOIN skills d ON d.skill=s.skill AND d.section='description'
  LEFT JOIN _specializations x ON x.skill=s.skill
  LEFT JOIN _verified_programs p ON p.skill=s.skill
  WHERE (p.id IS NULL OR (p.current AND s.section=p.language AND p.schema_hash=(SELECT digest FROM _replay_schema)))
    AND (x.skill IS NULL OR (x.retired IS NULL AND s.section='reads' AND x.template=s.body
      AND EXISTS(SELECT 1 FROM sqlite_schema WHERE name=x.source AND sql=x.ddl)))
    AND (s.skill NOT IN ('recover_result','context_index') OR EXISTS(
      SELECT 1 FROM json_each(?1) WHERE value IN (s.skill,'compaction','compacted')
        OR (s.skill='recover_result' AND value='recover')
        OR (s.skill='context_index' AND value='context')))
    AND s.section<>'description' AND s.skill<>'learning_policy'
    AND length(s.skill) BETWEEN 1 AND 160 AND length(s.section)<=240
), terms AS (SELECT value FROM json_each(?1)), early AS (SELECT value FROM terms LIMIT ?2), recent AS (
  SELECT body->>'$' AS request FROM _log WHERE kind='user' ORDER BY id DESC LIMIT 40 OFFSET 1
), candidates AS (
  SELECT skill,section,description FROM catalog
  WHERE lower(skill) IN (SELECT value FROM terms) OR EXISTS(SELECT 1 FROM terms WHERE instr(' '||name,' '||value)>0
    OR instr(' '||lower(coalesce(description,section)),' '||value)>0)
  OR (skill='specialize' AND coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='auto_skills'),1)<>0
    AND (SELECT count(*) FROM recent WHERE EXISTS(
      SELECT 1 FROM early WHERE instr(' '||lower(request),' '||value)>0))>=2)
  ORDER BY lower(skill) IN (SELECT value FROM terms) DESC,
    (SELECT count(*) FROM terms WHERE instr(' '||name,' '||value)>0
      OR instr(' '||lower(coalesce(description,section)),' '||value)>0) DESC,
    skill,section LIMIT 8
)
SELECT json_group_array(json_array(skill,section,description)) FROM candidates
