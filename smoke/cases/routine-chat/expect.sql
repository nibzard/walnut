-- ABOUTME: Verify that chat can enable a saved skill.
-- ABOUTME: Count model calls before and after the owner replies.
SELECT state,attempts,result FROM walnut_runs;
SELECT count(*) FROM _usage;
SELECT state,detail,answer FROM walnut_attempts ORDER BY attempt;
