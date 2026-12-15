# Walnut remediation checks

Reviewed on 2026-12-15. The baseline was the working tree on top of
`498e50f`. See the [second review](codebase-review.md) and
[previous runtime checks](current-runtime-checks.md).

## Workspace compatibility

The [store](../src/store.rs) upgrades older layouts to version 14 in one
transaction. Version 13 added the outbox and effect journal checks from the
[state machine fixes](state-machines.md). Version 14 completes the list of
prior hashes. See the [independent check](#independent-check-on-2026-12-15).
The upgrade checks column names, replaces the two replay views, and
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

## Independent check on 2026-12-15

A second session ran the checks again. It started on `d2e6f5f` and ended on
the tree with the two fixes below. It used `cargo build --release --locked`
in a private directory. It used new workspaces, disposable copies, and a
local provider with scripted replies. No Walnut executable opened the local
workspace. The backup API made each copy from a read-only connection, and
the session deleted each copy after the check.

### Results that agree with the record above

- Workspace upgrade. A fresh workspace is at the current version with both
  constraint checks. A workspace at version 99 is rejected with a clear
  message, and its rows do not change. The builds of `v0.1.0`, `v0.2.0`,
  and `498e50f` created workspaces at version 1, 9, and 9. Each
  held one pending `outbox` row, a user row and an `end` row in the
  journal, one edited skill, and no `_recall` table. The upgrade kept each
  row. It rebuilt and backfilled `_recall`, kept the edit, and replaced the
  old views.
- Local data. A copy of the local workspace (version 10, 2,426 journal
  rows) reached the current version. A digest of each table shows a change
  in `skills` and in `soul` only. The upgrade replaced four shipped skill
  bodies and the default soul. It rebuilt `outbox` and `_wasm_effects` with
  the checks. A second run changed nothing.
- Budget phases. A scripted reply used 110 tokens, and a review used 10.
  At a limit of 109 without review, the answer survived, and the journal
  holds a `budget.overrun` event. At 110 with review, the task stopped with
  "budget exhausted before required review; unverified draft in journal
  turn 2", and the draft was in the journal. At 119 the reviewed answer
  survived with an overrun event. At 120 it survived with no event.
- Compilation. A Rust compilation without approval failed with "host Rust
  compilation requires command approval". With `--yolo` and `wasm_rustc=0`,
  it failed with "Rust compilation requires wasm_rustc and a standalone
  request". With `wasm_rustc=1`, a false `rustc` that did not return
  stopped after 30.0 seconds with "rustc timed out after 30 seconds". No
  process remained.
- Cost limit. `max_cents` at the largest 64-bit value gave "max_cents
  exceeds the representable token budget". One cent at 100 cents per
  million tokens gave a limit of 10,000 tokens.
- Blob cleanup. `walnut fs gc` kept each blob that an entry or an undo row
  needs. Two undo operations restored both contents of a rewritten file.
  An owner statement then removed the undo rows. `walnut fs gc` removed the
  two blobs that no row needed.
- Formal checks. The eight TLA+ models and the four Lean files pass. The
  tool archive matched the recorded SHA-256.
- Offline suites. [wasm_os.py](../benchmark/wasm_os.py),
  [longitudinal.py](../benchmark/longitudinal.py), and
  [ranking.py](../benchmark/ranking.py) exit with code 0. The replay
  matched, and the race selected a winner. Parity held on 6 of 6 reuses.
  Learning published three skills and rejected one proposal. Discovery
  offered all ten named cases at each catalog size. With 90 distractors it
  offered 8 of 10 natural requests.

### Defects found and fixed

- The [prior hashes](../sql/previous-defaults.json) were not complete. The
  list held 8 entries. It covered both releases and `498e50f`. It missed 16
  bodies from six development commits from 2026-12-12 to 2026-12-14:
  `fc47fb4`, `27eab16`, `d3f0fa1`, `b8cb802`, `e4962db`, and `9e944fc`. In
  a workspace with the shipped defaults of these commits, the upgrade left
  12, 2, 1, 1, 1, and 1 old bodies in place. The list now holds one entry
  for each old body of a skill that still exists. The same workspaces then
  kept no old body. To repeat the check, compare each commit of
  `sql/seeds.json` with the list.
- [Version 14](../src/store.rs) applies the complete list to a workspace at
  version 13. The binary that was installed on this machine still wrote
  version 13. In a check, it left 12 old bodies in such a workspace. The
  final binary then replaced all 12 on the next open.
- An isolated task lost its draft. An isolated task runs in a branch. When
  the budget was exhausted before a required review, the task stopped with
  the message above, but Walnut discarded the branch with the draft. The
  main journal held no draft. The [task worker](../src/team.rs) now copies
  the newest final reply of the turn into the main journal before it
  discards the branch. `walnut log` shows the draft. A stop during tool
  work copies nothing, because the newest reply is a tool call.

### Not repeated

These checks got a read of the code only: the approval prompt for local
delegation, the Git operation in Bubblewrap, job retries and suspension,
the task merge and cancel paths, redirect resolution, artifact export, and
the history preview sizes.

### Decisions

- The deadline keeps its hard stop in every phase. The token budget keeps
  a finished answer, because the tokens are spent. A deadline is
  different. The `ready` function in [lifecycle.rs](../src/team/lifecycle.rs)
  cancels each task at its deadline, even when a lease is live. If the
  check accepted
  a finished answer, the result would depend on which of the two ran
  first. The task fails with "deadline reached", and the draft stays in
  the journal.
- The upgrade keeps a retired skill row. No release ships `lua` or
  `cpython`. Only development builds from 2026-12-12 to 2026-12-14 wrote
  these rows, and the local workspace has no such row. A removal in the
  upgrade would be a new path that deletes data, and
  [AGENTS.md](../AGENTS.md) says "Preserve existing data". An owner can
  remove the row with `walnut sql`.

### Checks on the installed binary

The last build came from the repository with the two fixes above. It is
the installed binary, and it writes version 14.

- Deadline. The deadline was two seconds, and the scripted reply came
  after three seconds. The task failed with "deadline reached" in four
  cases: with and without a review, and with and without isolation. The
  journal held the draft in each case, and `walnut log` showed it. Each
  isolated branch was discarded, and its file was gone.
- Upgrade. A fresh workspace is at version 14, and version 99 is
  rejected. A copy of the local workspace moved from version 10 to
  version 14. Only `skills` and `soul` changed, and a second run changed
  nothing.
- Offline suites. The three suites exit with code 0. Their results are
  equal to the results above, apart from the times.
