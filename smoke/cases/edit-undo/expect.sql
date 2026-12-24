SELECT body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT turn, file, before FROM _local_edits ORDER BY id;
SELECT turn, sql FROM _undo ORDER BY id;
