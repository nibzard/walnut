-- ABOUTME: Verify that the model can list and cancel schedules in a chat.
-- ABOUTME: Verify that a task needs approval and a reminder does not.
SELECT id, prompt, due_at IS NULL, closed FROM _schedules ORDER BY id;
SELECT body->>'call_id', body->>'output' FROM _log WHERE kind='result' ORDER BY id;
SELECT key, instr(value->>'$.body.input[#-1].content','Waiting schedules: 1 reminder')>0, instr(value->>'$.body.input[#-1].content','2 reminder')>0, instr(value->>'$.body.input[#-1].content','3 task')>0, instr(value->>'$.body.input[#-1].content','4 task')>0 FROM json_each(walnut_requests()) ORDER BY key;
