# Walnut verification results

On 2026-12-12, I ran the [bounded checks](../formal/README.md) with
TLA+ tools 1.7.4 and Java 21. See the [guarantees](runtime-guarantees.md)
for assumptions and links to the implementation.

| Configuration | Distinct states | Result |
|---|---:|---|
| Outbox | 118 | Passed G6, G7 and the retry limit |
| Runtime | 119 | Passed G1–G3 and turn progress |
| Scheduler | 114 | Passed G4, G5 and job progress |
| Legacy | 68 before stopping | Found a violation of SentFinal |
| LegacyRetry | 67 before stopping | Found a violation of RetryLimit |

Both failures take six steps. Two workers read the same pending row
and send it. One records success and the other records a timeout,
or both record a timeout. The old update leaves the row pending in
both cases. I reproduced both outcomes with fake handlers in SQLite.

The [updated statement](../walnut/outbox.py#L53) uses the current row
to preserve success and calculate the retry limit. It counts every
completed attempt. A later success clears the error. This needs no
schema change or lock during the request.

With two connections to a temporary database, six overlapping delivery
checks passed. They covered two failures, success followed by failure
and two successes with both key types. I also checked stale ownership,
transaction rollback, repeated ticks, reuse of an existing turn,
cancellation after polling and recovery between end and finish.

TLC checks abstract transitions. It cannot establish that every Python
path implements them. In particular, transaction atomicity and serial
writes are assumptions. The checks exclude manual owner edits.

Open question: Does overlap cause enough duplicate traffic to justify a
delivery claim and recovery policy? Receivers still need to deduplicate
requests when a response is lost.

## Native interruption model

On 2026-12-12, Lean 4.36.0 checked the
[interruption model](../formal/lean/Interruption.lean). It covers one
journal key across any finite sequence of retries. A successful SQL
write and its result form one transition. A durable command approval
consumes the one opportunity to start the command. An interruption
between approval and execution can leave the actual start count at zero.

The proof bounds the sum of committed SQL effects and command start
opportunities by one. It proves that subsequent events cannot add starts
after approval. Any number of rolled-back attempts followed by a SQL
commit yields one recorded effect.

The model assumes serialized transitions and a stable key. The
[runtime](../src/runtime.rs) enforces lease ownership and transactions.
The [tool dispatcher](../src/tools.rs) looks for prior approvals. Lean
does not verify those implementations, command side effects or signal
timing.

## Rust decisions checked on 2026-12-13

[Anneal](https://github.com/google/anneal) verified the four Rust modules
listed in the [reproduction instructions](../formal/README.md). Each
receipt matched the source digest and reported no taint reasons. The
[shared proof](../formal/anneal/Proof.lean) uses 48 execution steps as
a bound for each input. A smaller bound of 12 did not cover all paths.
The checks cover the compiled Boolean decisions in isolation. How can
we connect the SQLite query results to the inputs of these proofs?
