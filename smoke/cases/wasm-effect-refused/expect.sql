SELECT CASE WHEN call_id LIKE 'cli-%' THEN 'cli-N' ELSE call_id END, seq, kind, ok, instr(request, char(0)),
       CASE WHEN json_extract(response,'$.fatal') THEN 'fatal' ELSE '' END,
       CASE WHEN kind = 'clock_now' AND ok THEN '<clock>' ELSE response END
FROM _wasm_effects ORDER BY turn, call_id, seq;
SELECT session, kind, substr(body->>'output', 1, 47) FROM _log WHERE kind IN ('result','end') ORDER BY id;
SELECT id, v FROM t;
