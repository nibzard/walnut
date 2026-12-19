# Walnut Cloud

Long-term vision and technical design · 2026-12-17

Give every agent a SQLite workspace that you can take home. Let it sleep
while it waits, recover after a crash, and explore alternatives in separate
copies. When a task repeats, let the agent learn a procedure that you can
inspect, test, and edit.

Start with the [single-node implementation spec](walnut-cloud-v1.md).
It defines the first release and its acceptance tests. This document
describes what should remain true as Walnut grows. The
[archived architecture draft](walnut-cloud-architecture-draft.md) retains
the original designs and estimates for future experiments.

## What success looks like

Imagine a support team asking whether to pause shipments to a customer.

1. Support asks Billing whether the customer has an invoice more than
   30 days overdue. Billing can read the invoices. Support can only
   request a decision and a reason.
2. Billing finds a disputed invoice. A reviewer must decide whether to
   exclude it. The turn releases its worker while it waits overnight.
3. A deployment replaces the worker. The reviewer approves the exclusion.
   Billing resumes with the recorded decision and checks the current data.
4. Support receives the result with a timestamp and an evidence reference.
   A separate permission controls whether Support can pause a shipment.
5. After enough examples, Billing proposes a read-only query for routine
   cases. A reviewer checks the rule against unseen examples. Disputes
   still go to a person.
6. An engineer pulls a permitted snapshot and reproduces a decision locally
   without contacting customers or gaining access to live accounts.

The useful measures are how often the team gets the right answer, how
much each accepted answer costs, and whether someone can explain it later.

## What every implementation must preserve

| Promise | Observable behavior |
| --- | --- |
| You own the workspace | A pull produces a standalone SQLite database. Ordinary queries return the actual file bytes. A transfer reports exclusions and never grants live access by copying a file. |
| A wait releases compute | No interpreter, worker slot, or open workspace handle is reserved for a waiting turn. Account separately for streams, timers, storage, and gateway memory. |
| Progress survives a restart | A committed tool result survives with its local change. Recovery resumes at the next recorded step. An uncertain external outcome stays visible. |
| One writer decides each change | Every accepted change has an ordered position in the workspace history. An old writer cannot commit after a handoff. |
| Delegation has limits | The receiving agent checks the caller, permitted operation, data scope, deadline, and remaining budget. A child cannot widen those rights. |
| Learning stays inspectable | A promoted procedure has editable source, test evidence, a version, and a way to disable it. The runtime checks permissions on every invocation. |

These are design requirements. The [current runtime](../knowledge/topics/sqlite-runtime.md)
and [project principles](../knowledge/projects/walnut/intent.md) are the
starting point. Each release must say which guarantees it supports and
which failures it can survive.

## Design map

Technical review date: 2026-12-17.

| Area | Start with | Evaluate when needed |
| --- | --- | --- |
| [1. Architecture](#1-architecture) | Local ownership and bounded queues | Placement across hosts and isolated compute pools |
| [2. Runtime](#2-runtime) | Existing Rust and SQLite runtime | Per-core queues and specialized execution |
| [3. Durable turns](#3-durable-turns) | Stored continuations and a gateway ledger | Approvals, alarms, and migration |
| [4. Storage](#4-storage) | Full SQLite backups | Incremental archives, replicated commits, and shared pages |
| [5. Branches](#5-branches) | Reference merge and full copies | Filesystem clones and page overlays |
| [6. Compute](#6-compute) | Cached modules and fresh instances | Interpreter snapshots |
| [7. Gateway](#7-gateway) | Scoped credentials and a durable dispatch record | Remote tools and controlled delegation |
| [8. Agent communication](#8-agent-communication) | Durable inbox and outbox | Typed operations and binary transport |
| [9. Learned procedures](#9-learned-procedures) | Verified reads | Published procedures across workspaces |
| [10. Developer interface](#10-developer-interface) | Explicit snapshot transfers | Versioned operations and remote inspection |
| [11. Verification](#11-verification) | Restart tests and reference results | Simulation and formal checks |
| [12. Capacity and cost](#12-capacity-and-cost) | Per-stage measurements | Admission control and deployment choices |

## 1. Architecture

Separate three kinds of state. Workspace records describe work. The
gateway ledger describes attempts to contact other systems. A directory
maps stable workspace identities to their current owners. Each has one
authority for writes. Other components can rebuild their indexes from
these records.

Start with a local directory, a worker service, and a separate gateway.
The boxes below describe responsibilities. Several can run in the same
process on a trusted host. Split them only for isolation, availability,
or independent scaling.

```mermaid
flowchart TB
    Client[Client or webhook] --> Edge[Authenticated ingress]
    Edge --> Router[Owner lookup]
    Router --> Queue[Bounded work queues]
    Queue --> Worker[Workspace executor]
    Worker <--> DB[(SQLite workspace)]
    DB --> Backup[Consistent snapshot]
    Backup --> Archive[(Immutable archive)]
    Archive --> Reader[Authorized snapshot reader]
    Edge --> Reader
    Worker -->|Committed dispatch| Gateway[Gateway]
    Gateway <--> Ledger[(Dispatch and budget ledger)]
    Vault[Credential vault] --> Gateway
    Gateway <--> Provider[Model or tool provider]
    Gateway -->|Provisional stream| Edge
    Gateway -->|Result ready| Router
    DB -->|Committed intents| Relay[Alarm and peer relay]
    Relay --> Router
```

### 1.1 Route by identity, schedule by work

Give each workspace an immutable identity independent of its display
name, host, and signing key. Resolve a name once at admission. Record the
resolved identity on the request. A later rename cannot redirect a retry.
A fork always receives a new identity.

At low volume, look up an owner in the local directory. At higher volume,
assign workspaces to virtual shards. Cache the shard map at ingress with
a generation number. An owner that no longer serves a shard returns a
redirect containing the newer generation. Bound redirects and refresh
from the directory on disagreement. Routing hints never authorize writes.

Group small workspaces for placement and recovery. Keep an exception
map for hot workspaces. Move a busy agent independently when queue time
stays high across several windows. Charge migration against a bandwidth
budget and apply a cooldown to avoid moving it back immediately.
If one agent saturates a writer, move read-only queries to snapshots
before considering concurrent writes.

### 1.2 Isolate the expensive parts

Use separate queues for interactive turns, model completions, background
timers, compilation, and speculative work. Reserve capacity for cancellation
and completion so a flood of new turns cannot strand accepted work.
Within each class, rotate through tenants. Debit measured execution time
and bytes read against each tenant's allowance. Bound admitted bytes as
well as the number of tasks.

An idle workspace needs no dedicated process or open connection. A waiting
turn still owns durable records. Its stream may also need network buffers,
a deadline, and a budget reservation. Monitor these resources separately.
For an overloaded gateway, reject new streams before accepting the next
turn or offer asynchronous delivery with a durable result handle.

Use dedicated processes or virtual machines where the threat model
requires isolation between customers. A shared virtual machine contains
the consequences of some host failures but leaves its occupants sharing
a failure domain. The first release assumes a trusted host. Opening it
to unrelated customers requires separate isolation tests and a review of
the data paths in sections 6 and 7.

## 2. Runtime

### 2.1 Keep one implementation of local semantics

Build `walnutd` from the existing Rust runtime. Keep terminal rendering,
interactive prompts, and platform-specific ingestion behind feature
boundaries. Share the SQL schema, permission checks, journal logic,
tool dispatch, branch merge, and verification code with the command-line
client. Run the same scripted requests against both entry points.

| Boundary | Runtime operation | Test substitute |
| --- | --- | --- |
| Workspace | Open, commit, back up, publish a version | Temporary files with injected failures |
| Dispatch | Submit an immutable request, look up its status, cancel | Scripted provider and durable request counter |
| Clock | Read wall time, measure elapsed time, arm a deadline | Virtual clock with explicit jumps |
| Identity | Resolve an agent and check a grant | Fixed directory with key rotations |
| Execution | Run a bounded local step and return its effects | Recorded results or a forced trap |

Keep these interfaces at the level of operations. A virtual call for each
SQLite page read would impose complexity before a second storage backend
exists. Make the first storage experiment an external backup and restore
tool. This also lets a failed prototype leave the runtime unchanged.

Keep a thread-safe SQLite build when threads use separate connections.
SQLite's [threading modes](https://sqlite.org/threadsafe.html) apply to
the library as well as connection use. Assign each live connection to
one executor at a time. Release it before waiting on a provider. Set
connection limits on every open and verify them after migrations.

### 2.2 Measure scheduling overhead before replacing the scheduler

Begin with a bounded pool for blocking SQLite and interpreter work.
Network tasks post completions to the pool. A worker runs one local step,
commits its result, and yields. Keep one runnable queue entry per agent
with a pending-work flag. On release, recheck the flag under the same
lock that controls admission. This closes the race between the last
queue check and a new arrival. A restart scan repairs missed notifications.

For short steps, test batching several calls to the same worker. Cap both
batch length and elapsed time. Never hold a SQLite transaction open while
waiting to fill a batch. For disk-heavy workloads, compare per-core queues
with the shared pool using the same trace. Measure queue imbalance,
context switches, cache misses, and the slowest interactive requests.
Try asynchronous disk submission first in the archive writer where many
independent writes can be grouped.

Avoid a custom fiber stack until profiling identifies blocked threads as
the bottleneck. A synchronous SQLite call can enter a user function that
runs WebAssembly. Account for nested calls, traps, and unwinding in the
stack budget. Test the maximum allowed nesting before reducing stack size.

### 2.3 Memory and dependency budgets

Separate long-lived caches, active workspace state, and scratch space.
Cap caches by resident bytes. Evict cold entries when a tenant exceeds
its share. Coalesce concurrent loads of the same immutable module or
segment with one in-flight request. If one waiter times out, detach it
without cancelling a load that other waiters still need.

A step can use a scratch arena for parsing and temporary rows. Copy every
outgoing record into owned storage before returning the arena. Use normal
resource cleanup for file handles, statements, streams, and reservations.
Count memory in SQLite, interpreter stacks, and transport buffers as well
as bytes allocated through the arena.

Build a release matrix from [Cargo.toml](../Cargo.toml). Compare the
current client, a headless build, and a headless build with optional
ingestion removed. Record stripped size, startup faults, resident memory
after warmup, and build time. Moving a library to the gateway changes
where its cost appears. Count both processes. Keep existing parsers and
transport libraries unless a measured gain warrants another implementation.

## 3. Durable turns

### 3.1 Persist the continuation

The workspace owns the next step. The gateway owns the record of external
dispatch. A network connection can disappear without erasing either record.

```mermaid
sequenceDiagram
    participant W as Workspace
    participant G as Gateway ledger
    participant P as Provider
    W->>W: Commit request and continuation
    W->>G: Submit stable dispatch ID
    G->>G: Persist claim before sending
    G->>P: Send request
    Note over W: Worker can stop
    P-->>G: Complete reply
    G->>G: Persist reply
    G-->>W: Notify current owner
    W->>W: Commit reply and next step
    W-->>G: Acknowledge commit
```

If a notification disappears, the next worker can retrieve the reply.
If the provider acts and the gateway loses the reply, the outcome may
be unknowable. Reconcile with the provider when possible. Otherwise show
the uncertainty before anyone retries. A partial stream cannot authorize
a tool call. See the [recovery rules](walnut-cloud-v1.md#gateway-and-recovery).

Extend this pattern to approvals, timers, and peer replies. Bind each event
to a turn, step, and expected action. Accept one resolution. Recheck
permissions and relevant data before acting on an old approval. If the
action changes, ask again. Preserve the format version of pending work
across upgrades.

A scheduler must discover overdue work even if an agent never receives
another message. Start with a scan of committed wakeups. Add a separate
index only when scans miss the required delivery time. Test recovery by
dropping the last index update for an otherwise idle agent.

Store the current step, its exact request, a digest, and the version of
the code that can interpret the result. For several tool calls, persist
their order and the next index. A successful local transaction records
the result and advances the index together. A trap leaves the next index
unchanged unless the transaction records a definitive failure.

```mermaid
stateDiagram-v2
    [*] --> Ready
    Ready --> Waiting: Commit dispatch
    Waiting --> Tools: Accept complete reply with calls
    Tools --> Tools: Commit one tool result
    Tools --> Ready: Finish batch
    Waiting --> Done: Accept final reply
    Waiting --> Unknown: Cannot reconcile send
    Waiting --> Cancelled: Cancel wins
    Waiting --> Expired: Deadline wins
    Tools --> Failed: Definitive error
```

This diagram covers model waits. The [first release](walnut-cloud-v1.md#durable-turn-contract)
defines the full state checks. For future concurrent sessions, maintain
a separate conversation order and workspace revision. Let a new user
message queue, cancel, or supersede an earlier turn only through an
explicit operation. Never silently attach it to an in-flight model request.

### 3.2 Long approvals

Persist a proposed action with its normalized arguments, target identity,
data revision, authorization scope, expiry, and a single-use decision ID.
Keep the decision secret out of logs and links that may be prefetched.
Opening a notification shows a preview. An authenticated submission
records the decision and the identity of the reviewer.

Accept a decision only while the matching step is waiting. Use the same
conditional update for expiry and cancellation. If a reviewer responds
twice, return the recorded result. If the destination, amount, or policy
changes, invalidate the old proposal. Recheck the approved action at
dispatch. A grant to inspect a proposed transfer cannot authorize a
different transfer produced by a later model call.

### 3.3 Alarms without a scan on every tick

The [current schema](../sql/schema.sql) indexes `_wakeups.due_at` within
one workspace. For many cold workspaces, keep only the earliest due time
per agent in a shared index. When an agent wakes, read all due items in
order with a bounded batch size. Publish the next minimum even when
the batch was empty.

Write an alarm change with the workspace transaction. Include a monotonic
generation and a tombstone when the last timer disappears. Index updates
replace older generations only. Keep the last applied generation after
deletion so delayed updates cannot resurrect a cancelled timer.
Use a min-heap for the near future and an ordered disk index for the rest.
Introduce a timing wheel only if heap operations dominate delivery.

A local outbox inside a closed file cannot wake itself. Until there is
a shared committed change stream, register a durable dirty marker in the
directory **before** a transaction that may change the next alarm.
Serialize marker updates with the workspace owner. After committing,
refresh the index and clear only the matching marker generation. A crash
before the workspace commit causes an extra read. A crash afterward
leaves a discoverable repair job. Sweep dirty markers independently of
user traffic and periodically compare the full index with the source.

Use wall time for scheduled instants and elapsed time for running limits.
Handle daylight saving transitions explicitly for calendar schedules.
Deduplicate by schedule identity and intended occurrence. For a missed
interval, support either one coalesced run with a count or bounded catch-up.
Add jitter only when the schedule permits it.

### 3.4 Upgrade, drain, and restore

Store a schema version and a continuation version separately. Deploy
readers for the next version before writers produce it. Keep the earlier
reader available while turns still reference it. If that is impossible,
pause affected turns and describe the migration required. Test upgrades
with a pending approval and a tool batch half complete.

Drain a host by stopping admission, committing active local steps, and
returning placement to the directory. Gateway streams remain independent
of a worker address. Route results using the stable workspace identity.
A replacement worker reads outstanding calls from storage. Preserve old
dispatch IDs across a move, even when the owner epoch changes.

## 4. Storage

Begin with ordinary SQLite files, backups, and one owner per workspace.
Move independent workspaces to separate hosts before splitting a database
into pages. Measure the cost of moving a busy workspace and restoring a
backup under realistic load.

**Ownership and durability**

A planned move stops new writes, drains committed work, transfers the
last committed position, and activates the new owner. For an unplanned
move, require evidence that the old owner can no longer publish writes.
If ownership is uncertain, pause writes.

A replicated design must define how storage accepts a new ownership
epoch, rejects stale writes, and recovers the committed history before
serving traffic. Test a paused writer that resumes after its replacement
has committed. Include failure detection in the measured recovery time.

Publish a failure table for each storage option. Cover process crashes,
disk loss, host loss, and loss of a location. State which acknowledged
writes survive and how long recovery took in tests. A backup schedule
alone gives no bound on data loss when uploads fail.

A rollback to an older snapshot omits later changes. Keep the current
history available for reconciliation. Prefer a forward repair after an
upgrade has accepted new writes. Restoring a backup must never silently
resend a previously dispatched action.

### 4.1 First optimization, incremental backups

Use the [existing backup path](../src/workspace.rs) to obtain a consistent
SQLite image. The [SQLite backup interface](https://sqlite.org/c3ref/backup_finish.html)
is the baseline. Throttle backup work and record restarts under write
load. Hash fixed-size extents of the completed image and upload only
extents absent from this tenant's archive. Start with larger extents
than a single page to reduce metadata and request count.

This approach still reads the whole image. It reduces network traffic
when successive images share data. Measure bytes read locally, bytes
uploaded, peak temporary disk usage, and time until a restore succeeds.
If local scanning dominates, evaluate a change stream. If upload latency
dominates, group extents into larger objects before changing SQLite.

```text
Snapshot
  workspace_id, history_id, revision, parent_snapshot
  sqlite_page_size, logical_length, schema_version
  continuation_versions, root_digest, key_version
  created_at, retention_class

Extent
  logical_offset, plain_length, content_digest
  segment_id, segment_offset, stored_length, encoding, key_version
```

Read the actual page size from the snapshot. Use a logical length to
represent truncation. Separate the content digest from the physical
location. A compactor can then relocate live bytes without changing the
logical snapshot. Bind each location to a generation so readers never
mix old offsets with a new object.

### 4.2 Publication protocol

1. Pin the source revision and build the list of immutable objects.
2. Upload missing objects under unique names. Verify lengths and digests.
3. Persist an immutable manifest that names all required objects.
4. Advance the head only if the expected history, owner epoch, and
   previous revision still match. Reject a stale publisher.
5. Record the last restorable revision and release the source pin.
6. Reclaim abandoned uploads after their grace period and a reachability check.

When publication times out, read the head before retrying. The same
manifest is a successful retry. A newer head must never move backward.
Keep a backup head distinct from the authoritative write head. A lagging
archive can serve a historical read only when the caller accepts its age.

A restore first reconstructs a temporary file. Verify its length, content
digests, SQLite integrity, and workspace identity. Start the recovered
copy without delivery rights. Reconcile gateway entries and peer receipts
that may be newer than the backup before enabling writes or schedules.

### 4.3 Replication when backup recovery is insufficient

Separate asynchronous backup from synchronous replication. The latter
needs an authoritative ordered log and an explicit commit decision.
A local SQLite commit followed by a network callback leaves a gap.
The [SQLite write-ahead log hook](https://sqlite.org/c3ref/wal_hook.html)
runs after commit. Use it as a wakeup hint for background work.

For a prototype, give the writer a private staging copy. Run the local
transaction there, then close the transaction before replication.
Collect the resulting changed pages, final database length, and committed
dispatch and timer intents. Extract logical intents from runtime tables
within the staged revision. Avoid decoding SQLite table mutations from
arbitrary page writes.

```text
CommitBatch
  shard_id, workspace_id, history_id, owner_epoch
  expected_revision, new_revision, transaction_id
  page_size, final_page_count, changed_pages
  dispatch_ids, alarm_generation, batch_digest
```

Append the batch through an established consensus implementation. Apply
the ownership check and expected revision in the same ordered state
machine as the batch. Publish the committed revision to readers and
relays only after the group commits it. The writer may acknowledge success
when the revision is durable and reads can meet its revision token.
A staged local success alone cannot release a webhook or model call.

On an ambiguous append, look up the transaction ID in the committed log.
Keep later writes for that workspace blocked until the outcome is known.
Discard uncommitted staging state after a failed proposal. Rebuild the
local image from the last published snapshot plus committed batches.
Apply each batch once in revision order. A gap requires repair.

The first prototype can diff two consistent images. This is expensive
but provides a reference for incremental capture. For a later virtual
file system, test actual transaction boundaries against the
[SQLite file format](https://sqlite.org/fileformat2.html) and
[write-ahead log format](https://sqlite.org/walformat.html).
A call to `xSync` alone cannot identify the logical transaction.
Cover page spills, rollback, savepoints, truncation, checkpoints,
log reuse, and multiple writes to the same page. Never publish frames
from an incomplete transaction.

### 4.4 Fencing, batching, and failure domains

Record a new owner epoch through the same replicated group that commits
writes. The new owner must observe the committed fence and apply the
preceding log before serving. Reject old epochs even if a stale node's
local lease clock says it still has time. Do not rely on a separately
cached lease to protect a second writable manifest store. Derive archive
publication rights from committed state.

Group independent workspaces in one replicated shard to amortize log
flushes. Bound a batch by bytes and oldest waiting request. Measure the
delay introduced by batching at low traffic. A large workspace must not
block small control records behind a multi-megabyte payload. For large
batches, test uploading immutable chunks first and committing references
only once the chunks meet the same durability policy as the log.

| Failure | Local disk and backup | Replicated design goal |
| --- | --- | --- |
| Worker stops | Reopen intact disk and resume | Reattach to the current committed revision |
| Host disk is lost | Restore the last verified backup and report the gap | Recover acknowledged batches from surviving replicas |
| One location disappears | Depends on backup placement and upload progress | Continue only with a surviving quorum and all referenced data |
| Network splits | No automatic takeover without fencing | Reject writes on the side without a quorum |
| Gateway ledger is missing | Quarantine uncertain dispatches | Apply the same rule even if workspace replication succeeds |

For three replicas, place one in each of three independent locations
when the contract covers one location failure. Include the gateway ledger,
directory, credentials, and object dependencies in the failure test.
Measure detection, fencing, replay, and queue delay separately.

### 4.5 Read replicas, encryption, and reclamation

Offer three read modes. A pinned read names an immutable history and
revision. A minimum-revision read can wait for a replica or return its
actual revision with a retry response. A current read goes through the
owner or a read barrier in the replicated group. A newer revision on a
different history cannot satisfy an earlier token after restore.

Deduplicate public runtime images globally only when their provenance
is known. Scope private content lookup and encryption to the tenant or
to a smaller deletion domain. Never let a caller probe another tenant's
object existence. Keep storage credentials out of the snapshot reference.

Trace reachability from current heads, retained versions, active forks,
reader pins, uploads, and replication checkpoints. Protect objects created
during a sweep with a generation barrier. When repacking a sparse segment,
copy live extents, verify them, publish the replacement mapping, wait for
old readers to drain, and then delete the old segment. Test cancellation
at each step. Throttle compaction when it competes with interactive reads.

A history link is useful for navigation. Treating every parent link as a
permanent retention root would prevent any cleanup. Store retention
decisions separately and keep the dependencies required to reconstruct
each retained version. Bound delta chains with periodic full manifests.

## 5. Branches

A fork captures one committed position. It receives a new identity and
starts without live delivery rights. A speculative branch can propose
local changes. Only the parent can authorize an external action after
accepting the result.

Verify a candidate against its inputs. If the parent advances, compare
the base, candidate, and current parent. Recheck the merged result before
commit. Record accepted changes with undo information. Reject conflicts
without partially updating the parent.

An optimized merge must produce the same visible rows, files, history,
and pending deliveries as the reference merge. Use the [branch merge model](../formal/WasmBranchMerge.tla)
for conflicting writes. Compare files, history, and delivery records in
full workspace tests. A fast root swap is unsafe if it also installs a branch's private runtime records.

Consider shared immutable pages only if full copies dominate cost.
A prototype must identify SQLite transaction boundaries, survive a crash
at each publication step, and preserve readers pinned to older versions.
Measure creation, first read, first write, merge, and reclamation separately.

A snapshot reference identifies data. It grants no access by itself.
For a limited grant, expose only the permitted rows and files through a
controlled reader or a filtered export. Keep active reader and branch
references alive during cleanup. Define deletion separately for each
agent, tenant, shared copy, and backup. A shared tenant key cannot erase
one agent independently.

### 5.1 Make one base image per race

The [branch implementation](../src/wasm/branch.rs) provides the reference
for fork, isolated merge, and race behavior. Start by measuring how much
time each spends preparing the base, copying, verifying, and merging.
For a race with 100 candidates, prepare one consistent immutable base
and give each candidate a private writable copy. Keep the base pinned
until the final merge or cancellation completes.

On a filesystem with copy-on-write cloning, try cloning the closed
standalone base before writing a custom overlay. Keep the ordinary
SQLite file format and private journal files. Test the actual storage
volume for clone support and fall back to a normal copy. Never clone
only the main file of a live database with uncheckpointed writes.
Track physical allocation after the first write and during cleanup.
A cheap clone can still exhaust disk when candidates touch most pages.

### 5.2 Page overlays as a second experiment

Use a persistent tree mapping page numbers to immutable extents. A branch
holds a root reference, base revision, logical page count, and a private
map of replacements. Read the newest replacement first. On truncation,
mask the removed range so a later extension cannot reveal old bytes.
Keep a savepoint stack for the map and logical length. Test rollback
after both a truncate and an append.

Copying a root reference can take constant time in the size of the
database. Durably registering a branch, enforcing quotas, and hydrating
its first page still take work. Report these costs separately.
Use an in-memory overlay only for disposable speculation. A branch
that can wait for a model must persist its overlay before releasing the
worker or explicitly agree to restart from its base.

Share one read cache across candidates for the same authorized base.
Key entries by immutable content and access domain. Coalesce identical
cold reads and limit concurrent hydration per tenant. Cache private
dirty pages separately. Discarding a branch releases its pin and queues
cleanup. Budget temporary space until the cleanup actually completes.

### 5.3 Merge by meaning

Use the same allowed change set for a slow merge and an optimized one.
An internal table, approval, pending delivery, or credential change must
never enter through a candidate's page map. Treat proposed schema changes
as a separate operation with explicit review. For ordinary rows with a
stable key, compare the complete values, including absence.

| Base, parent, candidate | Decision |
| --- | --- |
| Candidate equals base | Keep the parent |
| Parent equals base | Apply the authorized candidate change |
| Both produced the same value | Keep one copy if the operation permits coalescing |
| Different edits to the same key | Reject and report the key |
| One side deleted and the other edited | Reject and report the key |
| Both appended using generated identifiers | Remap only where dependent references can be preserved |

Use file paths and content digests for files. Validate namespace changes,
including a directory replaced by a file. Run constraints and a bounded
read-only verifier on the proposed final state. A read-only verifier still
needs limits on time, output, temporary storage, and callable functions.
Record the winning candidate, undo entries, and merge result in one parent
transaction. An interrupted merge exposes either the old or the new state.

Disjoint writes can still invalidate a decision. For example, two
branches each reserve the last unit by inserting different order rows.
The keys differ, but the combined result oversells the product. Require
a final inventory predicate or reject on any parent revision change
when the necessary read dependencies are unknown.

For large tables, compare keys only in tables touched by the branch.
Treat any change summary as a hint until tests show it covers triggers,
cascades, bulk imports, and rollbacks. Fall back to the full comparison
when coverage is uncertain. Sample optimized merges against the full
reference result and stop using the optimization on disagreement.

### 5.4 Large files

Keep the bytes in `fs_blobs.data` for standard SQLite workspaces.
A tagged pointer in that column changes the result of ordinary SQL and
can pass silently through a copy. Deduplicate archived extents below the
SQLite interface first. Measure bytes read for metadata-only queries,
small range reads, and full exports.

For very large external datasets, offer an explicit immutable attachment
with digest, length, access grant, and retention policy. Record whether
the attachment is required for replay. A portable export either includes
the content or reports the missing dependency before transfer. Never
present a partial dataset as a self-contained backup.

## 6. Compute

### 6.1 Select the cheapest authorized execution path

| Work | Execution path | Preconditions |
| --- | --- | --- |
| Known parameterized read | SQLite statement | Valid schema, typed bindings, read permission |
| Literal request | [Existing request parser](../src/wasm/fast_req.rs) | Exact supported syntax and normal tool authorization |
| Verified computation | WebAssembly module | Matching source, interface, policy, and data assumptions |
| New local computation | CPython in WebAssembly | Bounded memory, execution time, and workspace access |
| Ambiguous task | Model through the gateway | Explicit model permission and available reservation |

Treat these as execution choices. A compiled skill can be fast while
its input query is expensive. Meter statement execution, data movement,
and guest execution separately. A failed authorization always ends the
attempt. A parser miss can use another permitted path. A timeout after
a possible side effect goes through recovery before any retry.

Cache prepared statements only on the owning connection. Invalidate
them after incompatible schema or policy changes. Bind all varying
values. Reject multiple statements on read endpoints and restrict
functions that can call external systems. Place independent caps on
rows, result bytes, temporary storage, and elapsed time.

### 6.2 Separate portable modules from trusted native caches

Walnut already stores source, WebAssembly, and optional compiled bytes
in [the compiler](../src/wasm/compile.rs). The
[module loader](../src/wasm/mod.rs) checks a host key before
deserialization. That key describes compatibility. It cannot establish
who produced the bytes. [Wasmtime's deserialization contract](https://docs.wasmtime.dev/api/wasmtime/struct.Module.html#method.deserialize)
requires trusted input.

Discard imported native caches before any runtime code can load them.
Validate portable WebAssembly and compile it in a bounded service.
Store the result in a service-owned cache outside writable workspaces.
Key it by module digest, engine version, target architecture, processor
features, and compilation settings. Bind the cache entry to the exact
module and configuration. Reject corrupt or incompatible entries and
compile again from the validated module.

Limit concurrent compilations, input size, and compiled bytes per tenant.
Combine identical requests for the same allowed cache key. Keep public
runtime images separate from private modules. Measure the cold compile,
warm module lookup, instantiation, and execution as distinct stages.

### 6.3 Reduce Python startup in increasing order of complexity

The [current Python runtime](../src/wasm/cpython.rs) already caches the
compiled module and can reuse a warm worker. Its local reuse conditions
include the bundle, memory limit, workspace mode, and job count. A cloud
implementation also needs an explicit isolation domain.

1. Compile the trusted CPython bundle once per supported engine and target.
   Verify the bundle before loading it. Measure the remaining import cost.
2. Share immutable compiled code. Create a fresh store and host context
   per invocation. Prepare common linking work once where supported.
3. Compare a bounded warm pool dedicated to one workspace with a fresh
   instance. Expire idle workers. Discard any worker after a trap or
   interrupted host call.
4. Only if initialization still dominates, prototype a snapshot at a
   controlled boundary after trusted imports and before tenant input.

The snapshot must account for linear memory, mutable globals, tables,
runtime initialization state, and any references held by the host.
Capture only at a defined entry point with no suspended host call.
Build new file descriptors, workspace mounts, clocks, random sources,
fuel counters, and output pipes for each invocation. Reject a snapshot
if the engine cannot restore all required state. Do not copy a live
interpreter call stack between workers.

For a Linux experiment, map a sealed memory image privately into
reserved slots and compare remapping with dirty-page reset. Track
page faults, reset cost, resident bytes, address space, and contention
when many cores return slots together. A reset of memory alone says
nothing about globals or host handles. Retire a slot on any unexpected
memory growth or incomplete reset.

Run alternating workspaces with distinct files, environment values,
module globals, and random inputs. Exercise normal completion, traps,
memory growth, and cancellation. Compare each result with a fresh
instance. Test for residual open handles and background work after
every path. An isolation failure disqualifies the optimization.

### 6.4 Bound guest work and file effects

Use engine fuel for guest instructions and an elapsed deadline for the
whole step. Meter host work separately. A single guest instruction can
request an expensive database scan or a large file copy. Limit call
depth, open files, bytes in flight, and output expansion. Return a
structured limit error that identifies the exhausted resource.

Expose a private workspace view. Read unchanged files lazily and stage
writes separately. Commit file content, directory entries, undo records,
and the tool result together. Discard uncommitted file changes on a trap.
Earlier committed tool effects remain in the journal. Keep network
credentials and raw host directories outside the guest context.

## 7. Gateway

### 7.1 Separate stream delivery from durable dispatch

Ingress authenticates a caller and routes commands. The gateway owns
provider connections and a durable record of each accepted dispatch.
A stream proxy may restart without losing that record. For high volume,
partition the ledger by dispatch identity and route all retries to its
authoritative partition. Preserve enough history to recognize duplicates
for the whole replay window.

Store a bounded set of recent stream events with sequence numbers.
A reconnecting client supplies its last sequence. Replay retained events
or return the committed result when the gap is too old. Slow clients
cannot hold unbounded output buffers. Drop provisional events or detach
the stream while preserving the complete provider response within the
configured response limit.

Separate user text, tool arguments, usage, and termination metadata.
Never execute a tool from incomplete arguments. A provider disconnect
after partial output leaves an uncertain request unless the provider can
supply its final result. Record attempts separately from accepted replies
so billing investigations can account for both.

### 7.2 Credentials and destinations

Resolve a credential handle only after checking the tenant, workspace,
operation, destination, policy revision, and current grant. Bind it to
an approved scheme, host, port, and service operation. Derive sensitive
headers at the gateway. Never accept a raw authorization header from a
model as a substitute for a grant.

Resolve destinations in the gateway's network environment. Check the
actual connection address against policy and repeat the decision on
redirects. Keep credential scope separate from connection reuse. Pool
connections by compatible transport and authentication policy. Apply
timeouts to resolution, connection, first response, and total duration.

Keep provider keys out of tool results, trace fields, and error messages.
Record the credential handle and policy decision for an audit. Treat
arbitrary workspace data as sensitive even when the managed credential
store is empty. Inspection and redaction cannot guarantee that imported
user content contains no secrets.

### 7.3 Remote tools and human review

For Model Context Protocol (MCP) tools, register the remote endpoint
and allowed operations with the gateway. Version the tool description
and input schema. Recheck the approved operation after a tool catalog
refresh. Keep access and refresh tokens in the vault. Serialize refresh
per account and record the new token generation before retrying access.
Do not automatically repeat an uncertain write after an authentication
error.

Keep local process launch disabled for imported configurations. If a
legacy integration requires a process, run an explicitly installed
adapter in its own isolation domain with a fixed executable, limited
filesystem access, and separate network rules. Bound its lifetime and
output. Reuse [Walnut's MCP behavior](mcp-client.md) as the compatibility
reference.

A message or file from an external source may contain instructions.
Propagate its origin across saved results, summaries, and peer messages
when available. Use this evidence to require additional approval for
sensitive operations. A single flag on the current turn cannot cover
data stored and reused days later. Enforce destination and action
permissions even after a verified procedure runs.

## 8. Agent communication

Start with durable messages over a simple transport. Record the outgoing
message with the sender's change. Retry with the same message ID. The
receiver commits its inbox entry before acknowledging it. Keep duplicate
detection records for the entire retry window. Test lost acknowledgments
and duplicate delivery separately from external tool execution.

| Exchange | Minimum contract |
| --- | --- |
| Message or event | Sender, recipient, message ID, payload, and expiry |
| Task | Inputs, acceptance rule, deadline, permissions, and reserved budget |
| Snapshot or branch | Source version, allowed data, permitted operations, and expiry |
| Fact | Claim, source reference, observation time, and freshness requirement |
| Skill | Editable source, version, required permissions, and verification evidence |

Reserve a child's maximum spend before dispatch. Include outstanding
reservations when admitting other work. Settle actual charges once.
Keep uncertain charges reserved until reconciliation. A hard spending
limit requires a bound on provider charges before sending. Reject the
request under that policy if the charge cannot be bounded.

Propagate cancellation to active children. Stop new work immediately
after recording cancellation. Account for requests already in flight.
Bound delegation depth and fan-out. Give each tenant a fair share of
worker time and queue capacity.

### 8.1 Grant the operation, then authenticate the message

Use stable agent identities and rotate signing keys independently.
Begin with a directory grant for a named operation. Use signed delegated
grants when another owner needs to verify the scope without contacting
the issuer on every request. An example grant for Support follows.

```json
{
  "issuer": "acme/billing",
  "subject": "acme/support",
  "audience": "acme/billing",
  "operations": ["overdue"],
  "fields": ["decision", "reason", "as_of", "evidence_ref"],
  "max_cost_microunits": 50000,
  "currency": "USD",
  "max_hops": 1,
  "can_delegate": false,
  "policy_revision": 42,
  "expires_at": "2027-01-01T00:00:00Z"
}
```

Resolve display names to immutable identities before signing. Bind the
sender, recipient, operation, message ID, payload digest, expiry, and
budget reservation to the authenticated envelope. Check the entire
delegation chain. Intersect permissions at each step. An empty
intersection denies access. A grant describes a spending ceiling.
Only the ledger can reserve actual funds.

### 8.2 Delivery and recovery

The [current peer tables](../sql/schema.sql) use `_team_outbox.id` and
`_team_inbox.origin`. Define a canonical origin from sender identity,
sender history, and message ID. Retain the payload digest and acceptance
outcome. An identical retry receives the prior receipt. A different
payload under the same origin is an error.

1. Commit the sender's change and outgoing message together.
2. Wake a relay from a durable work index. Reuse the dirty-marker
   protocol for local files or consume the committed shard log.
3. Check identity, destination policy, budget, expiry, and size before
   scheduling work on the recipient.
4. In one recipient transaction, insert the origin and schedule the
   accepted task. Return a receipt only after commit.
5. Record the receipt at the sender. A reply is a separate durable
   message linked to the task ID.

A receipt says that the recipient accepted the request. Completion,
verification, and settlement have separate states. A delayed message
from a previous owner can still represent a valid committed outbox row.
Verify its committed origin instead of dropping every older epoch.
Replay after restoring a sender backup requires reconciliation with
the recipient's retained receipts.

### 8.3 Wire format experiment

Start with a versioned structured message over an authenticated
connection. Keep the logical envelope identical for local and remote
delivery. If encoding or allocation dominates measured task cost,
compare a length-delimited binary frame with the same checks.

```text
Header
  version:u16, flags:u16, kind:u16, header_length:u16
  message_id:16, trace_id:16, parent_id:16
  sender_id:32, recipient_id:32, sender_history:16
  deadline_ms:i64, remaining_hops:u16, reservation_id:16
  grant_length:u32, payload_length:u32, payload_digest:32
Body
  grant, payload, authenticator
```

Specify network byte order, exact size limits, signature coverage,
and allowed extensions before implementing the frame. Reject unknown
mandatory fields. Check lengths before allocation and cap decompressed
size. A digest identifies a payload but cannot reconstruct it. Retain
authorized content for the requested replay period or report that
replay is incomplete.

For a snapshot handoff, send the workspace identity, history, revision,
root digest, expiry, and a scoped grant. A receiver authorized for only
a few tables must use a filtered export or a controlled reader. A short
reference saves transfer at handoff. Measure subsequent page reads,
region transfers, and cache misses as part of the task.

### 8.4 Budget conservation and cancellation

Use integer units per currency and a pinned price schedule. Keep the
first ledger for a root task and its children on one partition. This
makes reservation, split, and settlement ordinary local transactions.
For each resource, enforce the following invariant.

```text
initial_limit = available + active_reservations + unsettled + spent
```

Count each unit in exactly one category. A split transfers reserved
units to the children. A provider claim moves its maximum charge into
unsettled funds before sending. Settlement moves the actual charge to
spent and releases the rest. Deduplicate all changes by operation ID.
Include input, output, tool fees, and rounding in the upper bound.

For a one-dollar task, four 20-cent children leave 20 cents available.
If one child finishes at 12 cents, 28 cents become available. Cancelling
a second child whose 20-cent call may have reached the provider leaves
that amount unsettled. The available balance stays at 28 cents.

Store child edges before issuing requests. A cancelled parent cannot
create new children. Persist a cancellation even if it arrives before
the task. Check it at admission and before each dispatch. Use a bounded
ancestor list for short chains. For larger workflows, use an approximate
membership check only to request an exact check. Bound retries, hops,
and total tasks even for cycles that policy explicitly permits.

### 8.5 Replay, residency, and federation

Record causal links between request, acceptance, result, verification,
and settlement. For repeatable local tests, capture permitted inputs,
clock readings, random values, and external outcomes. Replace peers with
recorded replies. If a dependency is missing, identify the unavailable
step. Keep replay isolated from live delivery and credential resolution.

Apply location rules to requests, logs, backups, model endpoints, and
derived artifacts as well as snapshots. Resolve the intersection before
transfer. For external Agent-to-Agent (A2A) or MCP endpoints, translate
the remote protocol at the gateway. Map external identities to local
grants and preserve upstream request IDs. Refuse an operation if the
adapter cannot represent a required restriction.

## 9. Learned procedures

The [current specialization work](futamura.md) tests a narrow class of
repeated reads. The longer-term opportunity is to let two agents agree
on a tested operation that replaces repeated model calls.

For example, Billing could publish
`overdue(customer_id, as_of_date, policy_version)`. It reads current
invoices and returns a decision, reason, and evidence reference. The
policy defines how to treat dates, payments, credits, and disputes.

1. Collect authorized examples and identify the stable rule and changing inputs.
2. Prefer a short SQL query. Use Python or WebAssembly when the task needs it.
3. Compare results with an independent reference on past and unseen cases.
   Include exactly 30 days, partial payments, missing data, and disputes.
4. Run the candidate alongside the existing process without changing decisions.
   Record disagreements, latency, and cost for both paths.
5. Publish the approved version with its input contract, data dependencies,
   and source digest. Check all three on every call.
6. Disable the procedure on drift or failed checks. Return a clear reason.
   Escalate to a model only when the caller permits the extra cost and access.

Track accepted answers per total request, including rejected inputs and
fallbacks. A procedure that handles only easy cases can look fast while
saving little. Include verification, review, and maintenance in the cost.

### 9.1 Publish a narrow contract

Keep the term *protocol crystallization* for the point at which repeated
agent conversations become a named, versioned operation. The caller
binds to an operation and a compatible contract. The provider records
the exact implementation digest used for every reply. A compatible
implementation change need not force every caller to regenerate code.
Allow a caller to pin a specific digest for audited work.

```mermaid
sequenceDiagram
    participant S as Support
    participant B as Billing
    participant Q as Verified query
    S->>B: overdue(customer, date, policy version)
    B->>B: Check grant, contract, budget and inputs
    B->>Q: Read current invoices at one revision
    Q-->>B: Decision or unsupported case
    alt Supported
        B-->>S: Decision, evidence, revision and version
    else Dispute or policy mismatch
        B-->>S: Review required with reason
    end
```

Consider the rule "more than 30 calendar days overdue." Pass a business
date explicitly. Require a defined calendar and currency. Separate an
empty result, a missing customer, and incomplete invoice data. If a
dispute can affect the decision, return a review outcome. An unhandled
case cannot silently become permission to pause shipment.

### 9.2 Cache the procedure before caching its answer

Cache the validated plan using the contract, implementation, schema,
and policy versions. Read the current rows on each call. If multiple
requests ask for the same fact, combine reads only when authorization,
input, freshness, and snapshot requirements match. A result cache also
needs a data revision or a proven invalidation rule. Include revocation
and deletion in its tests.

For repeated requests over many customers, compare one parameterized
query per customer with a bounded batch of customer IDs in one read
transaction. Return a result per authorized ID. Measure waiting time
introduced by batching. Check that callers cannot infer another
customer's invoices from a shared aggregate.

### 9.3 Promotion and retirement

Record the procedure source, authorizing owner, training examples,
independent evaluation set, policy version, and deployment history.
Separate evaluation by customer or time period where near-duplicate
examples could inflate success rates. Compare wrong approvals and
wrong refusals separately. Require explicit review for actions with
material consequences.

Roll out to a small share of eligible reads. Sample decisions against
the reference process. Disable on an invariant violation or a sustained
rise in disagreement. Keep the prior version for permitted historical
replay. A schema change can invalidate a procedure without changing its
public contract. Reverify before returning it to service.

## 10. Developer interface

### 10.1 Local development and deployment

The proposed configuration below describes a later deployment with
peer tasks enabled. The single-node release rejects unsupported policy
settings. Never silently downgrade a requested durability or isolation
class.

```toml
[agent]
name = "acme/finance/billing"
region = "eu-central-1"
durability = "replicated"
isolation = "dedicated"
retention_days = 90

[models.planner]
credential = "secret:billing_model"
max_output_tokens = 2048

[egress]
allowed_operations = ["provider.generate"]
approval_on_external_write = true

[peers.support]
identity = "acme/support"
operations = ["overdue"]
can_delegate = false
```

| Proposed command | Expected behavior |
| --- | --- |
| `walnut dev` | Run local workers with scripted gateway outcomes and the selected policy |
| `walnut push local.db acme/demo` | Validate a sanitized snapshot and create an inactive workspace |
| `walnut pull acme/demo -o debug.db` | Publish an independently readable file after checking its content |
| `walnut fork acme/demo acme/test` | Create an independent identity from a pinned committed revision |
| `walnut tail acme/demo --trace ID` | Show state transitions and timings within the caller's access scope |

Follow the [transfer contract](walnut-cloud-v1.md#workspace-transfer).
Report excluded credentials, invalidated bindings, unsupported settings,
and required attachments before publication. Test the exported file
with ordinary SQLite and the local client. Compare file hashes, sparse
row identities, schema, user tables, skills, history, and undo behavior.
Use full snapshots first. An incremental transfer needs an agreed base
digest and must verify the reconstructed image before activation.

### 10.2 Public service contract

Use an opaque workspace ID in a single path segment. Keep hierarchical
names in the directory. Requests that create work include a client request
ID and a digest over the canonical inputs. Repetition with different
inputs returns a conflict. Apply the same rule to retries after timeout.

| Proposed endpoint | Contract |
| --- | --- |
| `POST /v1/agents/{id}/turns` | Accept a turn and return its ID, status location, and optional stream |
| `GET /v1/agents/{id}/turns/{turn}` | Return committed progress, terminal outcome, and revision |
| `POST /v1/agents/{id}/turns/{turn}/cancel` | Record cancellation or report the result that already won |
| `POST /v1/agents/{id}/operations/{name}` | Invoke a versioned operation with explicit fallback permission |
| `POST /v1/agents/{id}/query` | Run an authorized bounded read with a requested revision in the body |
| `POST /v1/agents/{id}/webhooks/{hook}` | Authenticate the source and persist a deduplicated event |
| `POST /v1/approvals/{id}/decisions` | Resolve an action after checking the reviewer and decision proof |
| `POST /v1/agents/{id}/fork` | Pin a source revision and create a distinct inactive identity |

Keep sensitive queries and decision proofs out of request paths. Prefer
named views for delegated reads. Reserve general SQL for callers with
workspace inspection rights. Enforce access checks on tables, functions,
and attachments. Limit both execution and result serialization. A
read-only connection by itself does not define the caller's data scope.

For asynchronous requests, return acceptance after the durable admission
commit. Return a stable reason for busy, stale version, budget exhausted,
review required, and unknown outcome. Tell clients whether they can retry
the same request, wait for an existing result, or must obtain a new grant.

### 10.3 Observability and repair

Propagate a trace ID across workers, gateway calls, and peer tasks.
Record the workspace revision, step, queue delay, execution time, bytes
read and written, fuel, provider usage, and settlement status. Avoid raw
prompts, credentials, and customer identifiers in metric labels. Keep
high-cardinality identifiers in access-controlled traces.

Give operators a view of overdue alarms, stuck deliveries, unresolved
charges, and failed imports. Show the last confirmed state and permitted
next actions. A repair can resend a notification or query the provider
without resubmitting the underlying action. Require a distinct audited
decision for a new attempt after an unknown outcome.

## 11. Verification

### 11.1 Invariants and counterexamples

Extend the [existing formal work](../formal/README.md) alongside the
implementation. Specify the failure assumptions, state bounds, and
fairness conditions of each check. A bounded model check covers the
explored states. A simulation checks the implementation under the faults
it injects. Keep both results separate from benchmark claims.

| Invariant | Failure sequence to reproduce |
| --- | --- |
| One committed owner | Pause the writer, install a new epoch, commit a write, resume the old writer |
| Dispatch follows commit | Crash after local staging and before the replicated decision |
| One accepted result per step | Deliver the same reply before and after cancellation and restart |
| Alarm remains discoverable | Lose the last index update for a closed workspace and send no user traffic |
| Branch effects stay isolated | Let a losing candidate queue a delivery and a winning one change a file |
| Reader pins protect data | Compact a segment during a slow read and interrupt publication |
| Reservations balance | Race child cancellation with late usage and duplicate settlement |
| Transfer strips authority | Import a snapshot with pending work, stale host grants, and native cache records |
| Procedure preserves policy | Revoke access after compilation and repeat a cached request |

Use [the outbox model](../formal/Outbox.tla) and
[effect replay model](../formal/WasmReplay.tla) as starting points.
Model ownership and replicated publication together where they depend
on the same log order. Model budget conservation separately using small
integer amounts and repeated operation IDs. For liveness properties,
state when the network recovers and which tasks eventually run.

### 11.2 Repeatable failure testing

Inject clocks, request delivery, crash points, and storage faults at
the boundaries in section 2. A seed chooses the event order. Save the
seed, initial database digest, build identifier, and actual event log.
Replay the log directly when a code change alters random choices. Reduce
failing traces by removing events while the same invariant still fails.

Keep a slow reference implementation with full file copies, serial
execution, and a simple budget ledger. Compare the optimized and
reference states after each committed operation. Normalize only known
incidental values such as temporary paths. Compare user-visible data,
logical history, external attempts, and unresolved state.

Run process-kill tests against actual SQLite files as well. A simulated
disk cannot establish how the deployed filesystem behaves on a power
failure. Test checkpoint, disk-full, interrupted backup, and recovery
paths on representative storage. Keep scripted cases in the
[smoke suite](../smoke/run.py). Use a separate harness for process and
cluster faults.

## 12. Capacity and cost

### 12.1 Estimate demand from work

Use a host with 64 cores and 256 gibibytes (GiB) of memory. The
following arithmetic describes hypothetical workloads. It gives no
measured capacity for Walnut.

| Assumption | Consequence |
| --- | --- |
| 100,000 model waits averaging 15 seconds at steady state | About 6,667 new waits and completions per second each |
| 4 kibibytes (KiB) of application state per stream | About 391 mebibytes (MiB) before socket, encryption, response, and queue buffers |
| 64 KiB of buffered response per stream | About 6.1 GiB of additional gateway memory |
| Two durable workspace commits per completed wait | About 13,333 commits per second before tool calls or gateway writes |
| 32 KiB of changed pages per commit | About 417 MiB per second before replication, indexes, or compaction |
| 100,000 local calls per second on 64 cores at 70% utilization | About 448 microseconds of processor time per call across all worker stages |

The last row is a separate workload. Do not add independent peak
capacities. Measure how completion bursts, timers, compilation, and
background maintenance compete. Reserve resources for recovery while
the system is busy. Compare average demand with the peak after a
provider reconnect releases many results at once.

For a race with 100 candidates sharing a 50 MiB base, full copies write
about 4.9 GiB before execution. If each candidate dirties 1 MiB, an
ideal shared base plus private pages holds about 150 MiB before indexes,
journals, and metadata. Repeat at higher write fractions to find where
sharing stops paying for its complexity.

### 12.2 Latency experiments

Retain the original ambitious numbers as experiment targets with
explicit boundaries. Publish both median and 99th percentile results.
A local operation and a remote durable workflow have different critical
paths.

| Hypothesis | Start and stop | Costs to report separately |
| --- | --- | --- |
| 50–200 microseconds to restore Python | Available slot to first guest instruction after initialization | Slot wait, first import, first page faults, full script, reset |
| Under 50 microseconds to allocate a branch | Pinned local base to usable private overlay | Durable registration, first write, verification, cleanup |
| Under 0.5 milliseconds for a warm local procedure | Admitted request to validated result in memory | Queue, authentication, durable recording, network |
| 100,000 simultaneous waiting turns | Sustained load with stable queues and bounded memory | Gateway and worker memory, failures, stream lag, recovery |

For a durable cross-host task, measure sender commit, relay queue,
network, recipient commit, execution, reply commit, and return delivery.
Use an end-to-end trace for percentiles. Do not add stage percentiles
or compare an in-memory procedure with a replicated write. Report
offered load, accepted load, completed load, timeouts, and queue age.
Count rejected and abandoned work in the published results.

### 12.3 Unit economics

Compute cost per accepted result over the same observation period.
Include processor time, memory, stored versions, data transfer, object
requests, provider charges, verification, and idle capacity. Include
failed candidates and unsuccessful retries in the numerator. Count
a verified user outcome once in the denominator.

For a learned procedure, divide the one-time discovery and verification
cost by savings per eligible call. If discovery costs 12 dollars and
each accepted call saves 2 cents after fallback and monitoring, the
break-even point is 600 calls. If the policy changes every 100 calls,
a simpler editable query may have a better return. Use observed demand
and revalidation frequency before promoting a procedure automatically.

### 12.4 Decisions after measurement

| Candidate | Evidence needed before adoption | First experiment |
| --- | --- | --- |
| Replicated storage | Backup recovery misses a stated customer requirement | Restore under load, then compare with a replicated prototype during a partition |
| Shared pages | Copying workspaces dominates branch time or storage cost | Compare full backups and shared pages on small and large workspaces with different write rates |
| Interpreter snapshots | Python startup dominates end-to-end tool latency | Compare fresh, warm, and restored instances. Check memory, globals, tables, handles, and host state between tenants |
| Dedicated message transport | Transport dominates the cost of accepted peer tasks | Compare the same task and durability policy over both transports |
| Compiled procedures | Repeated computation dominates an already verified workflow | Compare editable SQL or Python with compiled execution on the same unseen inputs |

Use the same workload and failure assumptions for each comparison.
Report hardware, concurrency, cache state, sample size, median and 99th
percentile latency, memory, and cost per accepted result. Separate gateway
and worker costs. Include storage, retries, and idle capacity.

## 13. Order of work

1. Complete the [single-node demonstration](walnut-cloud-v1.md#first-demonstration)
   and the restart, transfer, and capacity checks.
2. Add durable approvals and scheduled work. Show that a missed event
   recovers without user intervention.
3. Demonstrate the Billing example with two isolated workspaces. Test a
   denied data request, a duplicate reply, and a cancelled delegation.
4. Evaluate a learned read-only procedure on unseen cases. Publish the
   disagreements and cost alongside the successful cases.
5. Select the next infrastructure experiment from measured limits.

For each new distributed protocol, state its invariants and failure
assumptions. Extend the [formal models](../formal/README.md) and run
repeatable failure tests against the implementation. Keep the smallest
design that meets the measured need.
