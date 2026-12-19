SELECT kind, CASE kind WHEN 'result' THEN json_extract(body->>'output','$.candidates') END FROM _log ORDER BY id;
SELECT name FROM sqlite_schema WHERE name IN ('totals','other');
SELECT state, count(*) FROM _wasm_branches GROUP BY state;
