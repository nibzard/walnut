SELECT body->>'call_id', CASE WHEN body->>'call_id' = 'shell-broken' THEN substr(body->>'output', 1, instr(body->>'output', 'end of file') + 10) ELSE body->>'output' END FROM _log WHERE kind='result' ORDER BY id;
SELECT count(*) FROM _undo;
