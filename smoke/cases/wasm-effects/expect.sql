SELECT seq, kind, ok, request,
       CASE WHEN kind = 'clock_now' THEN '<clock>'
            WHEN response LIKE '%walnut-wasm-%' THEN replace(response, '-wasm-' || turn || '-', '-wasm-N-')
            ELSE response END
FROM _wasm_effects WHERE seq < 3 ORDER BY turn, call_id, seq;
SELECT count(*), max(seq) FROM _wasm_effects WHERE seq >= 3;
SELECT id, kind, payload, substr(key, 1, 12), substr(key, -2), status, attempts FROM outbox ORDER BY id;
SELECT path, kind, size FROM fs_entries ORDER BY path;
SELECT x FROM fx ORDER BY x;
SELECT count(*), sum(sql LIKE '%fs_entries%'), sum(sql LIKE '%fs_blobs%'), sum(sql LIKE '%outbox%') FROM _undo;
SELECT session, kind, substr(body->>'output', 1, 47) FROM _log WHERE kind IN ('result', 'end') ORDER BY id;
