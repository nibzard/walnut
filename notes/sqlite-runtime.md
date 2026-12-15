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

Keep network fetches and Luna decision calls outside write transactions so
waiting on the network leaves the writer free. A SQL progress handler cannot
preempt a callback while host code is blocked. Move those operations behind
durable requests and keep SQL callbacks local. Use an authorizer and limits
for untrusted queries, and keep `trusted_schema=OFF`.

Sources: [Application-defined functions](https://sqlite.org/appfunc.html),
[SQLite security guidance](https://sqlite.org/security.html).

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

Walnut uses a turn journal, session leases, checked lease renewal, and a
manual resume command so crash recovery and scheduled wakeups share the same
path.

Examples and sources: [SQLite RETURNING](https://sqlite.org/lang_returning.html),
[Partial indexes](https://sqlite.org/partialindex.html),
[systemd timers](https://www.freedesktop.org/software/systemd/man/latest/systemd.timer.html),
[DBOS queue worker using SQLite](https://github.com/dbos-inc/dbos-docs/blob/main/docs/python/examples/queue-worker.md),
[Fungi durable queue and host wake example](https://docs.fungi.computer/guides/durable-job-queue).

## Operating practices

Walnut enables write-ahead logging (WAL), `synchronous=NORMAL`, foreign keys,
and immediate write transactions. Keep the database on local storage. SQLite
still has one writer at a time in WAL mode. Keep transactions short and monitor
checkpoint progress and write contention. Use full synchronization if an
acknowledged commit must survive sudden OS power loss.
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
