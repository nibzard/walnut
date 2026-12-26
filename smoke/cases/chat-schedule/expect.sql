-- ABOUTME: Verify that an idle chat runs due work without a worker.
-- ABOUTME: Verify that the job runs once and gets no local permission.
SELECT prompt, due_at IS NULL, closed FROM _schedules;
SELECT done, attempts, error FROM _jobs;
SELECT kind, body FROM _log WHERE session='scheduled-1' AND kind IN ('user','permissions','end') ORDER BY id;
SELECT json_array_length(walnut_requests());
