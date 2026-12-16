# Implicit state machines

Reviewed on 2026-12-15 against the working tree. Each case separates
current behavior from proposed changes. The checks in the plans are
future smoke checks unless the text reports a result.

I ran the table definitions and the schedule retry statement in an
in-memory SQLite database. The checks covered data constraints and retry
times. They did not exercise runtime permissions, crashes, or concurrency.

For all schema changes, inspect existing rows before adding constraints.
Preserve history and report ambiguous rows. Check both new workspaces and
copies of existing workspaces. Reopening a workspace with
`CREATE TABLE IF NOT EXISTS` does not change an existing table.

## High risk

### 1. Team task lifecycle

[Task execution and drain](../src/team.rs) and
[task lifecycle](../src/team/lifecycle.rs) move a task from `queued` to
`running` when it gets a turn. A task can finish as `done`, `failed`, or
`cancelled`. A queued task can also fail or be cancelled before it starts.

**Failure accounting.** An isolated task holds a lease in the main
database while `runtime::drive` runs in a branch. On an ordinary drive
error, `busy()` sees the task's own live lease. Execution returns
`Ok(false)` before recording the error or incrementing `attempts`.
This bypasses both the three-failure limit and the immediate stop for
`Stop`. The drain marks the task as stalled and can exit. Another task's
success clears the stalled set. A later drain can also retry the task.

**Completion.** A successful isolated turn ends in the branch.
[Merge](../src/wasm/branch.rs) excludes `_log`, and `terminal` writes
an `end` only for failure or cancellation. The main database can show a
completed task and an open session in [runtime::OPEN](../src/runtime.rs).

#### Plan

1. Keep the initial busy check. Inside the failure transaction, require
   the same lease owner, running task, turn, and branch. Stop a stale
   worker without changing the new worker's attempt count.
2. Record the error and increment the count once. Fail on `Stop` or the
   third failure in that transaction. Keep interruption and session
   contention separate from execution failures.
3. Check the same ownership conditions in the merge callback. Write one
   `end` with the answer for the task's turn, even when the parent turn
   owns the merged edits. Commit it with the edits and task result.
4. Force three ordinary drive errors across drains. Expect counts of
   1, 2, and 3, then no further fork. Check that `Stop` fails immediately.
5. Check success, cancellation during merge, and takeover. Only success
   may publish branch edits. No completed task should appear in `OPEN`.

#### Status

Done before this pass. See [remediation checks](remediation.md). The
worker checks lease ownership with `current()` and records each failure
once. The merge callback writes one `end` for the task turn.

On 2026-12-16, `benchmark/team.py` recorded plan items 4 and 5. Three
drive errors across three passes gave the counts 1, 2, and 3, then the
task failed with no further model call (`attempts-count`,
`attempts-records`). A cancel before the merge published no edit and sent
no delivery (`merge-cancel-write`, `merge-cancel-delivery`).

### 2. Webhook outbox

The [sender](../src/outbox.rs) claims a pending row for 60 seconds.
It records an attempt only after the call returns. Success sets `sent`.
The fifth recorded failure sets `failed`. A crash before the update
leaves a claim that can expire without consuming an attempt.

The [schema](../sql/schema.sql) accepted an insert with `status='sent'`.
The [sandbox](../src/sandbox.rs) authorizes inserts by table with the
`delivery` grant. It does not restrict claim or status fields.
[Undo capture](../src/undo.rs) records an inverse delete, and
[undo execution](../src/owner.rs) does not check delivery state.
[Branch merge](../src/wasm/branch.rs) excludes `outbox`, so a branch
insert cannot deliver through the main queue.

#### Plan

1. Restrict new sandbox rows to pending, zero attempts, no error, and
   no claim or expiry. Enforce this at insertion for all write paths.
   Constrain status values and require claim and expiry to occur together.
2. Reject branch enqueue operations before reporting success. Cover both
   direct writes and [WebAssembly emission](../src/wasm/runtime.rs).
3. Increment attempts when claiming. Commit the claim before the network
   call. Match the claim token when recording the result. Keep the same
   delivery key across retries.
4. After the fifth claim expires without a result, stop automatic sends.
   Report an unknown outcome for reconciliation. The receiver may have
   processed the request. Update the [outbox model](../formal/Outbox.tla).
5. In the undo transaction, allow deletion only for an unclaimed pending
   row with zero attempts. Abort the whole undo if any target fails.
6. Try forged inserts, undo during delivery, and crashes before and
   after sending. Check that a late response cannot overwrite a newer
   claim and that no sixth automatic send occurs.

### 3. WebAssembly effect journal

The [effect table](../sql/schema.sql) accepted `ok=1` with a null
`response`. This is a schema gap. The more serious risk is a valid
pending row with both fields null after an effect has committed.

The [WebAssembly runtime](../src/wasm/runtime.rs) commits direct file
writes and their results together. For `host_call`, it commits a pending
row, runs the operation, then records the result. In
[tools::run_subcall](../src/tools.rs), operations such as `save_artifact`
can commit independently. A restart in that gap can repeat the operation.
Approval checks cover specific operations only.

#### Plan

1. Require both result fields to be null or both present. Restrict
   non-null `ok` to 0 or 1. Flag inconsistent historical rows for review.
2. Route SQLite mutations through a transaction shared with the journal
   update. Use a savepoint to undo partial writes before recording failure.
3. Keep network calls outside write transactions. Reuse the call token
   to recover a recorded outcome. If an external write may have run and
   cannot be reconciled, stop and show the uncertainty.
4. Interrupt execution after intent, after the operation, and after
   result commit. Resume with the same request. Check for one durable
   mutation and a stable response. Reject a changed request at that key.

#### Status

Done on 2026-12-15.

- The [sandbox](../src/sandbox.rs) counts rows that are not plain
  pending rows before and after each statement. A change rolls the
  batch back. A branch connection loses the delivery grant and gets a
  clear error. [WebAssembly emission](../src/wasm/runtime.rs) refuses
  in a branch too.
- [Delivery](../src/outbox.rs) counts the attempt in the claim. It skips
  rows with five attempts. An expired fifth claim becomes `unknown` with
  a reconciliation hint.
- The [schema](../sql/schema.sql) adds checks for status, attempts, and
  claim pairs. Version 13 rebuilds `outbox` only when every row passes.
  Otherwise it lists the rows and keeps the old table.
- [Undo](../src/owner.rs) aborts when an outbox row is claimed, sent, or
  has attempts.
- The [outbox model](../formal/Outbox.tla) passed with `Max = 3`. A
  mutant that counts attempts at the result broke `ClaimedOnce`.

Smoke checks used a loopback stub and new workspaces. Forged `sent` and
claimed inserts rolled back. A plain row was sent once with key
`walnut-outbox-1`. Undo then refused. Undo removed an unsent row. A
failing row went to `failed` after five deliveries, and a sixth did not
send. A row with an expired fifth claim became `unknown`. An expired claim
at attempt two was sent on attempt three. A branch insert failed with the
branch message. Both upgrade cases from version 12 kept their rows and
passed `integrity_check`. The WebAssembly branch refusal was not run.

#### Status

Done on 2026-12-15, with one gap in the checks.

- The [schema](../sql/schema.sql) requires `response` and `ok` together
  and limits `ok` to 0 or 1. Version 13 rebuilds `_wasm_effects` only when
  every row passes. Otherwise it lists the rows by turn, call, and sequence.
- [Tools](../src/tools.rs) split artifact, file, wake, source, search,
  and consult operations. `prepare_subcall` does the network work, and
  `apply_subcall` writes. The [WebAssembly runtime](../src/wasm/runtime.rs)
  applies the write in a savepoint inside the journal transaction.
- A resumed pending call first reads a `result` recorded under its call
  token. Local and server tools keep the existing approval guard.

Checks: a saved artifact and its journal row committed together. A save
that failed a foreign key left no artifact and recorded `ok=0`. Both
upgrade cases kept their rows. The resume path was not exercised.
`run --resume` and chat do not call `local::begin`, so a resumed turn
loses the local grant and every `host_call` is denied.

## Medium risk

### 4. WebAssembly branch lifecycle

[Branch merge](../src/wasm/branch.rs) rechecks `active` inside the
write transaction. A concurrent discard cannot change the row between
that check and commit. The earlier review overstated that race.

The isolated merge error handler sets `discarded` by identifier alone
after the transaction ends. It can overwrite a final state. Manual
discard reports success and can remove files even when its guarded
update changes no rows. Separately, [team execution](../src/team.rs)
forks before saving the branch identifier. A crash can leave an active
branch that the next attempt does not reuse.

#### Plan

1. Guard all final updates with `state='active'`. Check the affected
   row count. Report missing and already closed branches accurately.
2. Remove files only after a confirmed final transition commits.
   Retry missed cleanup from final rows. Preserve files for active rows.
3. Register the branch and link it to the task in one transaction after
   preparing the files. Track incomplete file creation separately.
4. Before retrying, verify task ownership and reconcile the prior branch.
   Preserve ambiguous or unrelated branches for inspection.
5. Race discard against merge using two connections. Interrupt a fork
   before and after registration. Verify one final state, no lost active
   files, and no extra active branch for the retried task.

#### Status

Done on 2026-12-15.

- [Branches](../src/wasm/branch.rs) split `fork` into `prepare` (files)
  and `register` (row). `prepare` first removes files of closed rows and
  unregistered files older than ten minutes.
- Commit, discard, and the merge error handler guard their updates with
  `state='active'`. Files go only when the row is closed. Errors name an
  unknown branch or the closed state.
- [Team execution](../src/team.rs) registers the branch, closes a prior
  active branch with the same session, turn, and label, and links the
  task in one transaction. Other prior branches stay for inspection.

Checks used the branch CLI on a new workspace. Discard after commit
reported `already committed`. An unknown identifier was reported. A
commit that waited on another writer, which discarded the branch, stopped
with `already discarded` and merged no rows. The next fork removed the
closed branch files and an old unregistered pair. The team retry path was
not exercised then.

On 2026-12-16, `benchmark/team.py` exercised the team retry path with a
branch (`retry-owner`, `retry-result`). A worker stopped after the lease
expired was replaced. The task had one owner and one result. The late
release of the old worker kept the lease of the new owner.

### 5. Peer outbox and inbox

[Peer synchronization](../src/peers.rs) marks delivery when the peer
inbox contains the origin. Tasks and messages are accepted immediately.
Skills, facts, and artifacts await manual acceptance. A disallowed kind
or recipient causes the receiver to skip the item without a receipt.
The sender sees neither delivery nor an error while the policy blocks it.
A later policy change can allow delivery.

#### Plan

1. Preserve the distinction between receipt and acceptance. Record a
   policy refusal separately from the inbox, keyed by peer and item.
   Keep only a reason code and time. Do not retain the rejected body.
2. Recheck policy in the receiver transaction before recording a refusal.
   Give an existing receipt priority over a later policy change.
3. Have the sender read refusals during synchronization and display
   `blocked` with the reason. Keep transport failures retryable.
4. Recheck blocked items when policy changes. Clear the refusal on
   receipt. Keep origin deduplication for task and message creation.
5. Block a recipient, synchronize twice, then allow it. Expect one
   delivery and one task. Confirm that a received skill still needs
   manual acceptance.

#### Status

Done on 2026-12-15. Blocked items resume automatically.

- The receiver records a refusal in `_team_refusals` with the origin, a
  reason code (`kind` or `recipient`), and a time. It checks the stored
  policy and existing receipts in the same transaction.
- A receipt deletes the refusal in the inbox transaction. Origin
  deduplication is unchanged.
- [Sender sync](../src/peers.rs) copies the reason into
  `_team_outbox.error` as `blocked: …` and clears it on delivery.
  `team outbox` shows `delivered`, `blocked: …`, or `pending`.

Checks used two linked workspaces. The receiver blocked a task for
`reviewer` and a skill. Two syncs recorded two refusals and no inbox rows.
The sender showed both as blocked. After the receiver changed policy, one
sync received both items. The task was accepted and spawned once. The
skill waited for manual acceptance. The refusals were cleared, and the
sender showed both as delivered.

### 6. Model Context Protocol attachment and delegation

[Server access](../src/mcp.rs) uses an explicit chat setting when one
exists. Otherwise, it uses the server's `auto` setting. An agent also
needs a matching grant on the root chat. An exact decision takes
precedence over a wildcard.

Explicit detach deletes delegate decisions. Turning off `auto` leaves
them intact. Turning it back on can restore access without a new grant.
This matters if disabling automatic access is intended to revoke grants.

#### Plan

1. Define whether disabling `auto` pauses or revokes delegation.
   Prefer revocation for chats that lose access. Document the choice in
   the [client notes](mcp-client.md).
2. For revocation, update the server and invalidate inherited grants in
   one transaction. Preserve explicitly attached chats and retain denials
   so a wildcard cannot broaden access.
3. Make explicit detach and its cleanup atomic. Recheck attachment when
   saving a grant to prevent a stale decision after detach.
4. Toggle `auto` off and on for inherited, explicitly attached, and
   explicitly detached chats. Check exact grants, wildcard grants, and
   exact denials. Verify the resulting agent access.

#### Status

Done on 2026-12-15. Turning `auto` off revokes delegation.

- `mcp auto NAME off` updates the server and deletes allow grants for
  chats without an explicit attach row in one transaction. It reports the
  count. Denials stay.
- [Attach](../src/mcp.rs) runs the update and cleanup in one savepoint.
  Detach now keeps denials.
- `grant` saves an allow only while the root chat has the server
  attached. Otherwise the tool call fails with a clear message.
- The [client notes](mcp-client.md) record the rule.

Checks: with `auto` on, an inherited chat had exact allow, wildcard
allow, and exact denial rows. An attached chat had allows, and a detached
chat had a denial. Turning `auto` off revoked the two inherited allows and
kept everything else. Turning it on restored nothing. Detach and the grant
recheck were not exercised through a chat.

## Low risk

### 7. Session lease

[Session ownership](../src/runtime.rs) uses `owner` and `until`.
Expiry permits takeover. Before takeover, `check_owner` still accepts
the owner and `renew` can extend the expired lease. The runtime
heartbeat requires an unexpired lease. The [team lease](../src/team.rs)
calls `renew` every 20 seconds. A replacement owner prevents the old
owner from renewing. The issue is inconsistent expiry rules.

#### Plan

1. Decide whether expiry ends authority immediately. For strict expiry,
   require a matching owner and a future deadline for checks, renewals,
   and writes. Apply the rule to isolated merge completion too.
2. Derive heartbeat timing from the configured lease duration. Handle
   renewal failure before starting another effect.
3. Require a fresh acquisition after expiry. Release only the matching
   owner's row. Preserve cancellation when the row disappears.
4. Exercise a short lease with and without takeover. Check the exact
   expiry boundary and verify that a late release cannot clear a new lease.

#### Status

Done on 2026-12-15 with strict expiry.

- [Runtime](../src/runtime.rs) `check_owner` and `renew` require the
  owner and a future deadline. So do the approval checks in
  [tools](../src/tools.rs) and the isolated task checks in
  [team execution](../src/team.rs), including merge completion.
- The runtime heartbeat renews every third of the lease. The team lease
  does the same and stops after a failed renewal.
- `walnut wasm exec` and `run_in_branch` acquire only a free or expired
  lease and run a heartbeat. Releases still match the owner. Task
  cancellation still deletes the row.

Checks used a loopback stub and a 10-second lease (the minimum). A
14-second model call finished with the heartbeat. Expiring the lease
during the call stopped the run with `session busy` and left the turn
open. A later `--resume` completed it. A takeover during the call stopped
the old run, and its release kept the new owner's live lease.

On 2026-12-16, `benchmark/team.py` repeated the checks with a branch
worker and a 20-second lease (`lease-one-owner`, `lease-result`). A
resume during the lease of a stopped worker started no second worker.

### 8. Schedules and jobs

The [schedule schema](../sql/schedule.sql) accepted both an interval
and a calendar cadence. [Schedule execution](../src/schedule.rs) uses
the calendar first. A null `due_at` can mean completion, cancellation,
or a calculation error. Cancellation clears the error and cancels jobs
without a turn. It can succeed again on an inactive schedule.

**Team schedules.** A failed spawn keeps the due time and sets the
schedule error. Running the retry statement at times 100, 130, and 250
produced retry times 130, 250, and null. Null suspends automatic attempts
while the schedule remains due. Manual retry deletes the retry row but
leaves the error until the next outcome. Success and cancellation clear
both. A calculation error disables the schedule and can leave a retry row.

**Ordinary jobs.** Each failure updates the job and adds a
`_job_failures` row. The third failure sets `done=1` with an error.
Team spawn retries do not consume job attempts.

#### Plan

1. Validate three shapes. A one-shot has no recurrence fields. An
   interval has only positive seconds. A calendar has a supported
   cadence, zone, and wall time, with no interval.
2. Derive waiting, retrying, suspended, and disabled states from existing
   rows. Record cancellation explicitly for future operations. Leave
   ambiguous historical closures unclassified.
3. Clear obsolete retries when calculation fails. On manual retry,
   display the prior error as history and show that retry is enabled.
4. Preserve cancellation of queued one-shot jobs after the schedule
   advances. Report an already inactive schedule when no work remains.
   Leave started jobs and failure history intact.
5. Check both retry delays, suspension, manual retry, success, and
   cancellation. Verify that one occurrence creates at most one job.
   Separately confirm three job failures and one terminal turn record.

#### Status

Done on 2026-12-15.

- [Schedule schema](../sql/schedule.sql) checks the three shapes in new
  workspaces. Existing tables keep their definition. A rebuild would
  cascade deletes into `_schedule_retries`. Only Walnut code writes
  `_schedules`, and [execution](../src/schedule.rs) disables a row with a
  mixed shape and names the cause.
- A new `closed` column records `finished` for a one-shot that advanced
  and `cancelled` for a cancel. Older closures show `closed`.
- `schedule list` derives `cancelled`, `finished`, `disabled`, `closed`,
  `suspended`, `retrying`, `retry enabled`, or `waiting`.
- `schedule retry` prints the prior error. Cancel stops queued jobs after
  a one-shot advanced. It reports a schedule that is already inactive and
  has no queued jobs. Started jobs and failure history stay.

Checks: a mixed insert failed the new check. In an older table, a mixed
row was disabled with the shape error. An interval was cancelled, and a
second cancel was reported. A one-shot became `finished`. Cancelling an
advanced one-shot stopped its queued job. A team schedule for an inactive
agent went through two retries and then `suspended`. Manual retry showed
the last error and the state `retry enabled`.

### 9. Proposals and specializations

[Replay](../src/replay.rs) requires the current schema hash for pending
verification. A stale proposal becomes eligible again if the schema
returns to that hash. The [unique index](../sql/schema.sql) and the
name check reserve a verified name even after its skill rows disappear.
Clearing `verified` would turn historical evidence into a pending proposal.

[Retirement](../sql/retire.sql) can reverse `schema changed` and
`skill changed` when the source definition and skill template match
again. Other retirement reasons remain unchanged.

#### Plan

1. Show stale proposals separately from eligible pending proposals.
   Preserve their frozen inputs, schema hashes, and verification records.
2. Define when a removed skill name can be reused. If reuse is allowed,
   archive the old proposal explicitly and preserve its identifier for
   historical bindings.
3. Update the unique index, name check, verified views, and acceleration
   lookup together. Exclude archived versions from new work.
4. Change and restore a schema, then remove and recreate a skill.
   Require fresh verification for its replacement. Check that old
   bindings still identify the original proposal and manual retirement
   remains in effect.

#### Status

Done on 2026-12-15. Verified names stay reserved after deletion, so the
unique index, name check, and lookups are unchanged.

- The [schema](../sql/schema.sql) adds `_proposal_states`. It reports
  `verified`, `reserved` (verified without skill rows), `name taken`,
  `pending` (current schema), or `stale`. It changes no proposal rows.
- The [sandbox](../src/sandbox.rs) lets the model read the view and
  `_replay_schema`. Chat `/skills` lists proposals after the skills.

Checks: five proposals showed one of each state. The model read the
view through a `reads` call. Adding a table made a pending proposal
`stale`, and dropping it made the proposal `pending` again.

## Decisions

Recorded on 2026-12-15.

- Blocked peer items resume automatically after a policy change.
- Turning off automatic server attachment revokes inherited allow grants.
- Lease expiry alone stops a session.
- A verified skill name stays reserved after deletion.

## Open questions

- Should `run --resume` and chat restore the local grant of a resumed
  turn? Both skip `local::begin`, so resumed `host_call` effects fail.
  This blocked the resume check for case 3.
- Version 13 keeps an unchecked `outbox` or `_wasm_effects` table when
  rows fail the checks. Should a later open retry the rebuild after the
  owner fixes those rows?
