# Walnut verification results

On 2026-12-12, I ran the [bounded checks](../formal/README.md) with
TLA+ tools 1.7.4 and Java 21. See the [guarantees](runtime-guarantees.md)
for assumptions and links to the implementation.

| Configuration | Distinct states | Result |
|---|---:|---|
| Outbox | 118 | Passed G6, G7 and the retry limit |
| Runtime | 119 | Passed G1–G3 and turn progress |
| Scheduler | 114 | Passed G4, G5 and job progress |

The [outbox update](../src/outbox.rs) uses the current row
to preserve success and calculate the retry limit. It counts every
completed attempt. A later success clears the error.

With two connections to a temporary database, six overlapping delivery
checks passed. They covered two failures, success followed by failure
and two successes with both key types. I also checked stale ownership,
transaction rollback, repeated ticks, reuse of an existing turn,
cancellation after polling and recovery between end and finish.

TLC checks abstract transitions. It cannot establish that every runtime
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
| All 4 Lean 4 models (incl. `WasmPolicy.lean`) | — | Checked cleanly with Lean (`exit 0`, zero output), covering `may_merge_branch` and `use_accel` fallback |

## Branch merge scope on 2026-12-16

Only `race_candidates` runs a verification query. A direct
`branch_commit` effect and `walnut wasm branch commit` merge when no table
or file conflicts. The code passed `verified` as `true`, so
`VerifiedOnlyCommits` described a check that the runtime did not make.
The model now has a `raced` flag. `use_accel` received three constants
and was removed. The lookup by schema and source hash, the parity check
before an artifact is saved, and the fallback on error make the same
decision.

| Check | Distinct states | Result |
| --- | ---: | --- |
| `WasmBranchMerge` | 546 | Passed `RacedCommitsVerified`, `NoLostUpdate`, `ConflictDiscards`, `Progress` |
| Mutant that ignores `Rejected` | — | Violated `RacedCommitsVerified` |
| All 4 Lean 4 models | — | Checked with Lean 4.36.0, exit 0 |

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

## Checks on the release candidate, 2026-12-16

I ran the [bounded checks](../formal/README.md) on the archived tree of
`4a54e41` with the same TLA+ tools and Java 21. The candidate changes
no file under `formal/`.

| Configuration | Distinct states | Result |
| --- | ---: | --- |
| `Outbox`, `Runtime`, `RuntimeStall`, `Scheduler` | 130 / 59 / 241 / 1,372 | Each model completed with no error |
| `WasmReplay`, `WasmReplayStall`, `WasmBranchMerge` | 89 / 397 / 546 | Each model completed with no error |
| `McpCall` | 4,557 | Completed with no error |
| `McpCallRetry` | 1,899 before stopping | Violated `AtMostOnce`, as expected |
| `RuntimeWaste` | 27 before stopping | Violated `NoWaste`, as expected |
| All 4 Lean 4 models | — | Checked with Lean 4.36.0, exit 0 |

Anneal did not run again. The four receipts of 2026-12-13 hold the
SHA-256 of each source file, and the candidate has the same bytes in the
four modules. See the
[release checks](guide-checks.md#release-checks-on-4a54e41).

## Helper grants on 2026-12-19

Added [TeamGrants.lean](../formal/lean/TeamGrants.lean). It models the
permissions at the start of a turn of a helper in `execute` of
`src/team.rs`. See [one fork primitive](2026-12-19-one-fork-primitive.md).

| Check | Result |
| --- | --- |
| `child_reads_need_an_unwithheld_grant`, `child_gets_no_new_read`, `child_gets_no_action_grant`, `destructive_needs_the_root`, `reads_come_from_the_root` | Checked with Lean 4.36.0, exit 0 |
| All 5 Lean 4 models | Checked with Lean 4.36.0, exit 0 |
| Mutant that gives reads to a helper without a row | `child_reads_need_an_unwithheld_grant` fails |

The model assumes that a turn logs only the grants of its start
(`Honest`). It does not cover the question that grants access, the
comparison of the workspace root, and the flags of the process. I did
not run TLA+ again, because no model under `formal/*.tla` changed.
