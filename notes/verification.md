# What the formal models show

[How to run them](../formal/README.md). They check abstract transitions, not
the Rust code.

| Property | Meaning |
| --- | --- |
| `Atomic`, `Once` | An effect and its journal row commit together, at most once |
| `Owned` | The writer owns the session when it commits |
| `Unique`, `NoLateStart` | Each due time makes one job, and a cancelled job does not start |
| `SentFinal`, `StableKey`, `OneSender` | A recorded delivery stays, all sends of a row use one key, and one worker sends at a time |
| `Progress`, `Drained` | Work ends under the assumptions below |
| `AtMostOnce`, `ApprovedEffect` | A tool that is not read-only runs once, after an approval |
| `RacedCommitsVerified`, `ConflictDiscards` | A raced branch commits only after its check, and a conflict discards it |

## Assumptions

- A SQLite transaction is atomic, and writes are serial.
- Workers restart, calls return, and wake times come. Endless interruptions
  are excluded.
- Manual edits of the owner, team schedules, calendar arithmetic, and a
  heartbeat that stops longer than the lease are outside the models.
- `TeamGrants` assumes that a turn logs only the grants of its start.

## Results

Distinct states, with TLA+ tools 1.7.4 and Lean 4.36.0:

| Model | States | Result |
| --- | ---: | --- |
| `Outbox`, `Runtime`, `RuntimeStall`, `Scheduler` | 130 / 59 / 241 / 1,372 | Pass |
| `WasmReplay`, `WasmReplayStall`, `WasmBranchMerge` | 89 / 397 / 546 | Pass |
| `McpCall` | 4,557 | Pass |
| `RuntimeWaste` | 27 before stopping | Violates `NoWaste`, as expected |
| `McpCallRetry` | 1,899 before stopping | Violates `AtMostOnce`, as expected |
| Five Lean files | | Accepted |

Two lessons: a model once described a check that the code did not make
(`verified` was always `true`), and an approval must be read from the time
of the effect, because a later question can change it.
