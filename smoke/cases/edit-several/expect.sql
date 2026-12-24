SELECT body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT count(*) FROM _local_edits;
SELECT count(*) FROM _undo;
SELECT turn, count(*) FROM _log WHERE kind='approved' GROUP BY turn;
