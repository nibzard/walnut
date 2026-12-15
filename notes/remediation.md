# Walnut remediation checks

Reviewed on 2026-12-15. The baseline was the working tree on top of
`498e50f`. See the [second review](codebase-review.md) and
[previous runtime checks](current-runtime-checks.md).

## Workspace compatibility

The [store](../src/store.rs) upgrades older layouts to version 13 in one
transaction. Version 13 adds the outbox and effect journal checks from the
[state machine fixes](state-machines.md). It checks column names, replaces the two replay views, and
backfills missing recall data. [Prior hashes](../sql/previous-defaults.json)
identify shipped text by skill, section, and content. Keep that list current
when changing shipped defaults. Each change also needs a version increase.

I built the tagged sources and used each executable to create a workspace.
I also checked the old checkout, the reset build and a private copy of the
local workspace. I used separate disposable copies for changes to defaults.

| Source | Starting version | Reopen and integrity check |
| --- | ---: | --- |
| `v0.1.0` | 1 | Passed |
| `v0.2.0` | 9 | Passed |
| Local workspace copy | 10 | Passed |
| `498e50f` | 11 | Passed |
| Reset build | 1 | Passed |

All five layouts picked up the current defaults. An edited Python skill
and custom soul survived in each case. The copy retained 2,426 journal
rows. A forced view conflict rolled back the earlier view drop and left
the version unchanged. The new build rejected a future version.
Released schedules already had the failure columns.

## Permissions and tasks

I used a loopback provider with scripted answers and disposable directories.
An interactive request for [local delegation](../src/tools.rs) prompted
once. Five direct researchers read the same new file and returned its text.
A request without access created no assignments. A separate Git grant
returned status, history, and a file diff from a temporary checkout. The optional Git operation
uses Bubblewrap and a read-only mount. It hides repository configuration.
The regular read grant keeps the existing hidden file restrictions.

A scripted model response used 110 tokens. A review used 10 more.
At a limit of 109, the completed answer survived with review disabled.
At 110 with review enabled, Walnut reported the missing review.
At 119 and 120 the reviewed answer survived. See
[task transitions](../src/team/lifecycle.rs). A cost limit near the integer
maximum produced a validation error before assignment creation.

The [isolated task worker](../src/team.rs) previously ignored its own
execution failures. Three failed runs now advance the count to one, two,
and three. A fourth attempt does no work. A successful merge records one
end event and counts child usage in the parent total. Replacing the lease
owner during execution prevented a merge and left the attempt count unchanged.
Cancelling the task prevented a merge and closed its turn once.

A [Rust compiler](../src/wasm/compile.rs) request failed with read permission
alone. An authorized compilation produced a WebAssembly module. I suspended
the compiler during another request. A concurrent SQLite write committed.
Walnut stopped the process after 30 seconds. Local commands use the same
child wait function. The [server client](../src/mcp.rs) handles a persistent
process and a detached browser. The [Python daemon](../src/wasm/cpython.rs)
starts separately and checks readiness. Their lifetimes differ from a compiler run.

## Recovery and results

- A [job](../src/schedule.rs) failed once and then succeeded. It retained one
  failed attempt and cleared its error. Two concurrent ticks issued one
  model call for a single job. Three failures produced three history rows
  and one terminal journal entry. A disabled team agent produced retry
  delays of 30 and 120 seconds. Advancing the retry clock reproduced suspension
  on failure three. A further tick skipped it. Manual retry succeeded.
  Registration rejected the maximum signed 64-bit interval.
- [Replay](../src/replay.rs) accepted both literal truncation phrases in a
  result. Setting the limit to one row rejected a two-row replay.
  The [sandbox](../src/sandbox.rs) checks the limit at the truncation point.
- [Discovery](../src/chat/recall.rs) ranked `invoice-total` first with five
  competing names. The [ranking benchmark](../benchmark/ranking.py) now
  shares the [term rules](../sql/terms.txt). The matched ranking offered
  all ten named cases before and after the change with five distractors.
  The final release also passed ten named cases at each of the four default
  catalog sizes. With 90 distractors it offered eight of ten natural requests.
- [Redirect resolution](../src/sources.rs) preserved path-like queries for
  absolute paths, relative paths, query-only references, and a new authority.
  A fragment-only redirect retained the old query. These checks used the
  resolver directly without sending network requests.
- [Artifact export](../src/artifact.rs) preserved the original bytes and
  rejected an existing destination without changing it. Limiting file size
  to 64 KiB forced a write failure. No destination remained. Retrying
  without the limit produced an exact copy.
- [Storage cleanup](../src/wasm/cli.rs) retained both historical contents
  after a rewrite and deletion. Two undo operations restored both versions.
  Cleanup reclaimed an unreferenced blob. History can still grow with edits.
- [Review](../src/decisions.rs) already includes the full draft hash in its
  input. Internal review identifiers also include the model and request digest
  to distinguish changed requests within one turn. The reviewer still sees
  excerpts of long drafts. Attachment imports remain separate from reply
  artifacts as described in the [command review](cli-review.md).

## Timing and history size

The original review lasted 19,657 seconds. The longest interval between
journal events ended at an approval and lasted 19,146.8 seconds. These
intervals include other work. The old journal cannot separate prompt time.
The [terminal](../src/terminal.rs) now measures interactive pauses separately.
Tool times include any wait inside the call. Worker times can overlap.

I replayed [history selection](../sql/history.sql) locally at each recorded
model boundary. I varied only the preview rule. The six most recent results
stay intact. Older outputs over 2,000 characters include the beginning, end,
and a reference to the recorded result. The stored result stays unchanged.

| Serialized history | Full active results, bytes | With previews, bytes |
| --- | ---: | ---: |
| Parent, 28 calls | 2,112,782 | 1,532,150 |
| Children, 54 calls | 1,632,512 | 1,307,571 |

A separate run read nine files of 4,000 characters each. All nine recorded
outputs retained 4,000 characters. The final request showed three previews.
The offline finance benchmark passed in solo, natural, and team modes.
The team completed three assignments. The release build used the locked
dependency versions.

This measures serialized history with local formatting functions. It excludes
other request fields, routing and reviews. It cannot establish live token
savings, quality, latency, or cache behavior.

## Formal checks and open questions

The eight regular [TLA+ model checks](../formal/README.md) passed.
Lean checked all four files, including the updated
[grant definition](../formal/lean/Grants.lean). The scheduler model covers
bounded ordinary attempts and disabled schedules. It does not model elapsed
backoff time or the repository sandbox.

How often does a live model request the local grant before delegation?
How often does it need the omitted part of a preview? Measure these on
fresh tasks before changing the preview size or claiming cost savings.
