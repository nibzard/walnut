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

## Rust review on 2026-12-13

The reference was `e6863b3`. Count all tracked lines in `src/` and `sql/`,
including prompts, seeds and the benchmark transport. The total fell from
11,733 to 11,654. Rust accounted for the full reduction of 79 lines.
The earlier estimates by module did not measure removable code.

- [Terminal rendering](../src/terminal.rs) borrows query results and wrapped
  lines. Only the usage summary needs a new set of values.
- [Team operations](../src/team.rs) reuse the parent already read for
  the current operation. Keep both lease checks in the worker. A different
  owner can take the lease between transactions.
- [Local tools](../src/tools.rs) share the read result path. Only edits need
  a temporary file token. Keep approval before the external effect.
- [Session reports](../src/owner.rs) and [artifact reports](../src/artifact.rs)
  share their queries with chat. Piped artifact output still omits headers.

The [local benchmark](../benchmark/local.py) ran six seeds in six modes,
twice per binary in opposite orders. All 72 pairs matched on answers,
model calls, host calls and input bytes. Median elapsed time was 400.5 ms
for the reference and 383 ms for the candidate. A release build ran during
these samples. They do not establish a speedup.

The [team benchmark](../benchmark/run.py) ran all six modes with scripted
responses. All 24 initial pairs matched on validity and usage. Median time
was 300.5 ms for the reference and 304 ms for the candidate. Total time
was 5.496 and 5.477 seconds respectively.

With the compiler idle, another 36 pairs across all six modes matched
on validity and usage. Median time was 299 ms for the reference and
301 ms for the candidate. Totals were 8.083 and 9.516 seconds. The
slowest candidate trial was a 984 ms solo run. Its cause is unknown.

The [learning benchmark](../benchmark/longitudinal.py) ran 12 repeats
per case with scripted replies. All 162 steps matched after excluding
timing and binary hashes. The nine timed cases totaled 9.514 seconds
for the reference and 9.407 seconds for the candidate.

The release binaries produced identical output for 28 command invocations,
18 terminal displays and a chat session. Selected database rows matched
after scheduling, cancellation, team changes and undo. Both runs passed
the SQLite integrity check. Copies of a local tool journal stopped before
and after approval and after a result. A fresh process denied unowned
local access, preserved completed results and performed no duplicate edit
or command on a second resume.

Alternating which binary ran first gave 16 solo pairs and 16 team pairs.
All usage records and validity flags matched. Solo medians were 61 and
61.5 ms. Team medians were 314 and 307.5 ms. Totals were 6.048 and
5.942 seconds. The timing differences changed direction between runs.
Open questions remain about the slow solo trial, live provider latency,
peak memory and sustained worker contention.

## Shared SQLite queries on 2026-12-13

The second pass uses the same reference, `e6863b3`. Both passes together
remove 310 lines and 11,201 bytes from `src/` and `sql/`. The release
executable shrank from 23,287,808 to 23,171,840 bytes.

- [Query](../src/store.rs) reads the first value or a complete column.
  It delegates to the same SQLite operations and preserves errors.
  Callers still choose the transaction and handle missing rows.
- [Team delegation](../src/team.rs) passes task IDs directly to waiters.
  The command line and model keep their respective JSON formats.
  Grouping task IDs by value and ordering by the first array index kept
  the journal order `[2,1]` for the request `[2,1,1,2]`.
- [Tool dispatch](../src/tools.rs) uses the operation and arguments
  already read. Missing arguments still produce the original SQLite
  error. Batch reads no longer copy each entire request.
- [Peer exports](../src/peers.rs) and team reports share number formatting.
  Peer exports retain ASCII escapes. Team reports retain Unicode.

The reference and candidate passed all 72 [local](../benchmark/local.py)
and 48 [team](../benchmark/run.py) pairs with the same snapshot. Answers,
model calls, host calls and input bytes matched for the local runs.
Team validity and usage matched. Four rounds alternated the first binary.
Median local times were 377 and 372.5 ms. Median team times were 289 and
291 ms. A release build ran during these comparisons.

The release comparison repeated the first pass command, terminal, chat,
peer, undo and recovery checks. All 23 scripted tool outputs matched,
including missing arguments, permission denials, evidence and mixed
artifact and local reads. The [receipt check](rust-recovery.md) gave
eight identical receipts. A forced journal error rolled back the fact.

Two [learning benchmark](../benchmark/longitudinal.py) runs per release
binary matched on all 324 steps, excluding time and binary hashes.
Median step times were 54.4 and 56.1 ms. The timed cases totaled
19.24 and 17.91 seconds.

Six owner commands ran in alternating order against fresh copies of the
same database. Across 72 invocations per binary, medians were 3.61 and
3.66 ms. Across a further 360 each, medians were 3.39 and 3.40 ms.
The longer sample took 1.319 and 1.309 seconds in total. Both binaries
had median peak resident memory of 8,832 KiB and a maximum of 9,344 KiB
in that sample. Output matched and the database stayed at 507,904 bytes.

These samples show mixed timing differences. They cannot establish
performance for live model calls or rule out small changes in latency.
Open question for further work. Which runtime responsibilities can
share an implementation without changing failure and recovery behavior?

## Terminal and command dispatch on 2026-12-13

The third pass brings the reduction since `e6863b3` to 452 lines. The
tracked files in `src/` and `sql/` total 11,281 lines and 436,045 bytes.

- [Terminal wrapping](../src/terminal.rs) borrows word fragments from
  styled text. A style change inside a word does not create a line break.
  Limit each column to the available space before shrinking the widest
  columns. On a tie, shrink the leftmost column first.
- The terminal has one foreground progress display. The worker parks
  between frames. Dropping the display wakes the worker and joins it.
  The display refreshes usage with its data instead of on each frame.
- [Command dispatch](../src/main.rs) passes grants to [run](../src/run.rs)
  directly. Both parsers recognize the same local, delivery, destructive
  and automatic grants. Review still requires interactive chat.
- [Recovery](../src/runtime.rs) and [scheduled work](../src/schedule.rs)
  share the loop that runs pending turns. Each caller still selects its
  turns. Only explicit recovery prints a notice for paused sessions.

The benchmark build matched 68 terminal table displays at 17 widths,
with and without color. It also matched 12 displays of a 500,000-character
cell. Median elapsed time for the long cell was 9.59 ms for the reference
and 5.63 ms for the candidate. A release build ran during these checks.

The regular release matched all 80 table displays. The long cell took
9.23 ms and 5.32 ms at the median. The command, permission, recovery,
receipt and chat comparisons also passed.

All 72 local and 48 team benchmark pairs matched on behavior and usage.
Median local time was 375.5 and 372 ms. Median team time was 290.5 and
285.5 ms. Total times increased from 27.243 to 27.896 seconds locally
and from 10.357 to 10.431 seconds for teams during a concurrent build.
The [learning benchmark](../benchmark/longitudinal.py) matched across
324 steps and 616 calls per binary. It took 18.215 and 17.815 seconds.

Across 360 owner command pairs the median rose from 3.56 to 3.60 ms.
Across another 1,800 pairs it went from 3.48 to 3.47 ms. Total time for
the larger sample was 6.781 and 6.810 seconds. Median peak memory was
8,832 KiB for both. All outputs and database sizes matched.
These offline timings cannot rule out small regressions. Can tool
dispatch share error handling while preserving journal boundaries?

## Tool dispatch and row conversion on 2026-12-13

The fourth pass removes another 72 lines. The tracked implementation in
`src/` and `sql/` now totals 11,209 lines and 433,765 bytes.

- [Query](../src/store.rs) uses the existing SQLite library to read
  consecutive fields into tuples at 35 sites. The [tool argument
  reader](../src/tools.rs) still handles conversion failures explicitly.
- [Dispatch](../src/runtime.rs) records rejected calls with the same
  session, turn, call ID and start time. A failed SQL batch can end
  the transaction, so the SQL path still checks transaction state and
  renews ownership before recording the error.
- [Tool execution](../src/tools.rs) retains the response and usage until
  it can commit them with the result. Search and consultation still run
  outside the write transaction. Conversion errors during consultation
  still propagate before the transaction opens.

The regular release matched the original on nine scripted calls,
including consultation, search, rejected calls and a failed SQL batch.
The usage records linked to the same turns. The inserted row disappeared
after rollback. The five original rows remained. Command output, terminal
output, peer messages, tool actions and workspace snapshots matched.
Recovery at four journal positions finished once and left the file intact.

The [learning benchmark](../benchmark/longitudinal.py) matched across
324 steps and 616 calls per binary. It took 17.39 and 16.70 seconds.
Across 1,080 owner command pairs the median was 3.40 and 3.44 ms.
Median peak memory was 8,832 KiB for both. All outputs and sizes matched.
During the build, local and team medians rose from 373 to 377 ms and
284.5 to 294.5 ms. All 72 local and 48 team pairs matched on behavior
and usage.

Repeating all 120 pairs after compilation gave matching results again.
The [local](../benchmark/local.py) median was 375.5 and 375 ms.
The [team](../benchmark/run.py) median was 287.5 and 285.5 ms.
The timing differences vary across runs. These offline samples cannot
exclude small regressions. Which larger runtime responsibilities can
share one implementation while retaining all existing commands?

## Shared query output on 2026-12-13

The fifth pass removes another 76 lines. The tracked implementation in
`src/` and `sql/` totals 11,133 lines and 432,431 bytes.

- [Terminal output](../src/terminal.rs) borrows column names from the
  prepared statement. [Chat](../src/chat.rs) and [owner commands](../src/owner.rs)
  use the same display code. SQL aliases define the headings. Raw output
  omits headings when redirected. Empty team reports still print `[]`.
- [Team commands](../src/team.rs) and chat read the same task after
  waiting. Chat no longer builds and discards a JSON response or reads
  the task twice. The watch command reuses its prepared statement.
- The system SQLite library returned identical `EXPLAIN` instructions
  for 14 pairs of queries before and after the alias changes. These
  include the [open turn lookup](../src/runtime.rs). The comparison
  used the same workspace and bound nulls in both versions.

All 86 report comparisons matched. They cover redirected output, two
terminal widths, chat menus, task results and errors. Another 50 pairs
each of message and fact reports matched byte for byte. With compilation
running, median peak resident memory for a 772,955-byte message report
fell from 12,032 to 9,728 KiB. Median elapsed time went from 8.08 to
6.81 ms. Fact reports used 9,088 KiB in both builds.

The flag, wakeup, peer, tool and recovery comparisons matched. Across
1,080 owner command pairs the median was 3.49 and 3.51 ms. Both had
median peak memory of 8,832 KiB. The learning benchmark matched across
324 steps and 616 calls. Total time rose from 17.65 to 18.59 seconds
during compilation. Seven candidate steps took more than 100 ms.

The [local](../benchmark/local.py) and [team](../benchmark/run.py)
benchmarks matched on behavior and usage for 72 and 48 pairs. Medians
were 368 and 375.5 ms locally and 283 and 287.5 ms for teams.

After compilation, 1,080 owner command pairs had medians of 3.40 ms
for both binaries. Message reports took 6.90 and 6.11 ms at the median
and repeated the same memory measurements. The [learning benchmark](../benchmark/longitudinal.py)
took 16.89 and 17.52 seconds. Reversing the order and including the
fourth build gave 17.18 seconds for the original, 17.80 for the fourth
and 16.98 for the fifth. All three matched on behavior and usage.
Totals use the benchmark's case timings, which exclude the rejection
case. The 324 steps include rejection. The differences changed direction.
Can interleaved timing of individual commands separate normal variability
from a small performance change?
