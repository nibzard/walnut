SELECT name FROM sqlite_schema WHERE type IN ('table','trigger') AND name IN ('t','u','v','tg','ft','ft_config','ft_data') ORDER BY 1;
SELECT label, state, diff_summary FROM _wasm_branches ORDER BY rowid;
SELECT seq, kind, ok, request, response FROM _wasm_effects ORDER BY turn, seq;
SELECT count(*) FROM _undo;
