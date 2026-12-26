-- ABOUTME: Verify that a missed reminder appears one time when a chat opens.
-- ABOUTME: Verify that a reminder also appears above an approval prompt.
SELECT id, prompt, due_at IS NULL, closed FROM _schedules;
SELECT id, schedule_id, done, error FROM _jobs;
SELECT json_array_length(walnut_requests());
