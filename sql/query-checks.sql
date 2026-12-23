INSERT INTO _query_checks
SELECT DISTINCT d.promoted,(SELECT digest FROM _replay_schema) FROM _team_drafts d
JOIN skills s ON s.skill=d.promoted AND s.section='reads' AND s.body=d.query
WHERE NOT EXISTS(SELECT 1 FROM _undo WHERE turn=?1)
  AND (EXISTS(SELECT 1 FROM _team_reuse WHERE draft=d.id AND turn=?1)
    OR EXISTS(SELECT 1 FROM _skill_runs WHERE turn=?1 AND skill=d.promoted AND ok AND usage_id IS NOT NULL))
ON CONFLICT(skill) DO UPDATE SET schema_hash=excluded.schema_hash
