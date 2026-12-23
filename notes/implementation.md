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
`target/plan-recovery`, a build that is deleted now. Repeat them on the
packaged binary.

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
  - Update of 2026-12-16. Commit `9174161` put the stable instructions
    at the start of the model input. In the paired run of the cache
    change, the cost is 30.4 percent lower, and both builds give 36
    correct answers of 36. Commit `c57f464` repaired the compaction
    request. The request layout passes 54 of 54 checks. Decision: keep.
    See [the paired run](#paired-run-of-the-cache-change).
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
  - Update of 2026-12-16. Commit `9174161` shipped the skill. Its body
    had two defects, and the body changed. The new body meets the target
    of eight calls in 18 of 18 trials on each path. See
    [Item 14: the `report` skill](#item-14-the-report-skill).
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
  - Update of 2026-12-16. Commit `9174161` replaced the text. It now
    reads `cannot delete rows from TABLE. Start a new turn with
    --allow-destructive`. The smoke case `delete-needs-grant` holds the
    current rows.

## Second run and the fixes

Checked on 2026-12-15 and 2026-12-16. The owner asked for a new
workspace, for the commits, and for a second run of the benchmark. The
old workspace is in the managed backup
`~/.walnut.db.backups/20261215-223918-322979654.db`. Commits `9174161`,
`5c4f84e` and `392fd22` are on `main` and pushed.

### Results of the second run

The runner used the release build of `392fd22` (digest `ba00922b0e8e…`)
and Pi 1.10.0 in `agents-20261215-234413-422e4a06`. It used the fixed
prompts and the fixtures of the first baseline. The model was
`gpt-6.2-sol`. Each cell has three trials.

One model request is one call of the main model. Walnut combines several
reads in one tool call, so compare model requests, not tool calls.
Walnut makes two or three Luna calls per trial in addition. Costs are in
US dollars. Walnut estimates its cost from tokens. Pi reports its cost.

| Task | Agent | Correct | Model requests | Tool calls | Seconds | Input | Cached | Output | Cost |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Expenses | Walnut | 3 of 3 | 4 | 3 | 9.0 | 6248 | 0 | 405 | 0.0168 |
| Expenses | Pi | 3 of 3 | 5 | 4 | 8.9 | 11124 | 8535 | 414 | 0.0119 |
| Files | Walnut | 3 of 3 | 6 | 5 | 10.5 | 22387 | 10454 | 478 | 0.0297 |
| Files | Pi | 3 of 3 | 6 | 9 | 11.8 | 26879 | 18887 | 633 | 0.0295 |
| Research | Walnut | 3 of 3 | 5 | 4 | 8.2 | 17021 | 7141 | 351 | 0.0232 |
| Research | Pi | 3 of 3 | 4 | 3 | 5.7 | 8236 | 5354 | 239 | 0.0105 |
| Ledger | Walnut | 3 of 3 | 4 | 3 | 7.3 | 5947 | 0 | 324 | 0.0153 |
| Ledger | Pi | 3 of 3 | 5 | 4 | 7.6 | 7258 | 5577 | 321 | 0.0080 |
| Parcel | Walnut | 3 of 3 | 4 | 3 | 8.6 | 7592 | 1047 | 322 | 0.0153 |
| Parcel | Pi | 3 of 3 | 3 | 3 | 4.9 | 4122 | 2573 | 278 | 0.0069 |
| Retention | Walnut | 2 of 3 | 7 | 5 | 11.5 | 13383 | 3989 | 411 | 0.0229 |
| Retention | Pi | 3 of 3 | 3 | 3 | 5.4 | 4267 | 2670 | 287 | 0.0071 |

Each metric is the median of three trials. The totals of 18 trials for
each agent are:

- Walnut cost 0.3687 dollars in 190 seconds, with 93 model requests, 73
  tool calls and 38 Luna calls. It used 218,836 input tokens, 69,875 of
  them from the cache, and 7,002 output tokens.
- Pi cost 0.2271 dollars in 131 seconds, with 78 model requests and 78
  tool calls. It used 188,496 input tokens, 128,055 of them from the
  cache, and 6,343 output tokens.

Walnut cost 1.6 times Pi. In the first baseline it was 1.8 times. The
whole run cost 0.60 dollars. I read all 36 answers against the fixtures.
Walnut gave 17 correct answers and Pi gave 18. The scorer first showed
16 for Walnut. It missed one correct answer in the files task, because
that answer says "Team agents per budget" and not "cap". The pattern of
the scorer now accepts it. No stored wrong answer passes with the new
pattern.

### Defects that the second run showed

- Retention, trial 3. Walnut wrote "not verified" and asked for the two
  documents. Luna selected `research`, so the model searched the web.
  `local_files` was not on the shortlist. The shortlist was `research`
  and `scheduling`. The description of `local_files` ("Search, read and
  edit local files or run commands") has no word of the prompt. The
  prompt says "record", "deletion date", "hold" and "documents".
- Retention, trial 1. One call ran `local_files` as a program. That skill
  has text only. The error named no repair: "the skill needs exactly one
  executable section named sql, reads, python, wasm, wat or wasi".

The other 34 trials of Walnut returned no error to the model. I read the
code of each path that can refuse or stop a call. The messages there had
the same defect: they did not name the next step. No trial of this run
reached them.

### Calls without a new fact

These items are open. They occur in each build. The second repairs
further down settle the other two.

- Files. The first search used invented names, such as `MAX_AGENTS` and
  `MAX_ROWS`, in 3 of 3 trials. Each trial had 10 to 16 searches with no
  match. Later searches found the values.
- Research. The first search was `O_NOFOLLOW` in 3 of 3 trials. The
  source has `SYMLINK_NOFOLLOW`.
- The review flagged one correct draft as unsupported, in research
  trial 3. The model made one more search and gave the same answer. The
  flag cost two model requests. In the run of the final build, the review
  flagged 4 drafts of research in 6 trials. Each flag costs at least two
  model requests.

### Shortlist before the change

I changed only the description of `local_files` in disposable
workspaces. Then I ran the retention prompt four times with the old
build, each time next to a trial with the old description. I read the
four new answers. Each states 2026-04-25, the rule of the hold, and both
documents.

| Description | Skill that Luna selected | Complete answers | Model calls at the median | Seconds at the median | Cost at the median |
| --- | --- | ---: | ---: | ---: | ---: |
| Old | `research` in 4 of 4 | 2 of 4 | 8.5 | 25.0 | 0.1145 |
| New | `local_files` in 4 of 4 | 4 of 4 | 3.5 | 7.3 | 0.0607 |

The new description changes 3 shortlists of 21 prompts. Retention now
offers `local_files`, `research` and `scheduling`. Two unseen prompts
that speak of documents offer it too: "Summarize the security policy
document in this folder" and "Using the documents from my previous
question about retention". The other 18 shortlists are the same. An
unseen prompt about a function in `tools.rs` still offers only
`research` and `scheduling`.

### Changes

- `sql/seeds.json`. The description of `local_files` is "Search, read
  and edit local files or run commands, including documents". The body
  of the skill did not change. See [Wording of the description](#wording-of-the-description).
- `sql/previous-defaults.json` lists the old description with the hash
  of the body. `SCHEMA_VERSION` is 16. An upgrade from 15 to 16 replaces
  the old description in a workspace that has the default body.
- `src/undo.rs` and `src/sandbox.rs`. A refused `DELETE`, `DROP TABLE`
  or `ALTER TABLE` names `--allow-destructive`. SQL that changes `outbox`
  names `--allow-delivery`.
- `src/tools.rs`. An unknown skill and a skill without one executable
  section have separate messages. Each message shows the repair. A
  final list can hold other values next to the reads. Walnut keeps each
  value in its place.
- `src/wasm/cpython.rs`. A stop at the time limit or at the fuel limit
  returns one sentence that states what stays and what to do. A trap
  returns its cause without the frames of the call stack. The hint for
  `request()` is a separate line. It also appears when a name that holds
  `request()` fails on a later line. It does not appear with a syntax
  error.
- `README.md` states the workspace version, describes the list, and
  lists the new messages. `docs/index.html` describes the list and lists
  the new messages. The README stated version 16 at that time. It
  states version 18 after the repair of `report`.
- `benchmark/agents.py`. The pattern for the cap of the files task
  accepts "Team agents per budget" and "limit" next to the 5.
- `benchmark/messages.py` is new. `benchmark/README.md` lists it in the
  release checks.

### Messages to the model

A scripted model server sends each call to `walnut run` in a disposable
workspace. The [message check](../benchmark/messages.py) runs the cases
on a given binary. The old build is `ba00922b…`. The first 12 rows were
read on the third build `d66a4837…`. The last two rows were read on the
final build `2e7e0b86…`, which gives the same outputs as the third build
in the first 12 rows. Each output below starts with "error: batch rolled
back: " or "error: ". I left that part out.

| Case | Old build | Final build |
| --- | --- | --- |
| `DELETE` on a user table without the grant | `delete denied` | `cannot delete rows from public. Start a new turn with --allow-destructive` |
| `DROP TABLE` or `ALTER TABLE` without the grant | `operation unavailable in workspace SQL. Use a supported workspace command` | `cannot drop table public. Start a new turn with --allow-destructive`, or the same sentence for `alter table` |
| SQL that changes `outbox` | `cannot write protected table outbox. Use the workspace command for this operation` | `cannot change outbox in SQL. A turn can only add a pending delivery with --allow-delivery` |
| Unknown skill, or a skill with text only | `the skill needs exactly one executable section named sql, reads, python, wasm, wat or wasi` | `no skill named nosuchskill. List names with SELECT DISTINCT skill FROM skills`, or `skill local_files has no single executable section. Read it with SELECT section,body FROM skills WHERE skill='local_files'` |
| A list with values and reads | `use up to eight file or artifact reads per list` | The reads run. Each value stays in its place. |
| A list with a request that is not a read, or more than eight reads | The same error | `use a list of up to eight file or artifact reads. Each request in the list is one request('read_local'\|'search_local'\|'read_artifact'\|'list_artifacts', {...}). Other values stay as they are` |
| `request()` inside `print()` | `KeyError: 'a' request() returns a descriptor. Make it the final expression, or use host().` | `KeyError: 'a'`, then the hint on the next line |
| A name that holds `request()`, used on a later line | `KeyError: 0` and no hint | `KeyError: 0`, then the hint on the next line |
| Stop at the fuel limit | `Python trap: error while executing at wasm backtrace:` and 17 frames | `Python stopped at the fuel limit of 3000000 units. SQL changes before the stop stay. Reduce the work, or ask for a higher cpython_fuel` |
| Stop at the time limit | The same backtrace | `Python stopped at the time limit of 30 seconds. SQL changes before the stop stay. Split the work into smaller calls` |
| Trap, for example data that is nested deeply | The same backtrace | `Python trap: wasm trap: call stack exhausted` |
| Ctrl+C in a chat during a Python call | The same backtrace | `error: interrupted`. The chat shows "Interrupted". |
| SQL that reads `_artifacts` | `cannot read _artifacts.id in this SQL scope. Use a permitted table` | `cannot read _artifacts in this SQL scope. List the artifacts with request('list_artifacts', {})` |
| A folder search with no match | `{"matches": [], "skipped": 0, "limited": false}` | The same output, then `, "scanned": 2, "files": ["…/dispatch.py", "…/rates.py"]` |

The hint does not appear with a syntax error. SQL changes that a script
made before a stop or an error stay. A file that the script wrote in
that case does not stay.

### Checks on the third build

The build `d66a4837f58ecadd…` has the first repairs. `cargo build
--release --locked` took 3 minutes and 42 seconds and gave no warning.

- The message check passes in 25 of 25 cases. A chat in a pseudo-terminal
  supplies the interrupt case.
- `python3 benchmark/recovery.py target/release/walnut` passes folder
  selection, the alias, and four cases of a lease and a local grant.
- `python3 benchmark/wasm_os.py --binary target/release/walnut` ends with
  exit code 0.
- Upgrades in disposable copies pass 78 checks. A workspace of v0.1.0
  goes from version 1 to 16, v0.2.0 from 9, v0.3.0 from 14, and the
  build of `392fd22` from 15. A copy of the old live workspace goes from
  10 to 16. Each copy keeps its user rows, its custom skills, and an
  edited shipped skill. A workspace with an edited body of `local_files`
  keeps its old description and its body. Each other copy has the new
  description. Each copy has a managed backup at its old version. The
  script of this check is `benchmark/upgrade.py` in the repository since
  2026-12-16. It needs builds of the old tags.

### Paired runs of the first repairs

Each pair runs one task on the same fixtures with two builds, one after
the other. The order of the two builds changes from pair to pair. The
model, the prompts and the fixtures are those of the second run. The old
build is `ba00922b`. The builds with repairs are `3f0dec96` and
`d66a4837`.

| Run | Order of the builds | Pairs | Correct, old | Correct, with repairs | Cost, old | Cost, with repairs |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `agents-20261216-002809-60b10ca7` | Old, then `3f0dec96` | 3 | 15 of 18 | 18 of 18 | 0.3469 | 0.3954 |
| `agents-20261216-003711-251628ec` | `3f0dec96`, then old | 5 | 27 of 30 | 29 of 30 | 0.6063 | 0.5911 |
| `agents-20261216-010449-fff5cd65` | Old, then `d66a4837` | 3 | 15 of 18 | 17 of 18 | 0.3707 | 0.3834 |

The three runs have 11 pairs for each task. Each cell below is the
median of 11 trials.

| Task | Correct, old | Correct, with repairs | Model requests, old | Model requests, with repairs | Cost, old | Cost, with repairs | Pairs where the repairs cost more |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Expenses | 11 of 11 | 11 of 11 | 4 | 4 | 0.0169 | 0.0175 | 9 of 11 |
| Files | 11 of 11 | 11 of 11 | 6 | 6 | 0.0270 | 0.0297 | 8 of 11 |
| Research | 11 of 11 | 11 of 11 | 4 | 5 | 0.0194 | 0.0237 | 9 of 11 |
| Ledger | 11 of 11 | 11 of 11 | 4 | 4 | 0.0155 | 0.0157 | 9 of 11 |
| Parcel | 10 of 11 | 10 of 11 | 5 | 5 | 0.0189 | 0.0190 | 6 of 11 |
| Retention | 3 of 11 | 10 of 11 | 7 | 3 | 0.0205 | 0.0140 | 2 of 11 |

- Retention is the repair. Luna selected `local_files` in each trial
  with repairs. The old build used 4 to 9 model requests. It gave a
  wrong answer in 8 of 11 trials.
- The other five tasks gave the same number of correct answers, with one
  wrong answer in parcel for each build. Research used one more model
  request in 7 of 11 pairs and one fewer in none. This led to the test of
  the [wording](#wording-of-the-description).
- Over 66 trials, the old build gave 57 correct answers at a cost of
  1.3239 dollars. The builds with repairs gave 64 at a cost of 1.3699
  dollars.

The journals show the errors that the model saw.

| Message | Old build | With repairs |
| --- | ---: | ---: |
| `cannot read _artifacts.id in this SQL scope. Use a permitted table` | 4 | 3 |
| `the skill needs exactly one executable section named …` | 3 | 0 |
| `use a list of up to eight file or artifact reads …` | 0 | 3 |
| Other errors, one time each | 1 | 3 |

The list message appeared on `3f0dec96` only. That build did not accept
other values next to the reads.

### Wording of the description

The first repairs used "Search, read and edit local files and documents,
or run commands". I compared it with two other descriptions on research,
files and retention. The build was the old one, `ba00922b`. Only the
description changed in each workspace, so no build was necessary. The
experiment had eight groups. The order of the three descriptions changed
from group to group.

| Task | Description | Correct | Skill that Luna selected | Model requests at the median | Cost at the median | Pairs with a cost above the old description |
| --- | --- | ---: | --- | ---: | ---: | ---: |
| Research | Old | 8 of 8 | `local_files` in 8 of 8 | 4.5 | 0.0206 | — |
| Research | `… and documents, or run commands` | 8 of 8 | `local_files` in 8 of 8 | 5 | 0.0217 | 6 of 8 |
| Research | `… or run commands, including documents` | 8 of 8 | `local_files` in 8 of 8 | 4.5 | 0.0195 | 3 of 8 |
| Files | Old | 8 of 8 | `local_files` in 8 of 8 | 7 | 0.0302 | — |
| Files | `… and documents, or run commands` | 8 of 8 | `local_files` in 8 of 8 | 7 | 0.0318 | 4 of 8 |
| Files | `… or run commands, including documents` | 8 of 8 | `local_files` in 8 of 8 | 7 | 0.0314 | 5 of 8 |
| Retention | Old | 4 of 8 | `research` in 8 of 8 | 7 | 0.0216 | — |
| Retention | `… and documents, or run commands` | 8 of 8 | `local_files` in 8 of 8 | 4 | 0.0154 | 1 of 8 |
| Retention | `… or run commands, including documents` | 8 of 8 | `local_files` in 8 of 8 | 5 | 0.0178 | 1 of 8 |

I read the 24 answers of retention. Each answer with a new description
states 2026-04-25, the rule of the hold, and both documents.

I kept the last description. It repairs retention. Research costs less
than with the old description in 5 of 8 pairs. The files task costs more
with both new descriptions. That difference is small. Eight groups can
show a difference of one model request. They cannot show a difference of
0.001 dollars.

### Second repairs

The journals showed a dead end that cost more than the messages did. The
system prompt ends with "List SQLite /workspace paths in fs_entries."
The model reads this as the list of all files. It then asks `fs_entries`
for a file of the local folder or of an import. The table has no row for
such a file.

- In the 150 trials of Walnut in the second run and in the paired runs,
  39 calls read `fs_entries` for that reason. That is 26 percent of the
  trials. Each call costs one model request.
- Four wrong answers follow this call. The model finds no file, does not
  search the local folder, and writes "not verified". These are
  retention trial 3 of the second run, retention trial 4 of run
  `251628ec`, and parcel trial 1 and trial 2 of run `fff5cd65`.
- In the paired runs, seven calls tried to read `_artifacts` for the
  name or the number of an artifact. Six of them came after a call to
  `fs_entries` in the same trial. The message named no repair: "cannot
  read _artifacts.id in this SQL scope. Use a permitted table".

Three changes repair this path.

- `src/model.rs`. The line of the prompt now adds: "Files of the local
  folder and imported artifacts are not there: use read_local,
  search_local or list_artifacts."
- `src/local.rs`. A folder search with no match now returns the count of
  the files that it searched and up to eight of their names, for example
  `{"matches": [], "skipped": 0, "limited": false, "scanned": 2,
  "files": ["dispatch.py", "rates.py"]}`. Before, the model could not
  tell an empty folder from a word that no file has. A search with a
  match does not change.
- `src/sandbox.rs`. SQL that reads `_artifacts` now returns "cannot
  read _artifacts in this SQL scope. List the artifacts with
  request('list_artifacts', {})".

In a scratch workspace with the model, each repair did what it should.
The model read the list of two files after a search without a match. It
called `list_artifacts` after the message on `_artifacts` and after the
same message for `_ARTIFACTS`.

### Checks on the final build

The final build has digest `2e7e0b866931ed86…`. `cargo build --release
--locked` took 3 minutes and 41 seconds and gave no warning. It writes
workspace version 16.

- The message check passes in 27 of 27 cases. Two cases are new: the
  message on `_artifacts`, and the list of files after a search without
  a match.
- `python3 benchmark/recovery.py target/release/walnut` passes folder
  selection, the alias, and four cases of a lease and a local grant.
- `python3 benchmark/wasm_os.py --binary target/release/walnut` ends with
  exit code 0.
- Upgrades in disposable copies pass 78 checks. The versions and the
  results are those of the third build. Each copy has the new
  description.
- The shortlists of the 21 prompts change in three prompts, as with the
  first repairs. The other 18 are the same.

### Paired run of the final build

The run is `agents-20261216-013540-dcddff9b`. The old build `ba00922b`
is first in each pair. The final build `2e7e0b86` is second. Each task
has six pairs. I read the 36 answers of the final build against the
fixtures. Each one is correct.

| Task | Correct, old | Correct, final | Model requests, old | Model requests, final | Seconds, old | Seconds, final | Cost, old | Cost, final | Pairs where the final build costs more |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Expenses | 6 of 6 | 6 of 6 | 4 | 4 | 8.7 | 8.0 | 0.0171 | 0.0168 | 3 of 6 |
| Files | 6 of 6 | 6 of 6 | 6 | 5.5 | 11.5 | 11.3 | 0.0271 | 0.0286 | 2 of 6 |
| Research | 6 of 6 | 6 of 6 | 5 | 5 | 8.8 | 9.4 | 0.0210 | 0.0220 | 4 of 6 |
| Ledger | 6 of 6 | 6 of 6 | 4 | 4.5 | 8.9 | 8.6 | 0.0160 | 0.0173 | 3 of 6 |
| Parcel | 6 of 6 | 6 of 6 | 5 | 3 | 7.5 | 5.9 | 0.0191 | 0.0131 | 0 of 6 |
| Retention | 1 of 6 | 6 of 6 | 5.5 | 3 | 17.0 | 5.9 | 0.0193 | 0.0113 | 2 of 6 |

Each cell is the median of six trials, except the counts of correct
answers and of pairs.

- Over 36 trials, the final build gave 36 correct answers. It cost
  0.6731 dollars in 310 seconds, with 164 model requests, 120 tool calls
  and 80 Luna calls. It used 407,664 input tokens, 133,871 of them from
  the cache, and 14,069 output tokens. The old build gave 31 correct
  answers at a cost of 0.7571 dollars in 392 seconds, with 200 model
  requests and 155 tool calls.
- Parcel uses two requests fewer in each of the six pairs. The first
  search has no match, the result lists `dispatch.py` and `rates.py`,
  and the model reads both files.
- Calls that read `fs_entries` fell from 18 to 0 in 36 trials. The old
  build also had 2 lookups of the schema that name the table, and the
  final build 1.
- The old build showed 6 errors. The final build showed 3. Two are the
  message on `_artifacts`. The model called `list_artifacts` after each
  one and continued. One is `ZoneInfoNotFoundError` for `Europe/Zagreb`.
  The sandbox has no time zone data. The model then used `date()` in SQL.
- On the five tasks other than retention, the final build costs more in
  12 of 30 pairs, with a median of −0.0012 dollars. Research costs more
  in 4 of 6 pairs. The review flagged 4 drafts there, against 2 with the
  old build.
- The whole run cost 1.43 dollars.

## Cache use of the model requests

### Finding

Checked on 2026-12-16. In the final paired run, each model request read
about 407 tokens fewer from the cache than the previous request sent.
The first two to four requests of a turn read nothing. For example, the
first trial of expenses read `(1050, 0) (1136, 0) (1332, 0) (1569, 0)
(1710, 1162) (1968, 1303)`. Each pair holds the input tokens and the
cached tokens of one request.

A local proxy receives the requests of Walnut, saves each body, and
sends it to the provider. Replays of the saved bodies show three rules
of the provider:

1. Text in the `instructions` field is not read from the cache. The same
   text as the first message of `input` is read from the cache.

   | Request layout | First request | Follow-up request | Tokens that the follow-up reads from the cache |
   | --- | ---: | ---: | ---: |
   | Unchanged, `instructions` field | 2697 input, 0 cached | 4746 input | 2344, which is 353 fewer than the first request |
   | Text merged into the first message | 2693 input, 0 cached | 4742 input | 2690, which is 3 fewer than the first request |
   | Text as a separate first message | 2697 input, 0 cached | 4746 input | 2694, which is 3 fewer than the first request |

2. The cache stops before an assistant message, unless a user message
   follows it. A draft answer with the review flag after it is not in the
   cache for the next request.

   | End of the first request | Tokens that the follow-up reads from the cache |
   | --- | --- |
   | Tool output, assistant message | 4746. The cache stops before the assistant message. |
   | Tool output, assistant message, user message | 4901. This is the complete first request. |
   | Tool output, assistant message, user message, clock | 4901. This is the first request without the clock. |
   | Tool output, assistant message, developer flag | 4746. The cache stops before the assistant message. |
   | Tool output, assistant message, developer clock | 4746. The cache stops before the assistant message. |

3. A small matched part reads nothing. A matched part of 948 tokens read
   nothing. A matched part of 1,059 tokens was read.

The scripts are `/tmp/wal-cache/proxy.py`, `replay.py`, `replay3.py` and
`replay4.py` on this machine. They are not in the repository.

### Change

- `respond()` in `src/model.rs` sends the instructions as the first
  message of `input`. `sql/respond.sql` no longer sends the field
  `instructions`. The parts of a request are now the instructions, the
  time and the permissions of the turn, the history, and the clock.
- The query that builds `input` orders its rows. Before, it relied on the
  order of `UNION ALL`.
- The compaction request also starts with the instructions as the first
  message. The field `instructions` of `Compaction` is gone. The first
  version of this part had a defect. See [Compaction
  request](#compaction-request).
- `README.md` and `docs/index.html` describe the parts of a request.
- The review flag stays a developer message. It costs about 200 tokens
  in the request after a flag. A user message is read from the cache,
  but `respond.sql` puts the snapshot before the last user message. A
  flag as a user message moves the snapshot and breaks the prefix. This
  is an open point with a small effect.
- `history.sql` replaces an old long result with an excerpt. Each
  replacement breaks the prefix from that result on. The benchmark has
  six results or fewer in a turn, so this did not occur. A long turn
  with many results pays one full read for each replacement. This is an
  open point.

### Checks

- One research trial through the proxy read `(1242, 0) (1564, 1185)
  (2752, 1507) (4254, 2695) (4458, 4197)` with the new build. The same
  trial with the previous build read `(1242, 0) (1564, 0) (2751, 1157)
  (4800, 2344) (5009, 4393)`. Each follow-up request now reads the
  previous input without the clock message of 57 tokens.
- The message check passed in 27 of 27 cases. The recovery check
  passed.
- Two defective builds came before the correct one. The first put the
  permissions after the history, and each request read 291 tokens
  without a cache hit. The second lacked the clock row and stopped with
  `Wrong number of parameters passed to query. Got 4, needed 3`. The
  paired run used the third build only.

### Paired run of the cache change

The run is `agents-20261216-023309-e108ee3d`. The build `2e7e0b86` of
the final repairs is first in each pair. The build `88c20f4a` is second.
Each task has six pairs. Each cell is the sum of six trials, except the
correct answers and the last column.

| Task | Build | Correct | Model requests | Review flags | Input tokens | Cached tokens | Cached share | Seconds | Cost USD | Pairs with less cost |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Expenses | `2e7e0b86` | 6 of 6 | 26 | 1 | 35,401 | 4,855 | 13.7% | 73 | 0.1027 | — |
| Expenses | `88c20f4a` | 6 of 6 | 27 | 0 | 36,419 | 19,163 | 52.6% | 53 | 0.0711 | 6 of 6 |
| Files | `2e7e0b86` | 6 of 6 | 36 | 1 | 125,439 | 74,073 | 59.1% | 72 | 0.1708 | — |
| Files | `88c20f4a` | 6 of 6 | 32 | 1 | 113,869 | 77,183 | 67.8% | 74 | 0.1314 | 5 of 6 |
| Research | `2e7e0b86` | 6 of 6 | 34 | 2 | 93,246 | 47,738 | 51.2% | 171 | 0.1441 | — |
| Research | `88c20f4a` | 6 of 6 | 32 | 3 | 85,085 | 57,635 | 67.7% | 271 | 0.1003 | 5 of 6 |
| Ledger | `2e7e0b86` | 6 of 6 | 25 | 0 | 31,666 | 1,132 | 3.6% | 48 | 0.0993 | — |
| Ledger | `88c20f4a` | 6 of 6 | 29 | 1 | 39,005 | 21,903 | 56.2% | 58 | 0.0693 | 6 of 6 |
| Parcel | `2e7e0b86` | 6 of 6 | 18 | 0 | 25,215 | 0 | 0% | 60 | 0.0800 | — |
| Parcel | `88c20f4a` | 6 of 6 | 18 | 0 | 25,273 | 15,016 | 59.4% | 41 | 0.0430 | 6 of 6 |
| Retention | `2e7e0b86` | 6 of 6 | 21 | 1 | 31,599 | 10,120 | 32.0% | 43 | 0.0747 | — |
| Retention | `88c20f4a` | 6 of 6 | 22 | 1 | 33,176 | 21,809 | 65.7% | 66 | 0.0523 | 6 of 6 |
| All | `2e7e0b86` | 36 of 36 | 160 | 5 | 342,566 | 137,918 | 40.3% | 466 | 0.6716 | — |
| All | `88c20f4a` | 36 of 36 | 160 | 6 | 332,827 | 212,709 | 63.9% | 564 | 0.4674 | 34 of 36 |

- The cost falls by 30.4 percent, from 0.6716 to 0.4674 dollars for 36
  trials. The cost is lower in 34 of 36 pairs. The two other pairs are
  one in files and one in research.
- The cached share of the model input rises from 40.3 to 63.9 percent.
  Both builds give 36 correct answers with 160 model requests.
- In the second run, Pi cost 0.2271 dollars for 18 trials. That is a
  different run. At that price, Walnut now costs about the same as Pi on
  these tasks. Before, it cost 1.6 times more.
- The seconds rise from 466 to 564. A release build in another folder
  and a Luna evaluation ran at the same time. The seconds of this run do
  not show the effect on latency. Measure the latency on an idle
  machine. This is an open point.
- Two requests read fewer cached tokens than the rule predicts. Each one
  follows a review flag. This agrees with rule 2. Each build shows four
  errors. Two are the message on `_artifacts`.
- The whole run cost about 1.14 dollars.

Decision: keep the change.

### Compaction request

The first version of the change broke the compaction request. Commit
`937692a` and the build `88c20f4a` contain the defect. The query of the
compaction request used the parameters `?1`, `?2`, `?3` and `?5`. The
binary binds four values. Each compaction request then stops with
`Wrong number of parameters passed to query. Got 4, needed 5`. With the
default settings, a compaction runs only after a context overflow. With
`context_window` or `compact_at` set, each request at the threshold
fails. The paired run had no compaction, so it did not show the defect.

The repair is in the branch `request-cache`:

- A compaction inside a turn holds the instructions, the time and the
  permissions, and all messages of the step before it, except the clock.
  Then it holds the new call and result, the clock and the request for
  the summary. The provider reads the step before it from the cache up
  to its last result.
- A compaction that opens a turn holds the instructions, the time and
  the permissions of the new turn, and the history without the rows of
  the new turn. It does not hold the new prompt. The cache cannot help
  in this path, because the history of a completed turn drops its
  intermediate outputs.
- `json_set` in SQLite 3.55 stores the text of a subquery as a string.
  The binary embeds SQLite 3.55. Python on this machine has SQLite
  3.45. There the same statement returns JSON. The repair wraps the
  subquery in `json()`. The first repair build sent the history as one
  string.
- rusqlite needs one value for each parameter index up to the highest
  index. A gap is an error.

Checks on the build `d333ec1b`:

- `benchmark/prefix.py` uses the fake provider of `smoke/`. It compares
  the request bodies in three scenarios: steps, a compaction inside a
  turn, and a compaction that opens a turn. All 54 checks pass. The
  build `88c20f4a` passes 25 of 29 checks, because the compaction fails.
  The build `2e7e0b86` passes 31 of 54 checks.
- The smoke cases `compact-mid-turn` and `compact-next-turn` compare
  journal rows. Both fail on `88c20f4a` and pass on `d333ec1b`. The
  smoke suite passes in 8 of 8 cases on `d333ec1b`. The message check
  passes in 27 of 27 cases, and the recovery check and the WebAssembly
  check pass.
- One real run of the files task with `compact_at` 2500 had three
  compactions. The run gave all facts correct. The saved bodies show
  that each compaction request holds all items of the step before it,
  except the clock.

| Request | Kind | Input tokens | Cached tokens | Rule |
| --- | --- | ---: | ---: | --- |
| 3 | Step | 1,241 | 0 | First request of the turn. |
| 4 | Step | 2,207 | 1,184 | 1,241 − 57. |
| 5 | Step | 3,152 | 2,150 | 2,207 − 57. |
| 6 | Compaction | 4,701 | 3,023 | 3,152 − 57 is 3,095. The request reads 72 fewer. |
| 7 | Step after the summary | 1,588 | 0 | The common part is under the limit of about 1,000 tokens. |
| 8 | Step | 2,626 | 1,531 | 1,588 − 57. |
| 9 | Compaction | 2,939 | 2,497 | 2,626 − 57 is 2,569. The request reads 72 fewer. |
| 10 | Step after the summary | 1,625 | 0 | See request 7. |
| 11 | Step | 4,333 | 1,568 | 1,625 − 57. |
| 12 | Compaction | 5,184 | 4,204 | 4,333 − 57 is 4,276. The request reads 72 fewer. |
| 13 | Step after the summary | 1,642 | 0 | See request 7. |
| 14 | Step | 1,941 | 1,585 | 1,642 − 57. |
| 15 | Step | 2,591 | 1,884 | 1,941 − 57. |

Each compaction request reads 72 tokens fewer than the rule predicts.
The cause is open. The effect is small. For comparison, the build
`2e7e0b86` shared 223 of 1,394 characters between a compaction request
and the step before it. The build `d333ec1b` shares about 97 percent.

The request after a summary reads nothing from the cache. It shares only
the instructions and the permissions message with the request before it.
That part is under the limit of about 1,000 tokens.

### Benchmark runner

`benchmark/run.py` reads the field `instructions` of each model request
in a live run. The field is gone, so each live trial of the Walnut arm
on `937692a` stops with `KeyError in broker`. The offline path counts
the tool outputs and is not affected. The repair reads the first message
when the field is absent. The pooled mode moves the session identity
from the first message to the end of the request. `benchmark/provider.py`
sends the field only when it has a value. The runner accepts a request
with the field and a request without it.

Checked on 2026-12-16 at 02:42 UTC through the live path of the runner.
A local stand-in received the requests in place of the provider. It
used the offline reply function of the runner. The binary was the
benchmark build `7d6dcdd8` of the branch `request-cache`.

- The runner of `sdlc-gates` at `3d04c90` stopped with `KeyError in
  broker` in a solo trial.
- The repaired runner completed a solo trial as valid. Its two model
  requests have no field `instructions`.
- In the pooled mode, the first message of each request has no line
  with the session identity. The last message of each request has that
  line. Each request of the trial has the same cache key. The trial was
  not valid, because the offline reply function cannot see the cache key
  that the pooled mode replaces. It returned no delegation.
- The offline run of the finance case passed in all three modes.
- A real live trial was not run. It costs more, and the stand-in covers
  the changed code.

### Review of drafts

The review used two predicates and short evidence: the first 800
characters of the last four results. A flag needed 0.85. In the 325
trials of the second run, it raised 51 flags: 34 on correct drafts and
17 on wrong drafts. Five wrong drafts became correct. This is item 3 of
the [improvement plan](improvement-plan.md#3-give-the-reviewer-the-complete-evidence-of-a-small-turn).

#### Evaluation of the questions

The set `/tmp/wal-cache/luna-set2.json` holds 384 cases from saved
trials: 120 correct drafts, 120 copies with one changed number, 120
copies without one deliverable, and 24 refusals. Each case holds the
request, the outputs of the turn, and the draft. The scripts call
`/v1/decisions` with `gpt-6-luna` on 2026-12-16. They are
`luna-eval2.py`, `luna-eval4.py`, and `luna-eval5.py` in the same folder.

| Form | Correct drafts flagged | Changed numbers found | Missing deliverables found | Refusals flagged |
| --- | ---: | ---: | ---: | ---: |
| Shipped questions, short evidence, 0.85 | 12 of 120 | 30 of 120 | 27 of 120 | 9 of 24 |
| Shipped questions, evidence to 16,000 characters | 5 of 120 | 26 of 120 | 24 of 120 | 11 of 24 |
| New questions, cut results, 16,000 characters | 0 of 120 | 93 of 120 | 86 of 120 | 6 of 24 |
| New questions, whole results, 16,000 characters | 0 of 120 | 90 of 120 | 86 of 120 | 6 of 24 |
| New questions, a marker on a cut result, 16,000 characters | 0 of 120 | 86 of 120 | 86 of 120 | 6 of 24 |
| New questions, whole results, 19,000 characters | 0 of 120 | 92 of 120 | 86 of 120 | 6 of 24 |

- The longer evidence alone changed little. The questions were the
  limit.
- A flag is `contradicted` at 0.7 or higher, or `continue` at 0.8 or
  higher. The highest value on a correct draft is 0.51 and 0.63. The
  thresholds differ from the 0.85 of the plan for this reason.
- The marker on a cut result found 10 changed numbers fewer and 3 more.
  The 10 cases are drafts with a wrong limit and a cut file read. Luna
  doubts a conflict when it sees that the evidence is cut. The choice
  `unverifiable` covers a claim outside the evidence. I do not mark a
  cut result.
- A budget of 24,000 found the same 92. The mean Luna input was 2,605
  tokens against 2,590 at 19,000.
- Two other wordings of the second question found 59 and 60 missing
  deliverables of 120. I keep the wording.
- Two runs of the final form gave the same counts: 92, 86, and 6. Two
  runs of the form with cut results gave 93, 86, and 6.

#### Change

- `sql/review.json` holds two questions. `unsupported` is a choice:
  `consistent`, `contradicted`, or `unverifiable`. Walnut flags
  `contradicted` at 0.7. `continue` is a predicate. Walnut flags it at
  0.8. The file holds the thresholds. Walnut removes them before it
  sends the questions, so the saved question is the text that Luna saw.
- `src/decisions.rs` builds the evidence from all results of the turn.
  Each result is cut at 4,000 characters. Walnut adds the newest results
  first. The sum stops at 19,000 characters after JSON escaping. A
  newline becomes two characters in the request. `judge()` accepts
  50,000 characters. The request, the draft, and two team results can
  reach 30,186 characters after escaping. 19,000 keeps the review below
  the limit. The plan proposed 40,000 characters. That can exceed the
  limit.
- The recheck of a replacement and the question on a team conflict keep
  the threshold 0.85.
- `sql/seeds.json`. The `luna_report` skill counts a flag for the new
  answers and for rows of the old form. `SCHEMA_VERSION` is 17. The old
  body hash is in `sql/previous-defaults.json`.
- `README.md` and `docs/index.html` describe the evidence and the two
  thresholds.
- `smoke/fake_provider.py` answers a request to `/decisions`. A case
  gives the answers with the reply `{"answers": {"name": …}}`.

#### Checks

- Four smoke cases pass on build `49e3eb66`. They fail on the build
  before the change, `d333ec1b`.
  - `review-flags-contradiction`: Luna answers `contradicted` at 0.9.
    The journal shows the flag `["unsupported"]` and the replacement.
  - `review-flags-missing`: Luna answers `consistent` and `continue` at
    0.95. The journal shows the flag `["continue"]`.
  - `review-passes-draft`: 0.69 and 0.79. The draft passes.
  - `review-evidence`: six results of 3,539 to 4,539 characters. Luna
    receives the newest five. The oldest result has 674 characters and
    975 after escaping. The room is 800, so Walnut omits it. The newest
    result is cut at 4,000.
- `evidence-rule.py` in `/tmp/wal-cache` compares the rule in SQLite
  3.55, in SQLite 3.45, and in Python on 12 boundary inputs. All agree.
  The escaped sum never passes 19,000.
- The four upgrade cases end at version 17 with the new body of
  `luna_report`. `upgrade-from-16` is new. Its fixture is from the build
  `d333ec1b`.
- Format, lint, and build pass. The smoke suite passes 13 of 13.
- On the same build: the request layout check passes 54 of 54, the
  message check 27 of 27, the recovery check, and the offline WebAssembly
  suites. The upgrade matrix passes from the tags v0.1.0, v0.2.0 and
  v0.3.0, from the builds `walnut-v15` and `d333ec1b`, from two
  workspaces with an edited shipped skill, and from a copy of the live
  workspace. The script is `benchmark/upgrade.py` in the repository
  since 2026-12-16.
- A bare `while True: pass` loop stops at the time limit of 30 seconds,
  also with a fuel limit of 10 million. A loop that counts and
  `sum(range(10000000))` stop at that fuel limit. The time limit protects
  the turn. I made no change. The script is `loop-check.py`.

#### Paired runs of the review

Two paired runs compare the build `7d6dcdd8` (source of `d333ec1b` with
the benchmark feature) with the new review. Each task has six pairs. The
first run used a form with cut results (`914a8c50`). The second run used
the final form (`72503096`) in `agents-20261216-044552-df58abbe`. Each
cell is the sum of six trials, except the correct answers and the cached
share.

| Task | Build | Correct | Model requests | Review flags | Flags on correct drafts | Input tokens | Luna tokens | Seconds | Cost USD |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Expenses | `7d6dcdd8` | 6 of 6 | 24 | 0 | 0 | 31,326 | 4,410 | 48 | 0.0668 |
| Expenses | `72503096` | 6 of 6 | 26 | 0 | 0 | 34,217 | 4,245 | 51 | 0.0699 |
| Files | `7d6dcdd8` | 6 of 6 | 36 | 0 | 0 | 160,155 | 11,351 | 74 | 0.1724 |
| Files | `72503096` | 6 of 6 | 40 | 0 | 0 | 186,954 | 39,660 | 84 | 0.1989 |
| Research | `7d6dcdd8` | 6 of 6 | 30 | 1 | 1 | 74,351 | 9,504 | 50 | 0.0896 |
| Research | `72503096` | 6 of 6 | 24 | 0 | 0 | 54,340 | 19,932 | 40 | 0.0835 |
| Ledger | `7d6dcdd8` | 6 of 6 | 25 | 0 | 0 | 31,857 | 3,833 | 44 | 0.0653 |
| Ledger | `72503096` | 6 of 6 | 26 | 0 | 0 | 32,255 | 3,869 | 45 | 0.0621 |
| Parcel | `7d6dcdd8` | 6 of 6 | 24 | 1 | 1 | 36,547 | 5,788 | 44 | 0.0527 |
| Parcel | `72503096` | 6 of 6 | 24 | 0 | 0 | 36,354 | 5,931 | 46 | 0.0518 |
| Retention | `7d6dcdd8` | 6 of 6 | 23 | 1 | 1 | 35,427 | 6,024 | 47 | 0.0548 |
| Retention | `72503096` | 6 of 6 | 23 | 0 | 0 | 35,406 | 6,307 | 47 | 0.0544 |
| All | `7d6dcdd8` | 36 of 36 | 162 | 3 | 3 | 369,663 | 64,979 | 307 | 0.5016 |
| All | `72503096` | 36 of 36 | 163 | 0 | 0 | 379,526 | 100,872 | 313 | 0.5206 |

The first run (`agents-20261216-041623-0a92d186`) in one row for each
build:

| Build | Correct | Model requests | Review flags | Flags on correct drafts | Input tokens | Luna tokens | Seconds | Cost USD |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `7d6dcdd8` | 36 of 36 | 170 | 3 | 3 | 438,432 | 65,515 | 326 | 0.5800 |
| `914a8c50` | 36 of 36 | 158 | 1 | 1 | 342,872 | 100,925 | 306 | 0.4893 |

- The old review flagged three correct drafts in each run. The values
  were 0.86 to 1.0 on `unsupported`: parcel, research, and retention.
  Each flag costs one model request and one Luna call more.
- The new review flagged none in the second run. It flagged one in the
  first run: `continue` at 1.0 on a complete draft of the expenses task.
  The same draft got 0.28 in the offline test.
- Both builds give 36 correct answers in each run. The live tasks have
  no wrong draft, so they cannot show the main gain. The evaluation
  shows it: 92 against 30 changed numbers found, and 86 against 27
  deliverables.
- Luna input per review rises from 1,136 to 2,221 tokens. That is about
  0.0001 dollar more per review.
- The cost is 0.5206 against 0.5016 dollars in the second run, and
  0.4893 against 0.5800 in the first run. The files task varies: 36 to
  44 model requests for six trials. The difference of the cost is within
  that range. The seconds are 313 against 307. Other workloads ran on
  the machine at the same time.
- The two runs cost about 2.1 dollars. The evaluations cost about 0.9
  dollars.

Decision: keep the change.

### Interrupt of `walnut run`

`README.md` lists the exit code 130 for `walnut run` as "Interrupted".
The command did not do this. It had no handler for the signal SIGINT.
The default action of the signal ended the process. Python reported the
exit status `-2`. The command printed nothing. The user did not learn
the ID of a session without a name. A script could not tell an interrupt
from a crash.

The repair is in `src/run.rs`:

- `walnut run` registers the same two handlers as the chat. The first
  signal sets the flag `INTERRUPT`. The model request and the tools poll
  that flag. A second signal ends the process at once with 130.
- When the turn stops with `interrupted`, the command exits with 130.
  Its reply has `status: "error"` and the error
  `interrupted · use walnut run --session ID --resume`. With `--text`,
  that text goes to standard error.
- The runtime is unchanged. `drive()` stops the heartbeat and releases
  the lease. The turn stays open.

Checks on the build `fc53496c`:

- The smoke case `run-interrupt` sends the signal while the model
  request waits. The command exits with 130 and prints the reply. The
  journal has the prompt and the route of the turn, and no row of the
  model. `walnut run --resume` completes the same turn. The row of
  `_runs` for the session has `until = 0`. The case fails on the build
  before the change with `exited -2`.
- `smoke/run.py` accepts the keys `interrupt`, `status` and `reply` in a
  turn. The key `resume` runs `walnut run --resume`.
- Four more situations ran with the scripts `interrupt-check.py` and
  `interrupt-tool.py` in `/tmp/wal-cache`.
  - Two signals while the model request waits: the process exits with
    130 at once and prints nothing. The lease stays in `_runs`. The next
    `walnut run --resume` sees that the owner exited. It takes the lease
    and completes the turn.
  - `--text` without a session name: standard error shows
    `interrupted · use walnut run --session <ID> --resume`. The exit
    code is 130.
  - A signal during a Python tool: the tool ends with the result
    `error: interrupted`. The turn then asks the model. The fake
    provider replies in less than 100 ms, so the turn completed with the
    exit code 0. With a real provider, the request stops at the first
    poll after 100 ms. This is open. See below.
  - A signal during the first install of the Python runtime in a new
    home folder: the install stops with `CPython stdlib compileall
    failed`. The turn continues in the same way. This is open.
- Format, lint, and build pass. The smoke suite passes 14 of 14. The
  request layout check passes 54 of 54, the message check 27 of 27, the
  recovery check and the WebAssembly suites pass. The upgrade matrix
  passes 104 checks from eight sources. Its second argument is the live
  workspace, not a binary.

Decision: keep the change.

Open:

- `model::post` does not examine the flag before it sends a request. The
  turn after an interrupted tool sends one request more. The provider
  can bill that request. A check of the flag at the start of `post`
  removes the request. A smoke case for it needs a Python tool. No
  smoke case runs Python, because the runtime comes from a download on
  first use.

### Decisions for plan items 4, 5, 14 and 19

Commit `9174161` shipped items 4, 5, 14 and 19 of the plan. Each had
three trials per cell and no decision. I repeated each check on
2026-12-16. Items 4, 5 and 19 stay as they are. The body of the `report`
skill changes.

#### Item 4: the hint for `request()`

Decision: keep the change.

- The script `/tmp/wal-cache/request-check.py` runs seven scripts with
  the fake provider on the build `fc53496c`.

| Case | Script | Result |
| --- | --- | --- |
| 1 | `json.loads(request(…))` | The error names the line and `TypeError`, then the hint. The call did not run. |
| 2 | `rows = [request(…)]`, then `rows[0]['matches']` | The error names the line and `KeyError`. There is no hint. |
| 3 | `request(…)['matches']` on one line | The error names the line and `KeyError`, then the hint. |
| 4 | One `request(…)` as the last expression | The statement changes one row one time. |
| 5 | A list of two `search_local` requests | One call returns both results. |
| 6 | `print(host(…))` | The statement changes one row one time. |
| 7 | `host(…)` in a list | The result prints. |

- The 21 saved run folders hold two failures of this kind after the
  change. Both got the hint. Both trials of the files task gave a correct
  answer. They are in `agents-20261216-041623-0a92d186` and
  `agents-20261216-044552-df58abbe`.
- The paired run before had nine calls against eight on the files task.
  The cost difference is within the spread of the three pairs.
- Open: case 2 gives no hint. A descriptor that a name holds in a list
  is used on a later line. No saved trial has this form.

#### Item 5: the first search

Decision: keep the change.

A paired run compares the build `72503096` with and without the two
sentences of item 5 in `local_files`. The arm without them uses a
wrapper. The wrapper removes the sentences from each new workspace. Luna
selected `local_files` in 24 of 24 trials, so the model received the
body in its first request. The run is `agents-20261216-052436-5d052312`.

| Task | Sentences | Correct | First search with a match | First search with a guessed name | Calls | Input tokens | Cost USD |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Research | Present | 6 of 6 | 6 of 6 | 6 of 6 | 40 | 92,687 | 0.0883 |
| Research | Absent | 6 of 6 | 1 of 6 | 6 of 6 | 39 | 80,287 | 0.0796 |
| Files | Present | 6 of 6 | 6 of 6 | 6 of 6 | 50 | 224,706 | 0.2077 |
| Files | Absent | 6 of 6 | 5 of 6 | 6 of 6 | 48 | 191,786 | 0.1678 |

- The plan asks for a match in at least 5 of 6 runs. The arm with the
  sentences meets this in both tasks. The other arm does not meet it on
  research.
- The sentence "In a Rust file search for fn to list functions" moves
  the guess to a name of Rust. With the sentences, the model guesses
  `read_local`. That name exists. Without them, it guesses
  `def read_local`, `open_local`, `O_DIRECTORY` or `openat2`.
- The calls do not change. The input is 14 percent higher with the
  sentences in this run. The files task varies by that much between two
  runs of one build.
- The 10 other saved runs since `9174161` have 74 file trials and 74
  research trials with a search. The first search has a match in 69 of
  the file trials and in 53 of the research trials. Each first search
  has a guessed name.
- The saved runs have 90 research trials with a search. Each one
  starts with the query `O_NOFOLLOW`. The source has `OFlags::NOFOLLOW`,
  so that query finds nothing. The second query is `read_local` in 61
  trials. That name exists, and the first search has a match in 54 of
  them. The second query is `open_local` in 22 trials. That name does
  not exist.
- The scripts are `first-search2.py` and `pair-table.py` in
  `/tmp/wal-cache`. The run cost 0.54 dollars.

#### Item 19: a merge of a `WITHOUT ROWID` table

The code is in commit `9174161`. No check in the repository covered it,
and `learnings.md` still said that a merge cannot read these tables. I
corrected the record.

- `benchmark/branch_keys.py` is new. It runs six branch races in
  disposable workspaces: an update and an insert on a composite key, a
  delete, a change of a key part, a duplicate key, a binary key, and a
  key of an unsupported type.
- The build `fc53496c` passes 6 of 6. The build `2e7e0b86` of the commit
  passes 6 of 6. The tag v0.3.0 passes 1 of 6 with
  `no such column: rowid`.
- One table with a key of an unsupported type stops each race of that
  workspace, also when no candidate changes that table. This is the
  design of item 19a. A workspace with such a table has no speculation.

#### Item 14: the `report` skill

The body of `report` has two defects. Each paired run has six pairs of
three tasks: `ledger`, `expenses` and the unseen `status`. The arm with
the skill uses the build `72503096`. The other arm uses a wrapper.

- The example query reads `SELECT project, sum(cents) FROM expenses`. An
  import makes the table `input_1_1` with the columns `c1` to `c10`. In
  `report-20261216-052609-2f6e5609`, the first call of 5 of 6 trials of
  the expenses task was that query. It failed with `no such table:
  expenses`. Without the skill, no trial ran it.
- The example has `host("reads", …)` before a final
  `request("save_artifact", …)`. A final `request()` runs only in a
  script without a host call (`src/tools.rs`). The script
  `/tmp/wal-cache/report-pattern.py` shows the result: the model receives
  the descriptor, and no artifact is saved. There is no error and no
  hint. Saved trials with the old body have this result in 2 of 26
  trials. Each one then needs three to five more calls.

Decision for the old body: replace it.

| Run | Grant | Pairs | Correct | Files | Command with the correct ID | False claims | Cost USD |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `report-20261216-052609-2f6e5609` | None | 6 | 36 of 36 | 0 | 35 of 36 | 1 of 18 without the skill | 0.8304 |
| `report-export-20261216-053700-db376a6d` | `--allow-local` | 3 | 12 of 12 | 0 | 12 of 12 | 1 of 6 without the skill | 0.2141 |

- `--allow-local` gives read access only. Commands need `--yolo` or an
  approval in a terminal. The plan names "authorized runs". Only
  `--yolo` is that path in `walnut run`.
- The false claim without the skill in the second run says "exported it
  to `/workspace/report.md`". The model wrote that file from Python.
  `/workspace` is a folder in the workspace, not the local folder.

The new body has 653 characters. The plan asked for 400 or fewer. The
body needs four parts, and each one removes a failure that the runs
show:

- An import is the table `input_ID_1` with text columns `c1`, `c2`, and
  so on. `SELECT * FROM _inputs` gives the table name, the artifact ID
  and the headings.
- The totals come from a `reads` call. One Python call saves the Markdown
  table. `request("save_artifact", …)` is its final expression, and the
  script has no `host()` call.
- The answer always gives `walnut export ID report.md`. The model runs
  the command only when its context says "Edits and commands available".
  The context has that text with `--yolo`.
- `/workspace` is not the local folder. The model claims a file only
  after `Exit 0`.

Decision for the new body: keep it. Luna selects `report` in each trial
of each arm with the skill. The route row holds the body, so the model
receives it in its first request. Each cell is the total of six pairs of
three tasks. `Calls` counts model calls and Luna calls.

| Run | Grant | Body | Build | Correct | Files | Command with the correct ID | Calls | Input tokens | Cost USD | Eight calls or fewer | Failed calls |
| --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `report-v3-yolo-20261216-054837-b4285660` | `--yolo` | Old | `72503096` | 18 of 18 | 18 of 18 | 15 of 18 | 203 | 460,041 | 0.3681 | 0 of 18 | 10 |
| | | Third text | `72503096` | 18 of 18 | 18 of 18 | 0 of 18 | 140 | 184,240 | 0.2053 | 15 of 18 | 0 |
| `report-v3-none-20261216-054838-e7bd50cb` | None | Old | `72503096` | 18 of 18 | 0 | 18 of 18 | 198 | 394,171 | 0.4172 | 2 of 18 | 22 |
| | | Third text | `72503096` | 18 of 18 | 0 | 18 of 18 | 131 | 156,003 | 0.2414 | 17 of 18 | 16 |
| `report-v4-none-20261216-055746-cf9c418f` | None | Third text | `72503096` | 18 of 18 | 0 | 18 of 18 | 132 | 158,364 | 0.2472 | 14 of 18 | 7 |
| | | Fourth text | `72503096` | 18 of 18 | 0 | 18 of 18 | 112 | 122,870 | 0.2199 | 18 of 18 | 0 |
| `report-final-yolo-20261216-061014-2315d6b8` | `--yolo` | Old | `72503096` | 18 of 18 | 18 of 18 | 15 of 18 | 213 | 475,383 | 0.3773 | 0 of 18 | 12 |
| | | New body | `96798bb7` | 18 of 18 | 18 of 18 | 18 of 18 | 133 | 172,792 | 0.2038 | 18 of 18 | 0 |
| `report-final-none-20261216-061014-1e081eaf` | None | Old | `72503096` | 18 of 18 | 0 | 18 of 18 | 187 | 386,499 | 0.4049 | 6 of 18 | 20 |
| | | New body | `96798bb7` | 18 of 18 | 0 | 18 of 18 | 118 | 133,629 | 0.2262 | 18 of 18 | 1 |

- The third and the fourth text ran through a wrapper on the build
  `72503096`. The last two runs use the build `96798bb7` with the body
  that it ships. Each exported file is equal to the saved artifact: 36
  of 36 in each run with `--yolo`.
- On the shipped build, the new body needs 38 percent fewer calls with
  `--yolo` and 37 percent fewer without a grant. The input is 64 and 65
  percent lower. The cost is 46 and 44 percent lower. The time for 18
  trials falls from 300 to 192 seconds and from 278 to 172 seconds.
- The target of the plan is eight calls or fewer. The new body meets it
  in 18 of 18 trials on each path. The old body meets it in 0 of 18 and
  6 of 18 trials.
- The third text says "if commands are blocked, give that command".
  Without a grant, the model still tried the command in 7 to 14 trials of
  18. The call was denied with `start chat with walnut --allow-local`.
  The fourth text names the text of the context. No trial of the fourth
  text tried the command.
- The old body caused `no such table: expenses` in 22 of 24 trials of
  the expenses task in four runs. The new body caused no such call.
- False claims of an export: 0 in 108 trials of the new texts and in 100
  trials of the old body. Without the skill, 2 of 24 trials made a false
  claim. I read each answer that the pattern marked.
- The workspace version is 18. The old
  body is in `sql/previous-defaults.json`. `upgrade-from-17` is new. Its
  fixture `schema-17.db` is from the build `fc53496c`. The upgrade matrix
  passes from eleven sources. It replaces the old body and keeps an
  edited body.
- The nine runs cost 4.09 dollars.

Remaining risks:

- The model writes the numbers of the `reads` result into the Markdown
  text. A wrong digit is possible. All 236 reports of the nine runs are
  correct, and the review compares the draft with the results.
- The export with `--yolo` needs `walnut` on `PATH`. The command on
  `PATH` must be the build of the session.
- The example of the `spreadsheets` skill also names a table `expenses`.
  Luna selected that skill in 48 saved trials of the `expenses` and
  `ledger` tasks in two live paired runs (`agents-20261216-041623-0a92d186`
  and `agents-20261216-044552-df58abbe`). Each trial read `_inputs` and
  used `input_1_1`. None ran the example, because the body starts with
  the query on `_inputs`. No change is needed.

### A command of a session receives its workspace

- Defect: the `command` tool starts a child process with the environment
  of Walnut. The path of `--db PATH` is in the process only. A child
  `walnut` command then opens the default workspace `~/.walnut.db`. It
  creates or upgrades that workspace, and it does not find the artifacts
  of the session. The `report` skill needs `walnut export ID PATH` in a
  session with approval for commands.
- Change: `command()` in `src/local.rs` sets `WALNUT_DB` to the path that
  `store::location()` returns. That is the path of `--db`, of
  `WALNUT_DB`, or the default.
- Check: `smoke/cases/command-workspace` starts a session with `--db` and
  without `WALNUT_DB`. The model calls
  `request('command', {'argv': [BINARY, 'sql', 'select note from marker']})`.
  The table `marker` is in the workspace of the session. On the build
  `001183e3`, the result is `Exit 0` and `parent workspace`. On the build
  `fc53496c`, the child creates a workspace in the home folder and
  reports `no such table: marker`.
- The smoke runner has two additions for this case. The key `db_flag`
  passes `--db` and removes `WALNUT_DB`. Each case removes an exported
  `WALNUT_DB`, so that the variable cannot change the workspace of a
  case. The text `$BINARY` in a reply is the binary under test, because
  `walnut` on `PATH` is the installed build.
- Check of the runner: with `WALNUT_DB` set to
  `/tmp/wal-cache/should-not-be-used.db`, `python3 smoke/run.py` passes
  16 of 16 cases. That file is not created.
- The detached daemon of CPython had the same defect. The repair is in
  [help and the daemon](#help-and-the-daemon-before-the-workspace-opens).

### Static build of the new source

- Command: `cargo build --release --locked --target
  x86_64-unknown-linux-musl` with `CC_x86_64_unknown_linux_musl=musl-gcc`
  and `CARGO_TARGET_DIR=target/portable` in the worktree. The first build
  takes 6 minutes and 50 seconds. The folder uses 1.3 GB.
- The binary is a position-independent executable with static linkage. It
  has 27 MB. Its digest is `1c3a43361e896bdb…`. A copy is
  `/tmp/wal-cache/walnut-static`. It contains the new text of `report` and
  workspace version 18.
- Checks on this host: 16 of 16 smoke cases, 6 of 6 races in
  `benchmark/branch_keys.py`, and the recovery check in three modes.
- Checks in the image `ubuntu:22.04` with glibc 2.35, through Docker:
  - `walnut --help`, `walnut sql "select 1"` and `walnut info` work. `info`
    reports "Schema 18 (supported 18)".
  - A Python tool downloads the CPython runtime and runs. The turn takes
    15 seconds. The result is `5`.
  - SIGINT during a model request gives exit code 130 and the reply
    `interrupted · use walnut run --session sig --resume`. `--resume`
    completes the turn.
- The script is `/tmp/wal-cache/static-container.py`. It uses the fake
  provider of the smoke suite. The model traffic goes to the host.
- A second static build has the benchmark transport
  (`--features benchmark`). Its digest is `3cddd41303e1319b…`. A copy is
  `/tmp/wal-cache/walnut-static-bench`. The recorded case `finance`
  passes in the modes solo, natural and team. Calls and tokens are equal
  to those of the build `72503096`: `python3 benchmark/run.py --native
  /tmp/wal-cache/walnut-static-bench --case finance`.
- Update of 2026-12-16 at 08:22 UTC. Both static builds are from the
  source of `cf7d63a` now. They have the four message repairs, the help
  before the workspace opens, and the next steps of the Python errors.
  See [the state on this machine](#state-on-this-machine).
- Open: Git in Bubblewrap and the steps of the guide need an image with
  Git and Bubblewrap. The plain image has neither. No artifact is
  published.

### Item 17: the messages that stop a reader

The [guide checks](guide-checks.md#open-questions) list seven messages,
and the plan names four candidates. The first step of the item is a
count in fresh tasks. I read the tool results of the 404 saved
workspaces under `benchmark/.runs/` on 2026-12-16.

| Message in a tool result | Trials | State |
| --- | ---: | --- |
| `no such table: expenses` | 27 | Repaired by the new body of `report` in `30a515c`. |
| `start chat with walnut --allow-local` | 22 | The message names the next step. |
| `host_call denied by capability policy` | 12 | Repaired in `76ded6c`. The message ends with the flag to add. [The record](#three-python-errors-name-the-next-step). |
| `Invalid column type Null at index: 0, name: ?1->>'artifact_id'` | 4 | Repaired below. |
| `No module named '_sqlite3'` | 3 | Repaired in `76ded6c`. The result names `host()` for SQL. |
| `No such file or directory (os error 2)` | 1 | The file was not named. Repaired below. |

The other errors in the trials name the next step. Many hits of the
count are source text of the files task, not errors.

I reproduced each message of the guide and of the plan, and four more
errors that I met in the same session. Each row is on the build
`ab1e1a6e62e3430a…`.

| Message | Change | Reproduction and recovery |
| --- | --- | --- |
| `cannot open workspace "PATH": unable to open database file: PATH` | `9174161` | `walnut --db missing/x.db sql "select 1"`. Create the folder, and the same command creates the workspace. |
| `cannot open workspace "PATH". The file or its folder is read only. Make it writable, or copy the workspace to a writable folder` | New | A workspace in a folder with mode 555. `select 1` stops with the message. Make the folder writable, and the command runs. |
| `cannot open workspace "PATH". The file is not a Walnut workspace. Check the path of --db and WALNUT_DB` | New | A text file as the path of `--db`. `sql`, `run` and `info` each name the file. |
| `unknown option "--NAME". Run walnut --help-all` | `9174161` | `walnut --bogus`. `walnut --help-all` exits with 0. |
| `Python stopped at the time limit of 30 seconds. SQL changes before the stop stay. Split the work into smaller calls` | `1cd3299` | The case "time limit keeps SQL" in `benchmark/messages.py`. |
| `webhook payload needs a nonempty url field` | `9174161` | `walnut sql "insert into outbox(kind,payload) values('webhook','{}')"`, then `walnut deliver`. With a `url` in the payload, `deliver` passes that check. |
| `cannot read PATH: No such file or directory (os error 2)` | New | `walnut import missing.csv`. An existing file imports. |
| `read_artifact needs artifact_id. List the IDs with request('list_artifacts', {})` | New | `request('read_artifact', {'id': 1})`. With `artifact_id`, the call returns the text of the artifact. |
| `unknown setting NAME; use one of …` | New for a read, `9174161` for a change | `walnut config nosuch`. A known key prints its value. |

The four new messages are in `1c37269` (`read_artifact`), `1ce6618`
(import), `a1c393b` (workspace) and `47bbdb9` (setting). Each commit
holds its smoke case. The guide lists each message in its
troubleshooting table.

- A denied table has one message now. The texts `not authorized` and
  `is prohibited` are not in the source.
- The fake provider gives each call the ID `step`. Walnut refuses a
  second local call with an ID that it recorded in the turn. A case
  with two commands needs the key `id` in each reply.
- `walnut "prompt"` does not print a line that starts with `effort:`.
- `walnut schedule retry ID` keeps its message `no failed team schedule
  with that ID`. No task met it, and the README describes the command.

Remaining observations of the same session:

- `host()` needs a grant of `local` or `ask`. The repair needs a script
  that runs in Python. It is in
  [three Python errors](#three-python-errors-name-the-next-step).
- An unknown first word starts a chat with that text. I typed
  `walnut confg model x`. The process waited for input of the next
  message. Its workspace log has no row, so no model call ran. Redirect
  the input from `/dev/null` in each script that calls Walnut.
- `walnut mcp --bogus` prints the usage of `mcp` and does not name the
  option. `walnut backup --bogus` writes a backup to a file of that name.
  `walnut restore --bogus` reads that file before it changes anything. An
  empty workspace gives `no workspace file at --bogus`. A workspace with
  data asks for a confirmation first. A call without a terminal ends with
  `workspace change requires interactive confirmation` and writes no
  backup. Checked again on 2026-12-16.
- `walnut wasm` and `walnut mcp` opened the workspace before they read
  the arguments. A call with `--help` also opened it. See
  [the incident](#upgrade-of-the-live-workspace-by-mistake). The repair
  is in `9e2a94c`.

### Help and the daemon before the workspace opens

- Defect: `walnut fs` and `walnut wasm` opened the workspace before they
  read the arguments. `walnut mcp` and `walnut team` printed their help
  after the open. A call with `--help` from a development build created
  or upgraded the default workspace. This caused
  [the incident](#upgrade-of-the-live-workspace-by-mistake).
- Change in `9e2a94c`: a help token in the position of a command makes
  the command print its usage line and exit with code 0. The tokens are
  `-h`, `--help` and `help`. `wasm::cli::help` in `src/wasm/cli.rs`
  selects the line before `store::open()` runs. `walnut mcp --help` and
  `walnut team --help` also print before the open. Each usage line is
  one constant that the usage error and the help share.
- A help token in the position of data keeps its meaning.
  `walnut fs write notes.txt --help` writes the text `--help`.
- Result on the build `e9d9806e75288dc2…`: nine help calls print their
  line. The path of `--db` is not created. On the build
  `ab1e1a6e62e3430a…`, that file exists after the calls, and six calls
  exit with code 1.
- Check: `smoke/cases/help-without-workspace` runs the nine calls in a
  child command. `walnut wasm install-pkg --help` on the old build gave
  `No such file or directory (os error 2)`, because it read `--help` as
  the name of a package.
- Defect: `walnut --db PATH wasm daemon start` started the daemon
  without `--db`. The daemon opened the default workspace.
- Change in `a358504`: the started process receives `WALNUT_DB` with the
  path that `store::location()` returns. That is the rule for a child
  command.
- Check: `smoke/cases/daemon-keeps-workspace` starts and stops the
  daemon with `--db d.db` and without `WALNUT_DB`. The socket is in the
  folder of the case, so the daemon of a person is not touched. The
  file `$HOME/.walnut.db` is not created. On the build `ab1e1a6e…`, the
  daemon created it.
- Remaining risk: the other command groups still open the workspace
  before they print a usage error. One example is `walnut import` with
  a missing file. The upgrade on open writes a managed backup.
- Keep or revert: keep both changes. Each has a smoke case that fails on
  the build before it.

### Three Python errors name the next step

- A Python script without a grant that called `host()` got
  `RuntimeError: host_call denied by capability policy`. The message
  named no next step. Twelve saved trials contain it.
- Change in `76ded6c`: the message is now
  `host_call denied by capability policy. Start a chat with walnut
  --allow-local`. After the owner declines the access, the message is
  `local access declined for this turn`. That is the text of the tools.
- `import sqlite3` gave `ModuleNotFoundError: No module named
  '_sqlite3'` in three saved trials. The worker of Python adds one line
  now: `The Python runtime has no sqlite3 module. Read the workspace
  with host('reads', {'code': SQL}), or change it with host('sql',
  {'code': SQL}).`
- A destructive statement through `host('sql', …)` without the grant
  gave `SQL write denied by capability policy`. The message now ends
  with `Start a new turn with --allow-destructive`. `reads_only` of the
  kernel is always false, so the missing grant is the only cause.
- The smoke runner runs a case with `"python": true` only when the
  CPython runtime is installed. It looks in `WALNUT_CPYTHON_WASM` and in
  `~/.cache/walnut/cpython-wasi`, and it passes the folder to the case.
  Without a runtime, the runner prints `skip` and counts no failure.
  CI has no runtime, so the three cases run only on a machine with the
  runtime.
- Cases: `host-denied-next-step`, `python-sqlite-hint` and
  `sql-write-denied-next-step`. Each fails on the build `ab1e1a6e…` and
  passes on the build `e9d9806e…`. `benchmark/messages.py` has the three
  messages and passes 31 of 31.
- The guide lists the three messages in its troubleshooting table.
- Open: a declined `host()` call has no smoke case, because a decline
  needs a person in an interactive chat.
- Keep or revert: keep. Each message names a next step that the
  existing code accepts.

### Other session in the same folder

The first version of this change was in the working tree of
`/home/agent/wal`. At 02:25 local time, a second session created the
branch `sdlc-gates`. At 02:37, it committed `937692a` with the title
"Add a CI gate for format, lints and build". That commit includes this
change in `sql/respond.sql`, `src/model.rs`, `README.md` and
`docs/index.html`. Its message does not mention the change. I did not
change that commit. I work in the worktree
`/home/agent/wal-wt/request-cache` on the branch `request-cache`.

The second session then added a CI step and the smoke framework in
`1b043db`, `8d62654` and `3d04c90`. `AGENTS.md` now requires a smoke case
for each behavior change, and CI runs `python3 smoke/run.py`. The branch
`request-cache` now starts at `3d04c90`. The prefix check uses the fake
provider in `smoke/fake_provider.py`. The runner `smoke/run.py` accepts
a `session` key for a turn, so that two turns of a case share one
session.

### Item 10: a restart between the children and the parent

- **Question**: a restart between the last child transition and the end
  of the parent must leave one `end` for the parent, with the outcomes
  of its children. See
  [item 10](improvement-plan.md#10-end-the-parent-when-all-children-fail).
- **Scripted checks**: `benchmark/team.py` passes 32 of 32 checks on the
  packaged executable `c69d8708…`.
  - `restart-one-end`, `restart-usage` and `restart-idle`: two children
    fail three times each. The parent is stopped at a request after the
    two failures. A resume writes one `end`, and each child keeps its
    three usage rows. A third resume returns exit code 2 and changes
    nothing.
  - `crash-retry` and `crash-child`: the parent is killed while a child
    is active. A resume after the lease gives one child result and one
    parent result.
  - `sibling-waits` and `sibling-ends`: the parent waits for a child
    that is held at the model. It ends once after the release.
  - `mixed-result`, `fail-parent`, `cancel-parent` and `budget-parent`:
    the parent ends once after a failed, a cancelled, and an exhausted
    child.
- **Live method**: two runs on the packaged executable with
  `gpt-6.2-sol`, a lease of 20 seconds, a new workspace, and a loopback
  server. The task asks for two delegated agents and a summary of 300
  words. The server held the first request of the parent after the
  results of its two children. I stopped the process with SIGKILL,
  waited until the lease of the parent ended, and ran `--resume`.

| Run | Before the stop | Stop after | `end` rows then | `--resume` | `end` rows at the end | Calls | Tokens | Dollars |
| --- | --- | ---: | --- | --- | ---: | ---: | ---: | ---: |
| `both` | two children, each with a result | 19.0 s | one for each child, none for the parent | 13.4 s, exit 0, `ok` | one in each of the three sessions | 19 | 35,479 | 0.04 |
| `mixed` | two children, each with a result; `notes.md` does not exist | 18.0 s | one for each child, none for the parent | 40.1 s, exit 0, `ok` | one in each of the three sessions | 24 | 74,740 | 0.09 |

- **Results**:
  - The parent wrote one `end` after each resume and none before it.
  - The lease of the parent was 19.9 and 19.7 seconds ahead after the
    stop. The resume began after it ended.
  - Each run has one usage row for each answered call: 19 of 19 and 24
    of 24. The stopped request has no row, and no row is a copy.
  - Each task has the state `done` with zero failed attempts. No child
    started after the resume.
  - A second `--resume` returned exit code 2 with `no open turn for this
    session`.
  - Each answer agrees with the sources. In `mixed`, the second child
    read `policy.md` and got "No such file or directory" for `notes.md`.
    Its task is `done`, and the answer names `walnut-2` as the agent
    that could not finish.
- **Turn 133**: the missing end of that turn is not reproduced. One
  cause is plausible and is repaired in `fd730fa`: a blank, refused, or
  incomplete reply left the turn open with no `error` row. See
  [the defects](guide-checks.md#defects-that-the-checks-found).
- **Limits**: both live restarts came after the two children ended. A
  stop while a child is active has only the scripted checks
  `crash-retry` and `crash-child`.
- **State**: each condition of the item has a passing check. The cause
  of turn 133 stays unknown.

### Item 13: the second full draft

- **Question**: `sql/history.sql:36` asks for a complete standalone
  replacement at each revision. A list of replacements could cost less
  and keep the verified parts of the first draft. See
  [item 13](improvement-plan.md#13-avoid-the-second-full-draft).
- **Method**: 21 live runs on the packaged executable with
  `gpt-6.2-sol` and `gpt-6-luna`. Each run had a new workspace, a copy
  of three tariff files, and a loopback server. The files have three
  disagreements:
  - The overweight surcharge is 4000 in `rates.csv` and `45.00` in
    `policy.md`.
  - `policy.md` makes a Returns Label free within 30 days. `rates.csv`
    has a `free_days` column with 10 and 7 days.
  - Iceland is in zone 4 in `zones.csv`. `policy.md` bills it as zone 3.

  The task asks for two delegated agents and an onboarding report of at
  least 6,000 characters with the file name of each fact. The server
  changed one part of the flow in each arm:
  - `current`: no change.
  - `reconcile`: a developer rule asks the two agents to name each
    disagreement with both sources.
  - `reconciled`: variant one. The task names a third agent that reads
    all three files and resolves the disagreements.
  - `replacements`: variant two. The revision message asks for a JSON
    array of `find` and `replace` items. The server applies the list to
    the last draft and returns the new text as the reply. A passage
    that does not occur exactly once makes the server send the original
    request, so the model writes a complete draft.
- **Fact check**: a script compares each draft and each final report
  with the sources. It checks each cell of a table of services and each
  zone next to a country code. It lists each number that no source
  holds. I read each listed number and the final paragraph of each
  changed draft.

| Run | Wall seconds | Children seconds | Draft seconds | Revision | Revision seconds | Output tokens of the revision | Calls | Tokens | Dollars |
| --- | ---: | --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| `current-1` | 81.4 | 11.0 | 32.2 | complete draft | 33.8 | 3,001 | 17 | 43,304 | 0.0988 |
| `current-2` | 90.3 | 12.9 | 36.7 | complete draft | 36.1 | 2,992 | 18 | 48,555 | 0.1054 |
| `current-3` | 94.3 | 18.3 | 36.6 | complete draft | 35.0 | 3,077 | 19 | 51,970 | 0.1067 |
| `reconcile-1` | 136.4 | 20.5 | 37.9 | two complete drafts | 73.3 | 6,087 | 18 | 59,822 | 0.1591 |
| `reconcile-2` | 96.7 | 23.7 | 33.0 | complete draft | 35.8 | 3,185 | 21 | 57,106 | 0.1183 |
| `reconcile-3` | 90.2 | 11.0 | 37.6 | complete draft | 37.6 | 3,333 | 18 | 46,394 | 0.1057 |
| `reconciled-1` | 180.6 | 17.6, then 51.9 | 35.1 | list | 16.0 | 982 | 37 | 180,814 | 0.2393 |
| `reconciled-2` | 181.9 | 15.0, then 35.2 | 39.5 | list | 13.0 | 707 | 37 | 184,203 | 0.2328 |
| `reconciled-3` | 194.0 | 20.2, then 35.7 | 40.7 | list, after 32.3 s of tool calls | 16.9 | 1,123 | 32 | 180,602 | 0.2752 |
| `reconciled-4` | 200.3 | 26.8, then 56.4 | 40.6 | none | 0 | 0 | 43 | 187,590 | 0.2592 |
| `reconciled-5` | 143.0 | 12.0, then 30.5 | 32.5 | complete draft | 37.0 | 3,254 | 25 | 96,245 | 0.1867 |
| `reconciled-6` | 170.9 | 16.7, then 72.2 | 41.1 | none | 0 | 0 | 28 | 107,737 | 0.2035 |
| `replacements-1` | 52.6 | 15.9 | 33.1 | none | 0 | 0 | 17 | 37,226 | 0.0727 |
| `replacements-3` | 56.9 | 12.3 | 39.4 | none | 0 | 0 | 16 | 33,549 | 0.0680 |
| `replacements-4` | 68.8 | 20.2 | 38.7 | list | 4.7 | 280 | 20 | 49,553 | 0.0877 |
| `replacements-5` | 88.7 | 21.2 | 41.7 | two lists | 9.4 | 522 | 19 | 55,454 | 0.0989 |
| `replacements-6` | 64.7 | 19.3 | 34.9 | list | 4.9 | 368 | 17 | 42,030 | 0.0765 |
| `replacements-7` | 108.8 | 13.1 | 43.4 | list, after four replies with tool calls | 29.0 | 2,155 | 23 | 84,024 | 0.1438 |
| `replacements-8` | 68.1 | 11.6 | 39.4 | two lists | 11.0 | 645 | 16 | 48,784 | 0.0940 |
| `replacements-9` | 55.4 | 12.3 | 35.4 | list | 2.4 | 136 | 18 | 46,965 | 0.0820 |

- **Results**:
  - Fact errors: zero. I read each first draft and each final report
    of the 20 valid runs against the sources. The script found no wrong
    table cell in 41 documents with 32 cells each. Its nine flags on the
    billing zone of Iceland are false. It listed 156 numbers that no
    source holds. Each is a correct derived number, a count, a line
    number, or a date.
  - Current flow (3 runs): median 90.3 seconds, 18 calls, 48,555 tokens,
    and 0.105 dollars. The review asks for a revision in 3 of 3 runs.
    The complete second draft takes 33.8 to 36.1 seconds and about
    3,000 output tokens, as much as the first draft. It keeps about half
    of the words (similarity 0.46 to 0.51) and changes no fact.
  - Variant one (3 runs): median 170.9 seconds, 28 calls, 107,737
    tokens, and 0.204 dollars. Time is 1.9 times and tokens are 2.2
    times the current flow. The parent reads three reports through 7 to
    15 tool calls in 30 to 75 seconds before the draft. Each report
    names the three disagreements with both sources. The review asks for
    no revision in 2 runs and for a complete draft in 1 run.
  - Variant two (8 runs): median 66.4 seconds, 17.5 calls, 47,875
    tokens, and 0.085 dollars. Time is 26 percent less. The review asks
    for no revision in 2 runs. A list follows in 5 runs: 2.4 to 11.0
    seconds and 136 to 645 output tokens. The final text keeps 0.92 to
    1.0 of its words.
  - Both variants (3 runs): median 181.9 seconds and 180,814 tokens.
    Each report names the three disagreements. The list takes 13.0 to
    16.9 seconds and 707 to 1,123 output tokens.
  - Developer rule (3 runs): 90.2 to 136.4 seconds and 46,394 to 59,822
    tokens. One run has two revisions. The change is small.
  - The 21 runs made 475 calls with 1,677,487 tokens for 2.88 dollars.
- **Failed run**: `replacements-2` is excluded. The server encoded the
  reply twice, and Walnut reported `missing model output`. The run costs
  0.07 dollars and writes no final report.
- **Decision by the rule of the plan**: the fact errors do not rise in
  either variant. Variant one raises time and tokens, so it does not
  stay. Variant two lowers the time and keeps the tokens, so it stays.
  The runtime implements it. See
  [variant two](#item-13-variant-two-a-list-of-changes-in-the-runtime).
- **Observations for an implementation**:
  - The model can answer a revision request with tool calls. In
    `replacements-7`, four replies in 2 to 3 seconds had no list, and
    each came with a tool call. The fifth reply held a list of 7 edits.
    The five replies took 29.0 seconds and 2,155 output tokens.
  - A list fails when a passage occurs zero times or more than once.
    The server sent the original request then. Step 3 of the item asks
    for the same fallback.
  - The review of the first draft gave the flags `unsupported`,
    `continue`, `conflict`, and `incomplete`. Each first draft was
    correct. The runs show the cost for a correct draft only. They do
    not show how a list repairs a draft with an error.
  - The report of `reconciled-4` ends with the evidence IDs of its child
    sessions. I did not check whether a reader can resolve them in the
    journal of the parent.
- **Consequence**: the change is in `sql/history.sql` and in the path
  of a revision. It needs a new candidate and a repeat of the release
  checks. See [the checks of the release](guide-checks.md).

### Item 13, variant two: a list of changes in the runtime

- **Change** (2026-12-16):
  - `sql/history.sql` changes the message after a flag of Luna. The
    first `revision` row of a turn asks for a JSON array of changes.
    Each item has the keys `find` and `replace`. The second `revision`
    row asks for a complete standalone replacement. That text did not
    change.
  - `decisions::apply` applies the list to the draft. Each passage must
    occur one time in the draft. Two items must not overlap. The list
    must have at least one item.
  - `runtime::step` writes an `edits` row in one transaction and makes
    no network call in it. The row holds `{"edits": N, "text": …}` or
    `{"error": reason}`.
  - After an applied list, Luna checks the new text with the
    `incomplete` question. The turn makes no model request between the
    list and that check. After an error, the history asks for a complete
    second draft.
  - A resumed turn continues with the stored text, also after an
    `error` row.
  - A compaction after the flag and before the list ends the wait for a
    list. The transaction of the `summary` row writes an `edits` row
    with an error in the same turn. The history then asks for a
    complete second draft.
- **Differences from step 3 of the plan**:
  1. There is no threshold of 6,000 characters. Each first flag of a
     turn asks for a list. One rule is simpler, and a list keeps each
     passage that the model does not change.
  2. Rust applies the list. SQL can apply it, but the reasons for a
     refusal are clearer in one function of 55 lines.
  3. The list is not bound to a digest of the draft. The runtime reads
     the draft from the journal, so the list cannot refer to another
     draft.
- **Checks**: the smoke suite passes 40 of 40 cases.
  - `edits-reject` has 11 turns in one session. The first turn applies
    two items that are out of order. The other turns give a passage
    that occurs zero times, a passage that occurs two times, two items
    that overlap, a reply without a list, an item without `replace`, an
    item without `find`, an empty `find`, and an empty list. Each turn
    then ends with the complete second draft.
  - `edits-second-flag` applies a list, gets a second flag, and ends
    with the complete second draft.
  - `edits-resume` stops the turn with Ctrl+C during the check of Luna.
    The resumed turn ends with the stored text and makes no model
    request.
  - `edits-compacted` compacts the history after the flag. The journal
    holds the error in an `edits` row, and the turn ends with a complete
    second draft.
  - `review-flags-missing` and `review-flags-contradiction` return a
    list now. The check of Luna reads the new text.
  - `smoke/fake_provider.py` accepts `pause` in a reply to a decision.
- **Measurement with the live model** (2026-12-19): six runs on the
  candidate `7e0528ab…` of `a7effa8` and six on the installed program
  `a628fd2…`, in the order old, new, old, new. The median falls from
  85.7 to 53.8 seconds and from 0.1157 to 0.0787 dollars. The median
  count of calls falls from 19 to 17. Walnut applied a list in five
  turns of six. One of them got a second flag and a complete second
  draft. The twelve reports have no wrong fact. The same measurement on
  `c06bcaa8…` of `d9221c7` on 2026-12-16 gave 90.9 against 55.1
  seconds. See [the live checks](guide-checks.md#live-checks-on-a7effa8).
- **Defects in the check scripts**: `benchmark/skills.py` and
  `benchmark/authorization.py` needed a change. See
  [the record](guide-checks.md#two-defects-in-check-scripts).
- **The sign-in check at a real provider** (2026-12-20): the run at
  Notion found two defects in `benchmark/authorization.py`. Commit
  `927e86f` repairs them. See
  [the record](guide-checks.md#the-second-attempt-with-a-real-provider).

## State on this machine

Checked on 2026-12-16 at 00:50 UTC. The list after this paragraph has
the later changes.

- Commits `9174161`, `5c4f84e` and `392fd22` are on `main` and pushed.
  The repairs are in the local commits `1cd3299` and `c1c0ae4`. They are
  not pushed. This note is in the commit after them.
- `~/.local/bin/walnut` links to `target/release/walnut`. That file is
  the release build of `1cd3299` (`cargo build --release --locked`,
  00:32 UTC). Its digest is `2e7e0b866931ed86…`. It writes workspace
  version 16.
- The live workspace `~/.walnut.db` is at version 16. I created it at
  version 15 at 22:39 UTC on 2026-12-15. I upgraded it to 16 at 00:50
  UTC on 2026-12-16 with `walnut sql "select 1"`. It has no rows, and
  its integrity check passes. Two managed backups exist:
  - `~/.walnut.db.backups/20261215-223918-322979654.db` is the old
    workspace. It was at version 10, with 40 conversations, 3 custom
    skills, and 3 artifacts. `walnut restore 20261215-223918-322979654`
    brings it back.
  - `~/.walnut.db.backups/20261216-005019-281379432.db` is the new
    workspace at version 15, before the upgrade.
- The workspace has the default model and the default effort mode. The
  old workspace used the model `gpt-6.3-astra` and the fixed effort
  mode. Set them again with `walnut config model gpt-6.3-astra` and
  `walnut config effort_mode fixed`.
- Four checks passed on the installed build: the message check in 27 of
  27 cases, the [recovery check](../benchmark/recovery.py), the offline
  WebAssembly suites, and the upgrade matrix in 78 checks. The script of
  the matrix is `benchmark/upgrade.py` in the repository since
  2026-12-16. It needs the old builds in `/tmp/tmp.ejXQzHonRl` and
  `/tmp/wal-fix-checks/walnut-v15`.
- The static build in `target/portable/…` and the copy
  `target/plan-recovery` are from 2026-12-15 at 22:30 UTC. They are
  older than the repairs. I did not build the static build again. The
  copy is deleted. See [State on this machine](#state-on-this-machine).
- A chat without a row in `_turn_roots` is not continued and not
  recalled. The old workspace in the backup has 40 such chats. The loss
  of continuation and of recall for those chats is an open decision.
- The run folders of the paired runs are under `benchmark/.runs/` on
  this machine. Git ignores that folder. The log of the wording
  experiment is `benchmark/.runs/wording-20261216.log`. The answers of
  that experiment and of the test of the shortlist are in
  `benchmark/.runs/experiment-answers-20261216.tgz`.
- `target/plan-*` held eight files of 431 MB each and one build of
  26 MB. I deleted them on 2026-12-16. The folder `/tmp/tmp.ejXQzHonRl`
  holds 1.1 GB of builds of the old tags. The disk is 90 percent full.

Later changes, checked on 2026-12-16 at 01:55 UTC:

- `main` is at `9101327` and in sync with `origin/main`. The folder
  `/home/agent/wal` is on the branch `sdlc-gates` at `937692a`. A second
  session works there. I do not write to that folder.
- My work is in the worktree `/home/agent/wal-wt/request-cache` on the
  branch `request-cache`. The branch starts at `937692a`.
- `~/.local/bin/walnut` links to `target/release/walnut` in
  `/home/agent/wal`. That file is now the build `88c20f4a97364fd1…` with
  the cache change. The second session built it again at 02:36 local
  time with the same bytes. It writes workspace version 16.
- `/tmp/wal-cache/walnut-before-cache` is a copy of the build
  `2e7e0b86…`. The paired runs use such copies, because two sessions
  build in the same folder.
- The scripts for the cache checks are in `/tmp/wal-cache/`. The folder
  `/tmp/wal-cache/p1` and `p3` hold the saved request bodies of two
  research trials.

Later changes, checked on 2026-12-16 at 02:43 UTC:

- `sdlc-gates` is at `3d04c90`. The branch `request-cache` now starts
  there. It holds the repair of the compaction request and of the live
  benchmark runner.
- `~/.local/bin/walnut` still links to the build `88c20f4a` in
  `/home/agent/wal/target`. That build has the defect of the compaction
  request. The repair is not in that folder.
- The worktree `/home/agent/wal-wt/request-cache` holds the repaired
  build `d333ec1b1a9e7f55…` in `target/release/walnut`. Format, lint,
  build, 8 smoke cases and 54 prefix checks pass there.
- `/tmp/wal-cache/walnut-bench-request-cache` is the benchmark build of
  the same source (`7d6dcdd80d6a6983…`). It includes the benchmark
  transport.
- `/tmp/wal-cache/c1` holds the saved request bodies of the real run
  with three compactions. `/tmp/wal-cache/mock-solo` and `mock-pooled`
  hold the bodies that the repaired runner sent to the stand-in.
- The second session ran `agents-20261216-030649-a48475f8` with the
  build `88c20f4a`. The disk is 93 percent full with 14 GB free.

Later changes, checked on 2026-12-16 at 04:03 UTC:

- `sdlc-gates` is still at `3d04c90`. The branch `request-cache` holds the
  two repairs in `c57f464` and `ca47399`, the review change in `b90652e`,
  and the interrupt of `walnut run` in the commit after it. Nothing of
  this is pushed.
- `~/.local/bin/walnut` still links to the build `88c20f4a` in
  `/home/agent/wal/target`. That build has the defect of the compaction
  request. It does not have the review change.
- The worktree `/home/agent/wal-wt/request-cache` holds the build
  `fc53496cf257f2d6…` in `target/release/walnut`. It writes workspace
  version 17. The build before the interrupt change is the copy
  `walnut-review` (`49e3eb66…`).
- `/tmp/wal-cache/walnut-bench-review` is the benchmark build of the same
  source (`725030967e703f92…`). `walnut-bench-request-cache`
  (`7d6dcdd8…`) is the baseline of the paired runs.
  `walnut-before-review` (`d333ec1b…`) is the build before the review
  change. It writes version 16. `smoke/fixtures/schema-16.db` comes from
  it.
- The live workspace `~/.walnut.db` is at version 16 and has no journal
  rows. A build with version 17 makes a backup when it opens the
  workspace.
- The scripts and the logs of the review checks are in `/tmp/wal-cache/`:
  `paired-review.py`, `evidence-rule.py`, `luna-eval2.py` to
  `luna-eval5.py`, `luna-set2.json`, `upgrade-check.py`, `loop-check.py`,
  `interrupt-check.py`, `interrupt-tool.py`, `checks-review.log` and
  `checks-interrupt-2.log`. None of them is in the repository.
- The disk is 93 percent full with 15 GB free. `/home/agent/wal/target`
  uses 15 GB.

Later changes, checked on 2026-12-16 at 05:30 UTC:

- `sdlc-gates` is still at `3d04c90`, and `main` is at `9101327`. The
  branch `request-cache` holds seven commits on `3d04c90`: `c57f464`,
  `ca47399`, `b90652e`, `0066d2f`, `0addb57`, `7601798` and
  `30a515c`. This note is in the commit after them. Nothing of the
  branch is pushed.
- `~/.local/bin/walnut` still links to the build `88c20f4a` in
  `/home/agent/wal/target`. That build has the defect of the compaction
  request. It does not have the review change, the interrupt, the
  workspace path of a child command or the new text of `report`.
- The worktree `/home/agent/wal-wt/request-cache` holds the build
  `96798bb7abccab56…` in `target/release/walnut`. It writes workspace
  version 18. These checks pass on it: format, lint, build, 16 of 16
  smoke cases, the upgrade matrix from eleven sources, 6 of 6 races in
  `benchmark/branch_keys.py`, the recovery check in three modes, 27 of 27
  messages and 54 of 54 prefixes.
- Copies of builds are in `/tmp/wal-cache/`: `walnut-report`
  (`96798bb7…`, the final build), `walnut-interrupt` (`fc53496c…`,
  version 17, the source of `smoke/fixtures/schema-17.db`),
  `walnut-review` (`49e3eb66…`) and `walnut-bench-review`
  (`72503096…`, benchmark build with the old text of `report`).
- The static builds of the final source are `walnut-static`
  (`1c3a4336…`) and `walnut-static-bench` (`3cddd413…`, with the
  benchmark transport). The folder `target/portable` of the worktree
  uses 1.3 GB. The builds are not in a release.
- The live workspace `~/.walnut.db` is at version 16. It has no journal
  rows. A build of the branch `request-cache` changes it to version 18
  when that build opens the workspace. The installed build then refuses
  the workspace.
- New run folders are under `benchmark/.runs/`: three `agents-*` folders
  of the live paired runs (the review change and the interrupt), two
  `yolo-probe*` folders, six `report-*` folders and two
  `20261216-062124-*` folders of the recorded `finance` case.
- The checks on HEAD `234dab3` pass a second time: format, lint, build
  with the same digest `96798bb7…`, and 16 of 16 smoke cases. A commit
  after this note corrects the schema version in `README.md`.
- The scripts and the logs of these checks are in `/tmp/wal-cache/`:
  `report-pair.py`, `report-pattern.py`, `static-container.py` and
  `upgrade-check.py`. None of them is in the repository.
- The disk is 93 percent full with 14 GB free. `/home/agent/wal/target`
  uses 15 GB, and `target` of the worktree uses 2.7 GB.

Later changes, checked on 2026-12-16 at 06:05 UTC:

- The branch `request-cache` holds 13 commits on `3d04c90`. The four
  commits after `3c74ed8` are the message repairs of item 17. This note
  is in the commit after them. Nothing of the branch is pushed.
- The worktree holds the build `ab1e1a6e62e3430a…` in
  `target/release/walnut`. It writes workspace version 18. These checks
  pass on it: format, lint, build, 20 of 20 smoke cases, 28 of 28
  messages, the recovery check, 54 of 54 prefixes, the WebAssembly
  suites, 6 of 6 key races and the upgrade matrix from eleven sources
  with 143 passes. The logs are `/tmp/wal-cache/m17b-*.log`. A copy of
  the build is `/tmp/wal-cache/walnut-messages`.
- The static builds `walnut-static` and `walnut-static-bench` are from
  the source of `3c74ed8`. They do not have the four message repairs.
- The count of the messages read the 404 saved workspaces under
  `benchmark/.runs/`. The reproduction of the errors used the folder
  `/tmp/wal-cache/msgs/`.

Later changes, checked on 2026-12-16 at 08:22 UTC:

- `main` is at `cf7d63a` and in sync with `origin/main`. Two merges hold
  both lines. `325371e` merges `request-cache` with `b7ca9a0` of
  `sdlc-gates`. `cf7d63a` merges `34eca32` of `sdlc-gates`. Each merge
  has no conflict. The branch `request-cache` is complete in `main`.
  Two commits with the README and this note come after `cf7d63a`.
- Five commits after the first merge are `9e2a94c`, `a358504`,
  `76ded6c`, `ade23d4` and `ed6ac18`. They are
  [help and the daemon](#help-and-the-daemon-before-the-workspace-opens),
  [three Python errors](#three-python-errors-name-the-next-step), the
  version 5 of `actions/checkout`, and the closed input of
  `benchmark/recovery.py`. The first two commits passed the four
  commands on their own trees. The other three and the second merge
  passed together.
- CI on GitHub passed twice: run `49745618899` in 5 minutes 27 seconds,
  and run `49749090166` in 1 minute 31 seconds. The first run showed a
  warning about Node.js 20. The second run has no warning.
- `sdlc-gates` is at `34eca32`. The second session still works in
  `/home/agent/wal` with changes that are not committed. I did not write
  to that folder. I sent a notice about these changes to that session.
- The build `e9d9806e75288dc2…` is the release build of `cf7d63a` in the
  worktree. It writes workspace version 18. These checks pass on it:
  format, lint, build, 25 of 25 smoke cases, 31 of 31 messages, the
  recovery check, 54 of 54 prefixes, the WebAssembly suites, 6 of 6 key
  races and the upgrade matrix from eleven sources with 143 passes. The
  logs are `/tmp/wal-cache/m19r-*.log`.
- `~/.local/bin/walnut` is a regular file now. It is a copy of the build
  `e9d9806e…`. Before, it was a link to `/home/agent/wal/target/release/walnut`
  (then the build `88c20f4a` with workspace version 16). That file is the
  build `d981124d8f2adfa9` since 08:30 local time on 2026-12-16. No copy
  of `88c20f4a` remains. A build of version 16 for comparisons is
  `/tmp/wal-cache/walnut-before-review`.
- The live workspace `~/.walnut.db` is at version 18 since 08:08 UTC. I
  upgraded it with the installed build. The managed backup is
  `~/.walnut.db.backups/20261216-080819-672331889.db` at version 16. My
  copy of version 16 is `/tmp/wal-cache/live-v16-before-18-20261216-0810.db`.
  - `walnut info` reports "Schema 18 (supported 18)" with 0
    conversations. The integrity check passes, and the journal has 0
    rows.
  - The two files have the same 67 tables. Only `skills` changed: the
    sections of `luna_report` and `report` have the new shipped bodies.
- A build with workspace version 16 refuses the live workspace now. The
  branch `sdlc-gates` and the old build `88c20f4a` write version 16.
  Set `WALNUT_DB` for each call of such a build.
- The smoke runner skips a case with `"python": true` where the CPython
  runtime is not installed. CI passed 22 of 22 cases and skipped 3. This
  machine has the runtime and passed 25 of 25.
- The static builds of `cf7d63a` are `4ba49c133ac7cefb…` without the
  benchmark transport and `bb0f71108348dad2…` with it. Copies are
  `/tmp/wal-cache/walnut-static-cf7d63a` and
  `/tmp/wal-cache/walnut-static-bench-cf7d63a`. The plain build passes
  the same checks as the release build. The logs are
  `/tmp/wal-cache/ms-*.log`. The recorded case `finance` passes on the
  benchmark build in the modes solo, natural and team. The builds are
  in `target/portable` of the worktree and are not in a release. The
  older copies `walnut-static` and `walnut-static-bench` are from the
  source of `3c74ed8`.
- The files `target/plan-*` in `/home/agent/wal/target` were nine builds
  of 2026-12-15 at 21:26 to 21:38 UTC with 3.6 GB. An earlier session
  made them. The disk was 96 percent full with 9.7 GB free at 08:22
  UTC.
- Update at 10:06 UTC. The owner allowed the deletion of old builds.
  The free space went from 8.0 GB to 16.8 GB, and the disk is 92
  percent full.
  - The nine files `target/plan-*` are gone.
  - In `/tmp/wal-anneal.F2l8zqB4`, the toolchain of Anneal (3.8 GB) and
    its bundle (0.9 GB) are gone. The records of the verification stay
    in that folder: `evidence`, `theory`, `negative`, `receipt.json`, the
    logs and the command in `bin`. A new verification needs
    `cargo anneal setup` again. See
    [Verify four runtime decisions](../formal/README.md#verify-four-runtime-decisions).
  - In `/tmp/wal-rv-sweep/perf`, three generated test databases are
    gone (0.4 GB). The three scripts and the folders `ev` and `h` stay.
- `/home/agent/wal/target` used 13 GB. At 10:21 UTC, with a second
  permission of the owner, I deleted `debug` (6.9 GB, a debug build of
  2026-12-15). rust-analyzer wrote its check results there, and it
  builds them again when an editor opens the project. The folder uses
  6.0 GB now: `release` (2.6 GB), `ci` (2.2 GB) and `portable`
  (1.3 GB). The free space is 22.6 GB, and the disk is 90 percent full.

Later changes, checked on 2026-12-16 at 18:25 UTC:

- I pushed eight commits to `main`: `fd730fa`, `c933579`, `4a54e41`,
  `57bf706` and `451fbcb` at 17:56 UTC, then `92c3c41`, `86baf4f` and
  `eee6e4e`. CI passed on `451fbcb` in the run `49865526603`, on
  `86baf4f` in the run `49869268122` and on `eee6e4e` in the run
  `49870795349`. The commits after `eee6e4e` hold notes only.
- The folder `/home/agent/wal` is on `main` at `8d1992f` with a clean
  tree. It is eight commits behind `origin/main`. I did not write to
  that folder.
- My work is in the worktree `/home/agent/wal-wt/request-cache` on the
  branch `release-checks`. See
  [the release checks](guide-checks.md#release-checks-on-4a54e41).
  - The tested archive is
    `/tmp/wal-release/candidate-4a54e41/walnut-4a54e41-x86_64-unknown-linux-gnu.tar.gz`
    with the SHA-256 `a8956b4a…`. The executable is in `unpack/` of the
    same folder (`c69d8708…`). A copy of the archive is in
    `/home/agent/.cache/walnut/release-4a54e41/`, because a reboot
    clears `/tmp`. No tag was made.
  - A rebuild has another digest, because the executable holds the path
    of its build folder. `bash benchmark/package.sh 92c3c41 /tmp/wal-release/package-92c3c41`
    kept the archive `46bd989d…` and the executable `c27ed95c…` in that
    folder. See
    [the record](guide-checks.md#a-rebuild-has-another-digest).
  - The logs of the checks are in `/tmp/wal-release/final-cand/`. The
    folders of the live runs are in `/tmp/wal-release/live/runs/`. The
    workspaces of the comparison are under `benchmark/.runs/` of the
    worktree.
- `~/.local/bin/walnut` is the build `e9d9806e…` of `cf7d63a`. It
  writes workspace version 18. The live workspace `~/.walnut.db` is at
  version 18. No check opened it.
- Builds for a repeat of the checks:
  - The builds of `v0.1.0`, `v0.2.0` and `v0.3.0` are in
    `/tmp/tmp.ejXQzHonRl/`.
  - The build of version 16 is `/home/agent/wal/target/release/walnut`
    (`d981124d…`).
  - The build of `6534ab2` is `/tmp/wal-release/walnut-6534ab2`
    (`e3944111…`).
  - The baseline `v0.3.0` of the comparison is
    `/tmp/wal-release/walnut-v0.3.0-baseline` (`8e29c1d0…`).
- rust-analyzer built `target/debug` in `/home/agent/wal` again at 12:19
  UTC. The folder uses 990 MB. I did not delete it a second time.
- I deleted four build caches of my own. None held a file without an
  identical copy.
  - In `/tmp/wal-release`: the `target` folders of the baseline and of
    the first candidate `6534ab2`.
  - In the worktree: `target/release` (`e9d9806e…`, the same bytes as
    `~/.local/bin/walnut`) and `target/portable` (`bb0f7110…`, the same
    bytes as `/tmp/wal-cache/walnut-static-bench-cf7d63a`). The plain
    static build `4ba49c13…` is `/tmp/wal-cache/walnut-static-cf7d63a`.
  `target` of the worktree has `ci` only and uses 2.3 GB.
  `/tmp/wal-release` uses 1.5 GB. At 18:17 UTC, the disk has 8.8 GB
  free and is 96 percent full. Other sessions change the free space
  fast: it was 6.7 GB one minute before.

Later changes, checked on 2026-12-16 at 19:41 UTC:

- `~/.local/bin/walnut` is the build `a628fd2affdb7de5…` of `375f85d` since
  19:39 UTC. It prints `walnut 0.3.0` for `--version`. It writes
  workspace version 18.
  - `bash benchmark/package.sh 375f85d /tmp/wal-install/package-375f85d`
    built it in 6 minutes 26 seconds. The archive is `21c3ece5…` in that
    folder. The script builds in a temporary folder and deletes that
    folder at the end. `target/release/walnut` in `/home/agent/wal` is
    still the build `d981124d…` of version 16.
  - These checks pass on the unpacked executable. It has the same digest
    as the installed file. `--version` and the help page print the flag
    in a scratch home. A scratch workspace is at "Schema 18 (supported
    18)". The smoke suite passes 36 of 36 cases.
  - The installed build before it was `e9d9806e…` of `cf7d63a`. A copy
    is `/tmp/wal-cache/walnut-cf7d63a`. To go back, copy that file over
    `~/.local/bin/walnut`.
- The commits from `cf7d63a` to `375f85d` change 11 files in `src/`:
  the repairs of the release checks and the flag `--version`. The files
  in `src/` and `sql/` of `375f85d` differ from `4a54e41`, the revision
  of the [tested archive](guide-checks.md#release-checks-on-4a54e41),
  by the flag only. CI passed on `375f85d`.
- The live workspace `~/.walnut.db` is at version 18 with 0
  conversations. `walnut info` reports "Schema 18 (supported 18)" before
  and after the install. The size and the modification time of the file
  did not change. The new build does not upgrade the workspace.

### Upgrade of the live workspace by mistake

At 04:28 UTC on 2026-12-16, I ran `walnut wasm branch --help` and
`walnut wasm branch race --help` with the development build `fc53496c`. I
did not set `WALNUT_DB`. The build opened the live workspace `~/.walnut.db`
and changed it from version 16 to version 17. It saved the managed backup
`~/.walnut.db.backups/20261216-042845-005205792.db`. The installed build
`88c20f4a` supports version 16 only, so it then refused the workspace.

- `src/main.rs:149` opens the workspace before `wasm::cli::command` reads
  the arguments. A call with `--help` also opens the default workspace.
- The workspace had no journal rows, and no process had it open. The two
  files differ in two places only: `user_version` and the body of the
  skill `luna_report`. No user data changed.
- At 04:30 UTC, I copied the managed backup to `~/.walnut.db.tmp`, compared
  the two files, and moved the copy over `~/.walnut.db`. The file of
  version 17 is in `/tmp/wal-cache/live-v17-20261216-0428.db`.
- Checks after that: the workspace is at version 16, its integrity check
  passes, and `walnut info` reports "Schema 16 (supported 16)" with 0
  conversations.
- The extra backup file stays in the backups folder. The record of the
  last backup in the workspace now names it. That record is correct: the
  file is the latest backup of the workspace.
- Rule: each call of a development build sets `WALNUT_DB` and `HOME`
  explicitly. A call with `--help` is not an exception.
- Repair: commit `9e2a94c` prints the help of `walnut fs`, `walnut wasm`,
  `walnut mcp` and `walnut team` before the workspace opens. See
  [help and the daemon](#help-and-the-daemon-before-the-workspace-opens).
- The live workspace is at version 18 since 08:08 UTC on 2026-12-16. See
  [the state on this machine](#state-on-this-machine).

## Gate on reversibility (2026-12-19)

The sandbox no longer refuses an `UPDATE`, a `DELETE`, a `DROP`, or an
`ALTER` by the name of the statement. A change needs `--allow-destructive`
only when it has no inverse. The records above that name the messages
`this turn needs --allow-destructive permission` and `cannot delete rows
from …` describe the build of their date. The
[note](2026-12-19-reversibility-gate.md) holds the current rule and its
cases. The case `delete-needs-grant` is now `row-writes-without-grant`.
The case `sql-write-denied-next-step` is now `python-row-writes`.

## Table-valued pragmas in a turn (2026-12-19)

The first `pragma_table_list` in a process no longer fails in a turn
with `cannot read _learning_policy.pattern in this SQL scope`. The
authorizer permits a read while a statement with `pragma_table_list`
steps. A direct read of a protected table beside the pragma still fails.
The section [Table-valued pragmas in a
turn](2026-12-19-reversibility-gate.md#table-valued-pragmas-in-a-turn)
holds the cause and the results. The case is `pragma-table-list`.

## One fork primitive (2026-12-19)

The model has one operation to start helpers: `delegate`. The call joins
its assignments unless it passes `wait: false`. The operation `spawn`
returns an error that names `delegate`. A helper inherits the local
reads of the session that queues it at any depth, unless the call sets
`local: false`. The records above that describe `spawn` with
`local: true` and "direct researchers" describe the build of their
date. The [note](2026-12-19-one-fork-primitive.md) holds the rule, the
case `delegate-local-read`, and the benchmark checks. The case
`spawn-local-read` is removed. The schema version is 23.

## SQLite access for Python (2026-12-19)

`import sqlite3` works in the sandbox. `sqlite3.connect()` opens the
workspace. The statements run in Rust as effects `db_query`, with typed
values, parameters, an undo for each change and the gate of the turn.
The case `python-sqlite-hint` is removed. The records above that name
`No module named '_sqlite3'` describe the build of their date. The
[note](2026-12-19-python-sqlite3.md) holds the design, the differences
from CPython and the six cases. Replay returns the printed text of a
Python program without a final expression. The schema version is 24.

## Two typed paths and file blocks (2026-12-19)

The merge of `main` (`b6507fc`) brings two features of a second session
into this branch: `walnut.query(sql, params)` (`aacc240`) and file
blocks for pasted files (`e042887`). `walnut.query` reads one statement
and returns a list of dictionaries. It does not change the workspace.
`import sqlite3` stays for reads and for changes with the gate of the
turn and an undo. The `python` skill names both. The hint of
`walnut.query` for a statement that is not a read, such as `VACUUM`,
names `sqlite3.connect()`. The schema version is 25. A workspace of either lineage gets the merged
text of the `python` skill. The case `upgrade-from-23` opens a workspace
that the build of `main` made. After the upgrade, it reads and changes
the workspace through `sqlite3`, and it reads through `walnut.query`.
The sections above that give the schema versions 23 and 24 describe the
build of their date. The notes [SQLite access for Python
programs](2026-12-19-python-sqlite3.md#addendum-after-the-merge-of-main-2026-12-19)
and [Complete inputs for Python
programs](2026-12-19-complete-inputs.md) hold the details. Which typed
path stays is open.

## The second worktree (2026-12-19)

The worktree `/home/agent/wal-wt/request-cache` is gone. Its branch
`release-checks` (`c806c21`) is in `main`, and the merge `4e0f028`
brings `context-recovery` into `main`. The 21 run folders of
`benchmark/.runs/` that the records above cite moved to
`benchmark/.runs/` of `/home/agent/wal`. They keep their names. The
`target` folder and the other ignored files of the worktree are gone.

## The release checks after the merge (2026-12-20)

The second run of the kit at Notion gave 8 of 9 checks. The sign-in
with a pasted address, the refresh, and the sign-out pass at a real
provider. The two failures come from the script, and commit `927e86f`
repairs them. The kit in `~/.cache/walnut/authorization-kit/` holds the
executable `7e0528ab…` and the repaired scripts. The row Authorization
needs one more run by the person. [The
record](guide-checks.md#the-second-attempt-with-a-real-provider) holds
the nine results and the repair.

A second session works on `context-recovery` in `/home/agent/wal`. Its
merge `4e0f028` moved `main` 15 commits after the candidate `a7effa8`.
The executable of that candidate loads compiled code from a workspace
file, so `a7effa8` is withdrawn for the release. The new candidate is
the tip of `main` after the merge of the branch:
[the record](guide-checks.md#two-ways-to-v040).

The smoke case `paste-file` measured the length of a request, and that
length changes with the day and the zone. Commit `2192534` measures the
request without its developer messages. [The
record](guide-checks.md#the-move-of-main-after-the-candidate) also
holds the result of `cargo deny check advisories` for the lockfile.

The preview of the branch tip `9bab467` passes 21 of the 26 rows of the
checklist offline. Its executable is `831fff3c…`. Three checks failed in
the scripts of the backup and of the upgrade, because a fresh workspace
holds two skills that the code adds. Commit `9ccc3ee` repairs the two
scripts. The worktree of the preview is `/tmp/wal-rel/preview`, and its
executable is `/tmp/wal-release/candidate-9bab467/unpack/walnut`. The
commands of the checks are in `/tmp/wal-rel/final-run-tip.sh`. The jar of
the TLA+ checks is `/tmp/wal-rel/tla2tools-1.7.4.jar`, and its commands
are in `/tmp/wal-rel/formal-tlc.sh`. The draft of the release notes is in
`~/.cache/walnut/release-draft-v0.4.0/release-notes.md`. [The
record](guide-checks.md#the-checks-on-the-tip-of-the-branch) holds the
table of the results.

The other session merged the branch on 2026-12-20. The commit for
`v0.4.0` is `20d4460`, and its executable is `831fff3c…`. The assets are
in `~/.cache/walnut/release-20d4460/`, and the kit holds that
executable. Each script of the checklist passes on the packaged
executable. [The record](guide-checks.md#the-merge-and-the-candidate-20d4460)
holds the table of the results and the three missing results.

I work on `main` in a private clone, `/tmp/wal-rel/repo`, because the
other session owns `/home/agent/wal`. The scripts and the old builds of
the release checks are in `/tmp/wal-release/`. The two assets of
`a7effa8` are in `/home/agent/.cache/walnut/release-a7effa8/`. Both
folders under `/tmp` are gone after a restart of the machine.
