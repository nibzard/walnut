-- ABOUTME: Verify that the answer resumes the original turn.
-- ABOUTME: Detect repeated replies and pending wakes.
SELECT session,turn,kind,body FROM _log WHERE kind IN ('question','clarification','end');
SELECT count(*) FROM _wakeups;
SELECT count(*) FROM json_each(walnut_requests(),'$[1].body.input') WHERE value->>'role'='user' AND value->>'content'='Answer to Q6: Croatia';
