---
oak:
  kind: reference
  status: current
  as_of: 2026-12-12
  sources:
    - ../../notes/sqlite-runtime.md
    - ../../walnut/agent.py
    - ../../walnut/schedule_sqlite.py
---
# SQLite runtime decisions

Keep the SQLite change and its result in one transaction so a restarted
worker can tell whether it needs to repeat the action. Hold network calls
outside that transaction so waiting on a response leaves the writer free.

Keep schedules in SQLite and let the host supply wakeups. Use the same
journal for a newly due job and for a turn that resumes later.

Use views and editable skills for reusable work. The model chooses when to
read a skill. Luna can route turns or judge rows. Save batch inputs before
calling Luna and journal each answer. See [both diagrams](../architecture.md).

Check the implementation cited above for current behavior.
