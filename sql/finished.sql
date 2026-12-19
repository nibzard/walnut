JOIN _log l ON l.turn=e.turn AND l.kind='end'
  AND (NOT EXISTS(SELECT 1 FROM _team_tasks WHERE turn=e.turn) OR EXISTS(SELECT 1 FROM _team_tasks WHERE turn=e.turn AND state='done'))
