SELECT label, state, diff_summary FROM _wasm_branches;
SELECT session, kind, tok_in, tok_out FROM _usage WHERE session <> 'agent-parent' ORDER BY id;
SELECT id, state, result FROM _team_tasks ORDER BY id;
SELECT name FROM sqlite_schema WHERE name = 'note';
SELECT session, kind, json_extract(body,'$.answer') FROM _log WHERE kind IN ('end','error') ORDER BY id;
SELECT session, cache_write_tokens FROM _usage WHERE cache_write_tokens IS NOT NULL;
