# Code simplification review

Verified on 2026-12-12.

- [Team scheduling](../walnut/team.py#L600) selects eligible turns in one query.
  A turn with one finished task and one running task stayed blocked. It resumed
  once after both finished. If a task finishes after selection, the next tick
  can pick it up. [Wait handling](../walnut/team.py#L322) reads current task
  states again before it returns results.
- [Tool dispatch](../walnut/agent.py#L408) records preparation errors directly.
  A database trace confirmed that an invalid delay created no savepoint.
  An error during application still rolled back to the savepoint.
- [Run options](../walnut/run.py#L29) uses one tuple for option registration
  and permission collection. Each flag granted only its named permission.

The original and edited code passed the same 21 tests and failed the same
nine with a three-second timeout per test. Open question: How does scheduling
behave under sustained contention between workers? The checks used one worker.

## General review on 2026-12-12

I scanned all 23 Python modules in `walnut/` for repeated code and reviewed
the following candidates. These measurements used the original
working tree and temporary in-memory databases.

1. Added `Store.open_turn(session)` beside [open_turns](../walnut/db.py#L262).
   Eight callers previously built a dictionary for one session in [chat](../walnut/terminal.py#L324),
   [run](../walnut/run.py#L66) and [the command line](../walnut/cli.py#L227).
   [Agent.resume](../walnut/agent.py#L215) previously looped over the same list.
   Filter by session before aggregation. Keep the existing maximum-turn
   comparison and retain the full list for global recovery and display.
   Check again after work runs because a turn can pause.

   I used 1,000 sessions with ten turns each. Half lacked the last end
   record. This query agreed with the dictionary for all sessions and
   one missing session. SQLite used the existing `_log_session_turn` index.

   ```sql
   SELECT max(turn) FROM _log
   WHERE session = ? AND turn > 0
   HAVING max(CASE WHEN kind = 'end' THEN turn END) IS NOT max(turn)
   ```

   The best mean of five batches of 30 lookups was 2.46 ms for the
   dictionary and 0.003 ms for the query. This measures a single lookup.
   Open question: How much time does this save in typical chat sessions?

2. Reused one [ScheduleStore](../walnut/schedule_sqlite.py#L30) during
   [retirement](../walnut/team.py#L715) when the agent has schedules.
   A trace for five schedules showed five schema inspections and 20
   create statements. Keep cancellation in the existing transaction.
3. Shared one active registered agent check across [spawn](../walnut/team.py#L122),
   [schedule](../walnut/team.py#L702) and [subscribe](../walnut/team.py#L723).
   Preserve each error message. Sending messages allows other recipients.
4. Shared the chat visibility condition used by [last_session](../walnut/cli.py#L17),
   [sessions](../walnut/terminal.py#L144), [completion](../walnut/terminal.py#L210)
   and [job notifications](../walnut/terminal.py#L363). Keep the different
   ordering, limits and result columns. Team reports include scheduled work.

### Implementation checks on 2026-12-12

[Store.open_turn](../walnut/db.py#L272) shares the query with global recovery.
SQLite pushed the session filter into the indexed search. The same 1,000
sessions and missing session matched the original results. The best mean
was 0.004 ms for the new method and 2.52 ms for the dictionary.

Retiring an agent cancelled all five schedules with one schema inspection.
Retiring an agent without schedules did not create schedule tables.
The checks covered agent validation, chat listing, switch completion,
the latest chat, and recovery with no open turn.

## Python cleanup on 2026-12-12

[Ruff](../pyproject.toml) passed lint and formatting checks across 59 files.
The [benchmark worker](../benchmark/worker.py) keeps its late imports so
that it can restrict access before loading Walnut. Only that file permits
late imports. The offline solo, natural and team runs passed.

[Progress detection](../walnut/agent.py) now pairs requests with results
in one loop. [Team reports](../walnut/team.py) read column names once per
cursor. Focused checks covered repeated rounds, report columns, recall
filtering, local file replacement and [secret redaction](../walnut/outbox.py).

The [existing suite](../tests/test_walnut.py) passed 21 cases and failed
the same nine on commit `3374160` and after cleanup. Both runs used a
four-second timeout per case. The failures cover journal order, batch
errors, query timeouts, two permission cases, reflection, undo, compaction
and delivery. Open question: Which expectations still match current
runtime behavior?
