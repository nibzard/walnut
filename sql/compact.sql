WITH settings AS (
  SELECT coalesce(nullif((SELECT CAST(v AS INTEGER) FROM _config WHERE k='compact_at'),0),
    (SELECT v*0.9 FROM _config WHERE k='context_window'),0) AS threshold,
    EXISTS(SELECT 1 FROM _log WHERE turn=?2 AND kind='model') AS has_model,
    EXISTS(SELECT 1 FROM _log WHERE turn=?2 AND kind='summary') AS has_summary,
    (SELECT body FROM _log WHERE turn=?2 AND kind='route' ORDER BY id DESC LIMIT 1) AS route
), previous AS (
  SELECT kind,tok_in+tok_out AS tokens FROM _usage
  WHERE session=?1 AND kind IN ('model','compact') ORDER BY id DESC LIMIT 1
)
SELECT (EXISTS(SELECT 1 FROM _log WHERE turn=?2 AND kind='compact_request'
    AND id>coalesce((SELECT max(id) FROM _log WHERE turn=?2 AND kind IN ('summary','model')),0))
    AND coalesce((SELECT CAST(v AS INTEGER) FROM _config WHERE k='context_mode'),0)=2)
  OR coalesce(threshold>0 AND kind='model' AND tokens>=threshold*
  CASE WHEN NOT has_model AND NOT has_summary AND route->>'compact' THEN 0.8 ELSE 1 END,0),
  has_model,coalesce(route->>'retain',''),
  (SELECT kind='summary' FROM _log WHERE turn=?2 AND kind!='decision' ORDER BY id DESC LIMIT 1),
  coalesce(tokens,0)
FROM settings LEFT JOIN previous ON true
