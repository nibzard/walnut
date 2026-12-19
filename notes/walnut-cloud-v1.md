# Walnut Cloud on one node

Proposed implementation spec · 2026-12-17

Walnut Cloud gives each agent a durable SQLite workspace. A turn can wait
for a model without keeping a worker alive. After a restart, Walnut continues
from the last committed step. You can take the workspace back to your laptop.

The [cloud vision](walnut-cloud-spec.md) describes possible later work.
Use this document for the first implementation. Commands and table names
below are proposals.

## First demonstration

1. Push a workspace with a table, a skill, and a file.
2. Submit a turn that asks a model to update the table and return the result.
3. Stop the worker while the gateway waits for the model.
4. Let the gateway save the reply. Restart the worker.
5. Kill the worker immediately after it commits the update. Restart it again.
6. Pull the workspace. Check the update, the file, and the turn history with SQLite.

The test passes if the table changes once, the recorded reply survives,
and recovery makes no duplicate model request. Run it with a scripted
provider that counts requests independently of Walnut.

## Scope and ownership

Run one daemon per data directory on one trusted host. Hold an exclusive
operating system lock for the daemon lifetime. Use one ordinary SQLite file
per agent on local disk. Keep full commit synchronization enabled. Use
SQLite backups for recovery from disk loss. Document the last successful
backup time. Only process restarts with intact storage are covered by the
turn recovery guarantee.

Serialize writes per agent. Allow one unfinished turn across all sessions
of that agent. A second submission returns `busy` with the active turn ID.
Look up duplicate submissions first. Reads can use committed snapshots.
Only the daemon opens live workspaces for writes.

Start with model requests and local SQL tools. Preserve the existing
permission checks. Reject unsupported tools before execution. Keep
schedules, peer delivery, external tools, and webhooks disabled in this
release. Leave the local command-line behavior unchanged.

## Durable turn contract

Reuse [the workspace schema](../sql/schema.sql) for history, usage, undo,
and tool results. The existing `_wasm_effects` key identifies an effect
within a tool call. It does not identify the next step of a model turn.

Add two runtime-owned tables. Deny direct writes from agent SQL.

| Table | Required fields and constraints |
| --- | --- |
| `_cloud_turns` | Turn ID linked to the user log entry, unique client request ID per workspace, input digest, session, state, step number, continuation version, deadline, terminal result or error |
| `_cloud_calls` | Unique pair of turn and step, globally unique dispatch ID, immutable request and digest, model and credential handle, status, complete reply and usage or failure reason |

The continuation identifies the next operation and its committed inputs.
For a tool batch, save the ordered calls and the next call index. Pin the
continuation format version at submission. An incompatible worker leaves
the turn suspended with an explicit version error. Never reinterpret an
old step with a new prompt or different tool arguments.

Each row below describes one workspace transaction. Check the expected
turn state and step in the same transaction. A stale event has no effect.

| Event | Commit | Next state |
| --- | --- | --- |
| Submit | Append the user message and create the turn | `ready` |
| Prepare model call | Save the exact request and dispatch ID, then advance the step | `waiting` |
| Receive complete reply | Match the dispatch ID, record reply, usage, and assistant log entry once | `tools` or `done` |
| Run one local tool | Commit the SQLite change, undo entry, tool result, and next index together | `tools` or `ready` |
| Receive a definitive failure | Save the error and close the call | `failed` |
| Lose proof of the provider outcome | Preserve the dispatch ID and reason | `unknown` |
| Cancel or reach deadline | Close the turn and record the reason | `cancelled` or `expired` |

A repeated client request ID returns the existing turn if the digest
matches. Reject a different digest. Terminal states never reopen. A user
can start a new turn after an unknown outcome and must be warned that the
previous request may have incurred a charge.

## Gateway and recovery

Keep network calls outside workspace transactions. After committing
`waiting`, release the database handle, interpreter, and worker slot.
The gateway owns the stream. It keeps a separate durable SQLite ledger
keyed by dispatch ID. Bind each entry to the workspace and request digest.
Reject reuse with different inputs.

1. Accept a dispatch and persist `queued` before acknowledging it.
2. Claim it once by committing `sending` before contacting the provider.
3. Store the complete reply or definitive failure before notifying the daemon.
4. Retain the result until the daemon acknowledges its workspace commit.
   Keep a deduplication record for the life of the workspace identity.

On startup, scan workspaces for unfinished turns. Repeat this scan
periodically so a lost notification cannot strand a turn. Resume `ready`
and `tools` from their saved inputs. For `waiting`, look up the same
dispatch ID in the gateway ledger.

| Gateway evidence | Recovery action |
| --- | --- |
| No entry in an intact ledger | Submit the saved request with the same ID |
| Queued or actively sending | Let the gateway finish |
| Stored result | Apply it once and acknowledge it |
| Gateway restarted during sending | Mark the outcome unknown unless the provider can return the original result |
| Ledger unavailable | Wait for recovery. Never infer absence from a timeout |

If the ledger is lost or restored from backup, quarantine outstanding
calls for reconciliation. Never automatically resend an uncertain request.
An interrupted stream is provisional. Only a complete stored reply can
trigger a tool. A disconnected client can fetch the committed result by
turn ID.

Cancellation and completion compete for the same state transition.
The first commit wins.
On cancellation or expiry, persist a stop request with the turn.
Retry it until the gateway acknowledges it. The gateway records the stop
even if it arrives before the dispatch and skips any queued send.
Record late usage in the ledger without running tools or
reopening the turn. Cancellation preserves earlier committed changes.

## Workspace transfer

Use the [SQLite backup helper](../src/workspace.rs) as the starting point.
Take a consistent snapshot before inspecting it. Reject transfers with
unfinished work or unresolved deliveries. Never copy a live main file
alone. Keep all file bytes in `fs_blobs.data`, including large files.

| Proposed command | Result |
| --- | --- |
| `walnut push local.db acme/demo` | Create a new inactive agent from a validated local snapshot |
| `walnut pull acme/demo -o debug.db` | Write a standalone SQLite file for local inspection and new work |
| `walnut fork acme/demo acme/test` | Copy the snapshot to a new inactive agent with an independent identity |

Reject existing destinations. Prepare a temporary copy, validate schema
compatibility and integrity, then publish atomically. Preserve the source
on every failure. Verify user tables, skills, history, file sizes, and
content hashes after transfer.

Before any runtime loads a transferred workspace, discard native code
from the imported `_wasm_artifacts` cache. Do this on a staging copy
without running user functions. Recompile validated WebAssembly in a
trusted service. Test that a matching host key cannot bypass this rule.
See the [module cache design](walnut-cloud-spec.md#62-separate-portable-modules-from-trusted-native-caches).

Before upload, process credentials locally. Move supported named secrets
to the gateway vault through a separate authenticated operation. Require
explicit selection and scope for each binding. Remove `_secrets` values
and `_mcp_oauth` credentials from the transfer copy. Reject unsupported
server settings with embedded credentials, including headers and
environment variables. Rebuild a fresh database before transfer so
deleted records cannot travel in unused pages. Preserve row identities
used by history and undo. Test the final bytes with sentinel credentials.
Arbitrary user content and logs can still contain sensitive data.

Never inherit live leases, host directory permissions, peer paths,
gateway bindings, or delivery authority. Archive completed cloud history
without importing dispatch rights. Disable imported schedules and require
explicit activation with fresh permissions. A pull must be safe to open
with the local command-line client even when the daemon is absent. Reject a transfer if
the destination cannot represent these restrictions.

## Build order and release checks

Use the [smoke runner](../smoke/run.py) with scripted replies and database
assertions. Add a process harness for restart tests. Inject a controllable
clock, gateway, and crash points from the first milestone. Record the
event sequence so a failed run can be repeated.

| Milestone | Required evidence |
| --- | --- |
| 1. Headless worker | Run the demonstration with a fake gateway. Stop before and after each workspace commit. Verify one user entry, one tool result, and one update. Test duplicate submissions, concurrent sessions, and incompatible versions. |
| 2. Gateway | Kill the gateway before send, during streaming, and after saving the reply. Drop notifications and acknowledgments. Check provider request counts, unknown outcomes, cancellation races, and late replies. |
| 3. Portability | Round-trip a workspace with uncheckpointed writes, sparse row IDs, and a file larger than 64 KiB. Check the file with local Walnut and SQLite. Verify credential removal, fork independence, and rejection of unsafe imports. |
| 4. Capacity | Measure worker and gateway memory separately with 1, 100, and 1,000 waiting turns. Report open handles, active worker slots, restart scan time, backup time, and median and 99th percentile resume latency. |

Run the existing smoke suite at each milestone. Waiting turns must retain
no worker slots or per-turn database handles. Publish the hardware,
workload, and results before setting latency or density targets.

## Decisions after measurement

- Does restart scanning dominate recovery time? Measure before adding a persistent index.
- Does copying a workspace dominate fork time or storage cost? Measure before replacing SQLite storage.
- Does Python startup dominate active turn time? Measure before changing the interpreter.
- Which workloads need concurrent turns in one workspace? Define conflict rules before allowing them.

Defer multi-node replication, custom storage, interpreter snapshots,
agent federation, and automatic protocol compilation. Each needs its own
failure model and benchmark.
