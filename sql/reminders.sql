-- ABOUTME: Mark the schedules that show a message and call no model.
-- ABOUTME: Record the last scheduled result that a chat displayed.
CREATE TABLE IF NOT EXISTS _reminders(
 schedule INTEGER PRIMARY KEY REFERENCES _schedules(id) ON DELETE CASCADE
) STRICT;
CREATE TABLE IF NOT EXISTS _reminders_seen(
 id INTEGER PRIMARY KEY CHECK(id=1), log INTEGER NOT NULL
) STRICT;
