-- ABOUTME: Check alert counts and the approved skill revision.
-- ABOUTME: Check that the worker needs no model calls.
SELECT state,count(*) FROM walnut_runs GROUP BY state ORDER BY state;
SELECT name,state FROM walnut_tasks ORDER BY id;
SELECT count(*) FROM _usage;
