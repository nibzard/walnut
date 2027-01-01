PRAGMA defer_foreign_keys=ON;
INSERT OR IGNORE INTO temp._gone_sessions
  SELECT t.session FROM _team_tasks t JOIN _team_budgets b ON b.id=t.budget
  WHERE t.session IS NOT NULL AND b.scope IN (SELECT 'turn:'||turn FROM _log WHERE session IN (SELECT session FROM temp._gone_sessions));
CREATE TEMP TABLE _gone_turns AS
  SELECT DISTINCT turn FROM _log WHERE turn>0 AND session IN (SELECT session FROM temp._gone_sessions);
CREATE TEMP TABLE _gone_budgets AS
  SELECT id FROM _team_budgets WHERE scope IN (SELECT 'turn:'||turn FROM temp._gone_turns);
CREATE TEMP TABLE _gone_tasks AS
  SELECT id FROM _team_tasks WHERE budget IN (SELECT id FROM temp._gone_budgets);
DELETE FROM _team_evidence WHERE turn IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _team_waits WHERE turn IN (SELECT turn FROM temp._gone_turns) OR task IN (SELECT id FROM temp._gone_tasks);
DELETE FROM _team_dependencies WHERE task IN (SELECT id FROM temp._gone_tasks) OR needs IN (SELECT id FROM temp._gone_tasks);
DELETE FROM _team_roots WHERE task IN (SELECT id FROM temp._gone_tasks);
DELETE FROM _team_branches WHERE task IN (SELECT id FROM temp._gone_tasks);
DELETE FROM _team_tasks WHERE id IN (SELECT id FROM temp._gone_tasks);
DELETE FROM _team_budgets WHERE id IN (SELECT id FROM temp._gone_budgets);
DELETE FROM _team_messages WHERE recipient IN (SELECT 'board:'||id FROM temp._gone_budgets)
  OR recipient IN (SELECT session FROM temp._gone_sessions) OR sender IN (SELECT session FROM temp._gone_sessions);
DELETE FROM _team_board_reads WHERE session IN (SELECT session FROM temp._gone_sessions);
DELETE FROM _recall WHERE rowid IN (SELECT turn FROM temp._gone_turns);
INSERT INTO _recall(_recall) VALUES('optimize');
DELETE FROM _undo WHERE turn IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _local_edits WHERE turn IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _wakeups WHERE turn_id IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _skill_inputs WHERE turn IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _bindings WHERE turn IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _skill_runs WHERE turn IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _decisions WHERE turn IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _wasm_effects WHERE turn IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _wasm_branches WHERE session IN (SELECT session FROM temp._gone_sessions);
DELETE FROM _usage_turns WHERE turn IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _mcp_chats WHERE session IN (SELECT session FROM temp._gone_sessions);
DELETE FROM _mcp_delegates WHERE session IN (SELECT session FROM temp._gone_sessions);
DELETE FROM _runs WHERE session IN (SELECT session FROM temp._gone_sessions);
UPDATE _jobs SET turn_id=NULL WHERE turn_id IN (SELECT turn FROM temp._gone_turns);
INSERT OR IGNORE INTO temp._kept_artifacts SELECT artifact_id FROM _inputs WHERE artifact_id IS NOT NULL;
INSERT OR IGNORE INTO temp._kept_artifacts SELECT input_id FROM _provenance WHERE input_id IS NOT NULL
  AND artifact_id IN (SELECT id FROM _artifacts WHERE coalesce(turn_id,0) NOT IN (SELECT turn FROM temp._gone_turns));
CREATE TEMP TABLE _gone_artifacts AS
  SELECT id FROM _artifacts WHERE (session IN (SELECT session FROM temp._gone_sessions) OR turn_id IN (SELECT turn FROM temp._gone_turns))
  AND id NOT IN (SELECT id FROM temp._kept_artifacts);
DELETE FROM _provenance WHERE artifact_id IN (SELECT id FROM temp._gone_artifacts) OR input_id IN (SELECT id FROM temp._gone_artifacts);
DELETE FROM _artifacts WHERE id IN (SELECT id FROM temp._gone_artifacts);
UPDATE _artifacts SET session=NULL,turn_id=NULL
  WHERE session IN (SELECT session FROM temp._gone_sessions) OR turn_id IN (SELECT turn FROM temp._gone_turns);
DELETE FROM _log WHERE session IN (SELECT session FROM temp._gone_sessions);
DELETE FROM _config WHERE k IN (SELECT 'chat_title:'||session FROM temp._gone_sessions);
DROP TABLE temp._gone_sessions;
DROP TABLE temp._gone_turns;
DROP TABLE temp._gone_budgets;
DROP TABLE temp._gone_tasks;
DROP TABLE temp._gone_artifacts;
DROP TABLE temp._kept_artifacts;
