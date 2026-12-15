# Improvement results

Research date: 2026-12-15. Follow the [implementation plan](improvement-plan.md).
The working tree includes earlier changes after `f9dcc1a`. Run names below
refer to local folders under `benchmark/.runs/`. They contain raw output.
The repository keeps the procedures and aggregate results.

## Repeated baseline

The [runner](../benchmark/agents.py) ran 36 trials in
`agents-20261215-221906-5c0dacd6`. The baseline binary digest was
`510d50d2859e89b7d87923391c585897702bbd527588377b5deaacfc1c427a1f`.
All trials returned answers. The scorer missed a literal period in one
correct description of path validation. The updated pattern accepts it.
[Reference calculations](../benchmark/reference.py) gave 47 expenses,
1,019,515 cents, and 388,095 cents for OPS. The other ledger had eight
entries, 27,567 cents, and 11,752 for Birch. Parcel prices were 320 and
850 cents. The retention date was 2026-04-25 without a hold.

The table gives medians of three trials. Costs are in US dollars. Walnut
estimates cost. Pi reports it. Each metric has its own median.

| Task | Walnut calls | Seconds | Input | Output | Cost | Pi calls | Seconds | Input | Output | Cost |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Expenses | 6 | 10.3 | 6447 | 429 | 0.0174 | 5 | 8.7 | 8734 | 432 | 0.0105 |
| Files | 10 | 15.2 | 30046 | 675 | 0.0389 | 7 | 11.4 | 35890 | 581 | 0.0329 |
| Ledger | 6 | 7.6 | 6105 | 327 | 0.0157 | 5 | 7.3 | 7354 | 331 | 0.0083 |
| Parcel | 7 | 8.5 | 8166 | 297 | 0.0190 | 3 | 5.5 | 4133 | 255 | 0.0067 |
| Research | 7 | 11.8 | 12704 | 380 | 0.0248 | 4 | 6.0 | 8765 | 243 | 0.0108 |
| Retention | 7 | 8.9 | 8804 | 349 | 0.0216 | 3 | 5.9 | 4270 | 275 | 0.0070 |

## Recovery and branch merges

The [recovery procedure](../benchmark/recovery.py) passed on the first
release build with lease changes and on a static Linux build. It checks
folder selection, a symlink alias, live contention, a killed process,
the wrong folder, a missing grant, and legacy metadata. The
[lease model](../formal/Runtime.tla) explored 59 distinct states with
heartbeats and 241 with stalls. Both checks passed. The negative control
still violated `NoWaste`. The model abstracts the process identity check.

A disposable [branch](../src/wasm/branch.rs) with a text and blob key
merged disjoint updates, an insertion, a deletion, and a new table.
A key change passed the race command. Concurrent changes to the same key
and a late unique constraint failure left main unchanged. A nonbinary
collation identified the unsupported table. These checks used
`target/plan-recovery`. Repeat them on the packaged binary.

## Evidence and history

[Review replay](../benchmark/review.py) used the first 20 drafts from the
two original comparison folders and the new baseline, in that order.
Run with `--live` for paid calls. Each draft had a changed copy.
At 0.85, the old payload flagged 3 of 20 originals and 8 of 20 changed
copies. The [larger payload](../benchmark/review.sql) flagged 5 and 9.
Input rose from 49,982 to 112,258 tokens. Keep the existing payload.
The sample includes both numerical and symbol changes. It measures
sensitivity to those changes, not all factual errors.

[History replay](../benchmark/history.py) used 20 scripted requests per
rule with `--live`. Both runs returned FOX-101. The provider reported zero
cached tokens for both. Excerpts used 123,984 input tokens, 19.83 seconds,
and an estimated 0.3110 dollars. Full results used 200,254 input tokens,
18.98 seconds, and 0.5017 dollars. Keep excerpts. This single comparison
cannot establish cache behavior for a real turn.

## Open checks

The [release checklist](../benchmark/README.md#checks-before-a-release)
tracks candidate qualification. Do not infer a packaged result from a
development build. The retention prompt did not specify the local files.
Inspect retrieval choices separately from clock and cache changes.

## Results after the session stopped

The implementation session stopped on a usage limit at 21:37 UTC. Its
background checks ran to the end and wrote files under `/tmp`. A second
session read those files and the run folders on 2026-12-15. It called
no model. Each cell has three trials on development builds. The baseline
of each pair is the build of the previous step. Calls and cost are
medians. The cost of Walnut is an estimate in US dollars at the runner
prices.

| Change | Evidence | Task | Calls before and after | Cost before and after | Paired cost difference |
| --- | --- | --- | --- | --- | --- |
| Item 2, instructions before the history | `agents-20261215-222734-efab7c3a` | Six tasks, 18 pairs | 155 and 157 in total | 0.4645 and 0.4621 in total | −0.0024 in total |
| Item 6, eight skill slots | `agents-20261215-223045-f6df44a4` | Files | 10 and 9 | 0.0345 and 0.0344 | −0.0013, −0.0021, +0.0174 |
| Item 4, `request()` hint | `agents-20261215-223307-a67c9924` | Files | 9 and 8 | 0.0277 and 0.0267 | −0.0032, −0.0049, +0.0187 |
| Item 5, search guidance | `agents-20261215-223335-4f92a4c9` | Research | 7 and 6 | 0.0212 and 0.0194 | +0.0016, −0.0031, −0.0031 |
| Item 5, search guidance | `agents-20261215-223335-4f92a4c9` | Files | 9 and 9 | 0.0299 and 0.0301 | −0.0029, +0.0015, −0.0217 |
| Item 14, `report` skill | `/tmp/plan-report.log` | Ledger | 16 and 11 | Not recorded | Not recorded |
| Item 14, `report` skill | `/tmp/plan-report.log` | Expenses | 9 and 11 | Not recorded | Not recorded |

No cost difference of items 2, 4, 5 and 6 is larger than the spread of
its three pairs.

- Item 2. The cached share of the input rose from 29.6 to 40.1 percent.
  The input rose from 258,254 to 298,550 tokens, because the candidate
  made more calls on the larger tasks. Expenses cost more in three pairs
  of three, by 0.0002 to 0.0005 dollars. Parcel cost less in three pairs
  of three. The other three tasks changed in both directions. The rule
  of the item is to keep the change only if the cost falls. The total
  fell by 0.5 percent. The decision to keep or revert is open.
- Item 6. Luna selected `local_files` in three of three trials with
  eight slots. It selected `artifacts` in three of three trials with
  five slots. No trial with eight slots read a skill body. The baseline
  read one in two of three trials.
- Item 4. No trial of the six met a `request()` failure. The live check
  did not exercise the new hint. The scripted check shows the hint after
  both mistakes. The hint follows the message of the exception with one
  space and no period.
- Item 5. The first search of each research trial still used the guessed
  name `O_NOFOLLOW`. It found nothing in three of three candidate trials
  and in three of three baseline trials. The first batch of searches
  found a match in five of six candidate trials and in four of six
  baseline trials. The item meets its condition of 5 of 6 runs by one
  trial.
- Item 14. All 12 answers gave the correct totals. The target of eight
  calls or fewer was not met in either variant. The median input fell on
  ledger from 26,946 to 18,730 tokens. It rose on expenses from 14,921
  to 26,603 tokens. The skill is in the working tree without a decision.
  The script of the check (`/tmp/plan-report.py`) is not in the
  repository.
- Item 10. A scripted provider ran four cases: two failed children,
  cancellation, an exhausted budget, and one child done with one failed.
  Each case wrote one end for the parent after three attempts of each
  child. The missing end of turn 133 is not reproduced. The code did not
  change. The script of the check (`/tmp/plan-team.py`) is not in the
  repository.
- Item 12. The [reuse check](../benchmark/reuse.py) ran three tasks
  three times. The baseline build offered, selected and executed the
  learned skill in nine of nine trials. The route text that shows the
  skill as a ready call gave eight of nine. That trial used 3,915 tokens
  against about 2,370 in the others. The route text that shows the input
  names gave nine of nine. All 27 answers were correct. No change is
  kept.
- Item 16. `DELETE` on a user table in read mode still returns
  `delete denied`. The text comes from a guard trigger in
  `src/undo.rs:91`. It names no next step.

## State on this machine

Checked on 2026-12-15 between 22:05 and 22:42 UTC.

- The changes are committed on `main` with this note.
- `~/.local/bin/walnut` links to `target/release/walnut`. That file is
  the release build of the working tree (`cargo build --release
  --locked`, 22:37 UTC). It is not the binary of v0.3.0. It writes
  workspace version 15.
- The live workspace `~/.walnut.db` is a new file at version 15 with no
  rows. It was created at 22:39 UTC. The old workspace was at version 10
  with 40 conversations, 3 custom skills, and 3 artifacts. It is in the
  managed backup `~/.walnut.db.backups/20261215-223918-322979654.db`.
  `walnut restore 20261215-223918-322979654` brings it back.
- The new workspace has the default model and the default effort mode.
  The old workspace used the model `gpt-6.3-astra` and the fixed effort
  mode. Set them again with `walnut config model gpt-6.3-astra` and
  `walnut config effort_mode fixed`.
- The static build is in
  `target/portable/x86_64-unknown-linux-musl/release/walnut`. It is
  statically linked and starts in `ubuntu:22.04` without a network.
  `target/plan-recovery` is a copy of the normal release build. It needs
  `GLIBC_2.38`. Both were built before the last changes to the tree.
- Three checks passed on the release build:
  - The [recovery check](../benchmark/recovery.py): folder selection, the
    alias, and four cases of a lease and a local grant.
  - The offline WebAssembly suites in `benchmark/wasm_os.py`.
  - An upgrade from schema 1, 9, 10, and 14 to 15 in disposable copies.
    Each copy got a backup at its old version. It lost no row. It kept
    its user rows, its custom skills, and an edited shipped skill.
- A chat without a row in `_turn_roots` is not continued and not
  recalled. In a workspace below version 15, that is each chat that
  exists before the upgrade. The plan accepts this for continuation.
  The loss of recall for those chats is an open decision.
- `target/plan-*` holds eight build copies of 452 MB each. The folder
  `/tmp/tmp.ejXQzHonRl` holds 1.1 GB of builds of older tags. The disk
  is 90 percent full.
