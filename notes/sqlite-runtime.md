# SQLite as Walnut's execution environment

Research date: 2026-12-11.

## Execution and storage

SQLite can be Walnut's main environment. Put structured data, searchable text,
task state, helper definitions, source records, and deliverable metadata there.
Use SQL for joins, transformations, aggregation, window functions, and bounded
graph traversal with recursive queries. Use FTS5 for text lookup and snippets.
Store large artifacts by content hash when that makes backup and streaming
easier. Make the artifact durable before committing its reference and clean up
unreferenced files separately.

Keep indexed fields such as job state and due time in typed columns. Use
`STRICT` tables for new runtime tables and JSON text for flexible payloads.
SQLite JSONB can save parsing time, but most lookups remain linear in the
payload size. Measure before adopting it. Use `EXPLAIN QUERY PLAN` to check hot
queries and `PRAGMA optimize` on a supported SQLite version to maintain planner
statistics. Measure query time, write-lock time, and the number of bytes and
tokens returned to the model.

Sources: [Recursive queries](https://sqlite.org/lang_with.html),
[FTS5](https://sqlite.org/fts5.html), [STRICT tables](https://sqlite.org/stricttables.html),
[JSON and JSONB](https://sqlite.org/json1.html), [Query planner statistics](https://sqlite.org/lang_analyze.html).

## Helpers and execution privileges

Give Walnut three ways to reuse work.

1. Save a view for reusable queries with fixed inputs. For parameters, store
   named SQL statements in a helper registry. Start with one read-only
   statement per helper, named bound parameters, output limits, and immutable
   versions. Record the version in the journal when a run uses it.
2. Register pure user-defined functions in the host for common scalar or
   aggregate operations. For example, expose a function to normalize text.
   SQLite registers these callbacks per connection. The host can load their
   definitions at startup. Keep callbacks bounded and use the deterministic
   flag only for truly deterministic results.
3. For agent-written Python or other general computation, store the source
   and submit a job to an isolated process with explicit limits on time,
   memory, filesystem access, and network access. The runtime validates
   inputs and records the output as an artifact. Apply the same job pattern
   to network requests. Keep native extensions and unrestricted execution
   outside the agent's SQL permissions.

Walnut already registers fetch and Luna decision callbacks in its host. The
agent runs its statement inside a write transaction. A callback can therefore
hold the writer lock while it waits on the network. A SQL progress handler
cannot preempt a callback while host code is blocked. Move those operations
behind durable requests and keep SQL callbacks local. Use an authorizer and
limits for untrusted queries. Verify FTS trigger compatibility before enabling
`trusted_schema=OFF` on the existing database.

Sources: [Application-defined functions](https://sqlite.org/appfunc.html),
[SQLite security guidance](https://sqlite.org/security.html),
[Python SQLite interface](https://docs.python.org/3/library/sqlite3.html).

## Scheduling and recovery

SQLite stores schedules and pending work. A timer or a supervised process
supplies the clock and starts a worker. SQLite triggers run on data changes.
Use this design for Walnut.

1. Store the schedule, time zone, next due time, and missed-run policy. Use
   UTC for due times and interpret recurring rules in the named time zone.
2. On wake, write each due occurrence to the job table and advance its schedule
   in one transaction. Give each occurrence a stable unique key such as
   `(schedule_id, scheduled_at_utc)`. Choose skip, coalesce, or bounded catch-up
   explicitly. Define behavior for daylight saving gaps and repeated times.
3. Claim one ready job in a short write transaction. Use a partial index
   on ready rows and return the claim with `UPDATE ... RETURNING`.
   Commit the claim before calling a model or another process.
4. Save an owner, expiration, and claim generation. Renew long jobs while
   they run. Reclaim expired jobs, and check the claim generation in the
   transaction that writes a result. This blocks an old worker from
   committing to the database after another worker takes over.
5. Tie a job to its Walnut run once. On restart, inspect committed steps and
   resume from the first unfinished step. Commit local SQL changes with their
   results. Use stable idempotency keys for external actions and reconcile
   uncertain outcomes with the receiver.
6. Start with a Linux systemd calendar timer that runs a proposed
   `walnut tick` command every minute. Use `Persistent=true` to trigger a
   catch-up wake after downtime. Let Walnut decide which missed occurrences
   count. For lower latency, let a supervised worker sleep until the next due
   time and wake on a new job, with a timed rescan as a fallback.

Example claim, with integer UTC seconds and non-null integer generations:

```sql
CREATE INDEX jobs_ready_due ON jobs(due_at, id) WHERE state = 'ready';

BEGIN IMMEDIATE;
UPDATE jobs
SET state = 'running',
    owner = :owner,
    lease_until = :lease_until,
    generation = generation + 1
WHERE id = (
  SELECT id FROM jobs
  WHERE state = 'ready' AND due_at <= :now
  ORDER BY due_at, id
  LIMIT 1
)
RETURNING id, generation, payload;
COMMIT;
```

Consume the returned row before committing. Requeue expired rows in a separate
short transaction or as part of the same claim transaction. Apply backoff and
an attempt limit to repeated failures. The query assumes a host-owned queue
table and a separate completion check for the owner and generation.

Walnut already has a turn journal, session leases, and a manual resume command.
The run loop currently ignores the return value on lease renewal. Check it
and add a generation check to result commits before introducing competing
workers. Crash recovery and scheduled wakeups can then use the same path.

Examples and sources: [SQLite RETURNING](https://sqlite.org/lang_returning.html),
[Partial indexes](https://sqlite.org/partialindex.html),
[systemd timers](https://www.freedesktop.org/software/systemd/man/latest/systemd.timer.html),
[DBOS queue worker using SQLite](https://github.com/dbos-inc/dbos-docs/blob/main/docs/python/examples/queue-worker.md),
[Fungi durable queue and host wake example](https://docs.fungi.computer/guides/durable-job-queue).

## Operating practices

Walnut already enables write-ahead logging (WAL), full synchronization,
foreign keys, and immediate write transactions. Keep the database on local
storage. SQLite still has one writer at a time in WAL mode. Keep transactions
short and monitor checkpoint progress and write contention. Keep full
synchronization when an acknowledged commit must survive power loss.
Use the online backup API and test restores. Check the linked SQLite version
and vendor patch status for the documented WAL-reset fix before expanding to
multiple connections that can write or checkpoint concurrently.

Sources: [WAL and its reset fix](https://sqlite.org/wal.html#the_wal_reset_bug),
[Synchronization settings](https://sqlite.org/pragma.html#pragma_synchronous),
[Online backup API](https://sqlite.org/backup.html).

## Open questions

- What wake latency do scheduled assignments need?
- Should each workspace have its own database and artifact directory?
- Which calculations need an isolated runner beyond SQL?
- What power-loss and backup guarantees should Walnut promise?

## Implementation follow-up

Walnut supports one-time, fixed-interval, and daily or weekly calendar
schedules. It uses session leases and checks owner identity before result
commits. A pause keeps its durable wake record until the turn ends.
Network source retrieval and web search run before the result transaction.
The transaction records the resulting artifact or source list and its tool
result together. Reusable calculations use versioned, read-only SQL helpers.

Verified on 2026-12-11 with live OpenAI research and spreadsheet runs,
a local pause and reopen run, a weekly schedule through the Zagreb spring
offset change, and a backup integrity check. Open question: measure routing
on a varied set of comparable assignments before changing the default.

Source: [OpenAI web search documentation](https://developers.openai.com/api/docs/guides/tools-web-search#sources).

## Luna and SQLite on 2026-12-12

The [decision adapter](../walnut/decisions.py) stores a batch before the
first network call. The [agent](../walnut/agent.py) keeps routing optional.
The [skills](../walnut/skills.py) now use SQLite views and ordinary
artifacts in place of the earlier helper registry and chart generator.

On temporary databases with the configured OpenAI models, the following
checks used synthetic data.

- One live agent discovered the batch skill and classified a team meeting
  as work and a family picnic as personal. Two Luna decisions took 0.38
  seconds total and used 256 input tokens. The six main model calls used
  3,231 input and 279 output tokens and took 7.21 seconds. Routing added
  0.25 seconds and 182 input tokens.
- Two identical rows and a subsequent identical single predicate used one
  Luna request. A simulated interruption after the first answer preserved
  the remaining original inputs even when the source table changed.
- Both runs of “Compute 27 times 14. Reply with the integer alone.”
  returned 378. Routing chose low effort and took 3.26 seconds overall,
  including 1.29 seconds for the router. Main model usage was 421 input
  and 31 output tokens. Luna used 171 input tokens. Fixed medium took
  1.98 seconds and used 427 input and 32 output tokens.

Open question for a larger comparison: when do token savings offset the
extra request without reducing answer quality? One pair cannot establish
a latency or price advantage. No billing data was collected.

## Parallel decisions, skills, and caching on 2026-12-12

- The [decision runner](../walnut/decisions.py) processed 100 distinct
  simulated 25 ms requests in 2.55 seconds with one worker and 0.24 seconds
  with 12 workers. Both runs included in-memory SQLite writes. Actual
  throughput depends on provider limits, request variance and disk speed.
  The first implementation overlapped writes with outstanding requests.
  Waiting for the group before saving fixed the interruption check.
- The [agent](../walnut/agent.py) compacted two successive groups of 50
  large results in one simulated turn. In a separate live run, a synthetic
  completed query and repeated filler occupied 12,928 characters in the
  Python representation of model history. After compaction the history
  occupied 466 characters. The model returned the expected total of 9381.
- The [provider adapter](../walnut/openai.py) already supplied a session
  cache key. The live model reported 0 of 2,533 input tokens cached on
  the first numbered-list request, then 2,433 of 2,554 and 2,454 of 2,575
  on follow-ups. A short skill conversation reported zero cached tokens.
  These observations describe reuse, not a measured cost reduction.
- A live agent ran a saved inventory query twice and correctly read the
  run count from [skill_report](../walnut/skills.py). A separate simulated
  recovery used the pinned SQL after the program was edited. A denied
  delete recorded a failed execution. A Lua result passed an independent
  SQL comparison against 144.

Open questions include how the choice of concurrency affects provider
throttling, how much context real tasks retain after repeated summaries,
and whether execution reuse reduces total billed tokens on repeated tasks.

## Decisions review on 2026-12-12

The [Decisions guide](https://developers.openai.com/api/docs/guides/decisions)
supports independent questions on shared input. A live request through
[Walnut](../walnut/openai.py) returned a choice and a predicate together
with 312 input tokens and zero output tokens. A simulated refusal in
[answer handling](../walnut/decisions.py) raised `KeyError` for
`probability`. Internal routing catches that error and loses sibling
answers. Which labeled examples justify the current review, progress,
and compaction thresholds?

### Follow-up checks on 2026-12-12

I used synthetic inputs with the live [Decisions API](https://developers.openai.com/api/docs/guides/decisions).
The first 16 binary judgments included two misses. For a request to
continue with prior exclusions, Luna gave early compaction 0.90. For a
draft with a wrong count and missing cost, Luna gave the missing part
0.36. The other cases included schema, recall and stalled work.

I revised the [questions](../walnut/decisions.py) to check dependence on
prior details and separate omissions from incorrect claims. I kept the
thresholds. Six drafts covered correct and incorrect counts with or
without totals, a total alone and a paraphrase. At 0.85 the two review
questions matched all 12 labels. Six standalone requests and three with
the prior reply matched all nine compaction labels at 0.80. One dependent
request scored 0.78. These examples include the original misses. They
are too few to establish calibration on real conversations.

A repeated 190-row input with different questions wrote 1,523 cache
tokens and then read 1,523. One live request returned a predicate,
a choice and a score. Simulated refusals preserved valid sibling answers.
A local check accepted 400 questions and rejected 401.

Open question: How often do false positives and false negatives occur
on representative, independently labeled conversations?
