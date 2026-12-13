---
oak:
  kind: reference
  status: current
  as_of: 2026-12-13
  sources:
    - ../../notes/sqlite-runtime.md
    - ../../src/runtime.rs
    - ../../src/store.rs
    - ../../src/outbox.rs
    - ../../src/schedule.rs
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

## Runtime invariants

The code has no comments or docstrings. This list keeps the design rules
that the code does not state by name.

- Tables without a leading underscore belong to the agent. Tables with
  one belong to the harness. The agent can read the tables in `READABLE`
  and write none of them.
- Each agent step is a row in `_log`. The step and its effect commit in
  one transaction on one connection. A run that stops continues from its
  last row. The process holds no state that matters.
- The sandbox authorizer checks each table that a statement touches. It
  allows statements from harness triggers, whose names start with `_`.
  Setting the authorizer expires cached statements, so no statement that
  the harness prepared runs unchecked. A progress handler interrupts slow
  queries.
- Walnut disables persistent triggers during internal writes. Owner SQL
  and sandboxed statements can run existing triggers. Only the owner
  can create a persistent trigger.
- Temporary triggers write the inverse of each change to `_undo`, under
  the turn in `temp._turn`. Undo reverses the last turn with changes.
- One worker drives a session at a time through a lease in `_runs`. The
  lease of a dead worker expires.
- The agent can only insert into `outbox`, inside its transaction, so
  each row exists once. The harness sends each row at least once. It
  uses the row key as the idempotency key. It fills a `{{secret:NAME}}`
  only when the payload URL is on a host that the secret is bound to.
- `fts5` reads `PRAGMA data_version` itself, so the sandbox allows it.

Check the implementation cited above for current behavior.
