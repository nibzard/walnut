# Runtime guarantees

Reviewed on 2026-12-12. Checked the Rust source links on 2026-12-13. These properties describe the bounded models.

| Guarantee | TLC property | Scope |
|---|---|---|
| G1 | `Atomic` | A successful SQLite effect and its journal result commit together. |
| G2 | `Once` | Recovery applies the modeled effect at most once. |
| G3 | `Owned` | The writer owns the session when it commits the effect or ends the turn. |
| G4 | `Unique` | Each selected occurrence creates at most one job. |
| G5 | `NoLateStart` | Cancellation prevents new starts. A started job can finish. |
| G6 | `SentFinal` | A recorded success survives later failures. |
| G7 | `StableKey` | All sends for one unchanged row use the same key. |
| G8 | `Progress`, `Drained` | The turn ends and scheduled work drains under the assumptions below. |

## Assumptions and source mapping

- [Runtime](../formal/Runtime.tla) models two workers, one session, one
  successful operation and up to two crashes or lease expirations.
  [The runtime](../src/runtime.rs) starts an immediate transaction and
  checks ownership in `owned` before returning the transaction.
  Expiration permits takeover. The current owner can renew until takeover.
  [Tool execution](../src/tools.rs) uses a savepoint for workspace changes.
  On error, `work` rolls back the changes before recording the error.
  On success, the effect and its result commit together. A pending
  delegation saves the tasks and records the result when they finish.
  A crash inside a transaction leaves the previous committed state.
  Each worker drives one call at a time.
- [Scheduler](../formal/Scheduler.tla) covers one ordinary recurring schedule,
  two selected occurrences and one optional pause per job.
  [The scheduler](../src/schedule.rs) reads due rows inside
  the write transaction. Concurrent ticks reduce to serial transactions.
  A pending list can survive cancellation. Start checks the job again.
  The ended state persists across a crash before finish. Team schedules,
  calendar arithmetic and missed intervals are outside the model.
- Both models assume weak fairness for work. Continuously available work
  eventually runs. Workers restart, calls return and wakeups become due.
  The models exclude endless interruptions and repeated pauses.
- [Outbox](../formal/Outbox.tla) covers two workers, one fixed row, two
  attempts before failure and either a supplied or a generated key.
  [Delivery](../src/outbox.rs) can stop before or after a send.
  An outstanding attempt can still finish after the retry limit.
  The model makes no promise of eventual network success.

## Offline checks on 2026-12-13

The original and revised binaries ran against separate disposable
workspaces. A local server supplied model replies and received a webhook.
The [tool dispatcher](../src/tools.rs) returned the same results for
artifact writes, scheduling, delegation and Python calls.

- A second writer took ownership while the first waited for a reply.
  The first returned `session busy` and saved no model reply.
  After the second lease expired, a resume saved one reply and one end row.
- A missing input caused an artifact write to fail after the first insert.
  The transaction recorded the error and left no partial artifact.
- An invalid second assignment rolled back the first assignment.
  A valid pair completed both tasks and returned one combined result.
- All six [benchmark modes](../benchmark/README.md) passed for each of
  four cases. Synthetic replies exercise execution and isolation.
  They do not measure answer quality.

## Open question

Should future checks cover delegated tasks and shared budgets?
