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
