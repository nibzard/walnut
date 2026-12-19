WITH spent AS (
  SELECT coalesce(nullif((SELECT CAST(v AS INTEGER) FROM _config WHERE k='compact_at'),0),
    (SELECT v*0.9 FROM _config WHERE k='context_window'),0) AS threshold,
  (SELECT kind FROM _usage WHERE session=?1 AND kind IN ('model','compact') ORDER BY id DESC LIMIT 1) AS kind,
  (SELECT tok_in+tok_out FROM _usage WHERE session=?1 AND kind IN ('model','compact') ORDER BY id DESC LIMIT 1) AS tokens
)
