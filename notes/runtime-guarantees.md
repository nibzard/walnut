# Runtime guarantees

Reviewed on 2026-12-12. These properties describe the bounded models.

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
  [Store.tx, claim and renew](../walnut/db.py) serialize writers.
  Expiration permits takeover. The current owner can renew until takeover.
  [Agent._drive, _owned_tx and _call](../walnut/agent.py) read the journal,
  check ownership and commit the effect with the result. A crash inside
  a transaction leaves the previous committed state. Each worker drives
  one call at a time.
- [Scheduler](../formal/Scheduler.tla) covers one ordinary recurring schedule,
  two selected occurrences and one optional pause per job.
  [ScheduleStore](../walnut/schedule_sqlite.py) reads due rows again inside
  the write transaction. Concurrent ticks reduce to serial transactions.
  A pending list can survive cancellation. Start checks the job again.
  The ended state persists across a crash before finish. Team schedules,
  calendar arithmetic and missed intervals are outside the model.
- Both models assume weak fairness for work. Continuously available work
  eventually runs. Workers restart, calls return and wakeups become due.
  The models exclude endless interruptions and repeated pauses.
- [Outbox](../formal/Outbox.tla) covers two workers, one fixed row, two
  attempts before failure and either a supplied or a generated key.
  [Delivery](../walnut/outbox.py) can stop before or after a send.
  An outstanding attempt can still finish after the retry limit.
  The model makes no promise of eventual network success.

Open question: Should future checks cover delegated tasks and shared budgets?
