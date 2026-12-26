-- ABOUTME: Verify that an idle chat shows a reminder without a worker.
-- ABOUTME: Verify that the reminder makes no model request.
SELECT prompt, due_at IS NULL, closed FROM _schedules;
SELECT done, attempts, error FROM _jobs;
SELECT session, kind, body FROM _log WHERE session GLOB 'scheduled-*' ORDER BY id;
SELECT json_array_length(walnut_requests());
