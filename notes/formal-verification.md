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

## Claims, heartbeats and job limits on 2026-12-13

I ran the [bounded checks](../formal/README.md) again with TLA+ tools
1.7.4 and Java 21 after a code review of the Rust runtime.

| Configuration | Distinct states | Result |
|---|---:|---|
| Outbox | 44 | Passed SentFinal, StableKey and OneSender |
| Runtime | 39 | Passed Atomic, Once, NoWaste, progress and ownership |
| RuntimeStall | 175 | Passed Atomic, Once, progress and ownership |
| Scheduler | 1372 | Passed Unique, NoLateStart, Bounded and Drained |
| Legacy | 68 before stopping | Found a violation of SentFinal |
| LegacyRetry | 67 before stopping | Found a violation of RetryLimit |
| RuntimeWaste | 45 before stopping | Found a violation of NoWaste |

- The [outbox](../src/outbox.rs) claims one row for 60 seconds before it
  sends the row. The model lets a crashed worker's claim expire. With
  the claim, two workers never send at the same time.

- The [runtime](../src/runtime.rs) renews the session lease from a
  second connection every lease/3 seconds. `Runtime` forbids lease loss
  for a live owner, so no worker discards a finished model call.
  `RuntimeStall` permits that loss and keeps the safety properties.
  `RuntimeWaste` shows the discarded call without the heartbeat.

- The [scheduler](../src/schedule.rs) stops a job after three failures
  and disables a schedule whose next time fails. Drained now requires
  both, so neither can block other work.

The models do not cover a heartbeat that stalls longer than the lease,
for example during a long SQLite lock. Should the heartbeat report a
lost lease to the driver at once?

## WASM replay and capability policy on 2026-12-14

Added [WasmReplay.tla](../formal/WasmReplay.tla) (`WasmReplay.cfg`,
`WasmReplayStall.cfg`) and [WasmPolicy.lean](../formal/lean/WasmPolicy.lean)
modeling crash-safe event-sourced WASM effect replay (`_wasm_effects`) and
capability gating ([`src/wasm_policy.rs`](../src/wasm_policy.rs)).

| Check | Distinct states | Result |
| --- | ---: | --- |
| `WasmReplay` (`Heartbeat = TRUE`) | 89 | Passed `AtomicLocal`, `OnceCommitted`, `NoReplayAfterLog`, `NoStartAfterLog`, `StableKey`, `ExactReplay`, `Progress` |
| `WasmReplayStall` (`Heartbeat = FALSE`) | 397 | Passed `AtomicLocal`, `OnceCommitted`, `NoStartAfterLog`, `StableKey`, `ExactReplay`, `Progress` |
| `WasmBranchMerge` | 138 | Passed `VerifiedOnlyCommits`, `NoLostUpdate`, `ConflictDiscards`, `Progress` |
| `Outbox`, `Runtime`, `RuntimeStall`, `Scheduler` | 44 / 39 / 175 / 1372 | Re-verified passing with TLA+ tools |
| All 5 Lean 4 models (incl. `WasmPolicy.lean`) | — | Checked cleanly with Lean (`exit 0`, zero output), covering `may_merge_branch` and `use_accel` fallback |

## MCP client, 2026-12-14

I ran the MCP checks with TLA+ tools 1.7.4 (SHA-256 `936a2620…e050e88`)
and Java 21. See the [MCP client note](mcp-client.md).

| Configuration | Distinct states | Result |
|---|---:|---|
| McpCall | 4,557 | Passed AtMostOnce, MarkedBeforeEffect, ApprovedEffect, BranchReadsOnly, NoPromptWithoutChat, DelegateGranted, SavedOnce and Progress |
| McpCallRetry | 1,899 before stopping | Found a violation of AtMostOnce |

The first version had 1,508 states before the model added delegated agents.
Two early drafts of the new model failed. `ApprovedEffect` read the current
approval state, which a later prompt can change, so it now uses a history
flag. `Progress` failed when the owner toggled the server forever between
the agent prompt and the call. The code marks and calls right after the
answer, so the model now does the same in one step.

The failure is a crash after the server ran a tool that is not read-only
and before Walnut saved the result. Without the marker check, the resumed
call runs the tool again. [`Local::mcp`](../src/tools.rs) checks
`recovery::may_start` before such a call.
