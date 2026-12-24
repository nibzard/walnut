# Walnut improvement plan

Updated 2026-12-15 after review. This is a work plan. No fix below is
marked complete. The reference commit is `f9dcc1a` on `main`, version
0.3.0 with workspace version 14. The tag `v0.3.0` points to `f8e26ce`.
Its `src/` and `sql/` match the comparison build at `b925434`.
Line references use the reference commit unless a section names the
working tree. Record the actual source and binary hashes before each run.

The plan comes from three sources:

- [learnings.md](../learnings.md), the notes in this folder, and
  `AGENTS.md`.
- The three-agent comparison of 2026-12-15. It ran Walnut, Pi 1.10.0 and
  mini-SWE-agent 2.4.6 on three everyday tasks with one model.
- A read of the current code for each item. Check the linked sources again before editing.

**Measured** refers to observed results. **Estimated** refers to calculations
from those results. Treat proposed improvements as hypotheses until checked.

## Status on 2026-12-16

I checked each item against the commits and the notes on 2026-12-16.
"Done" means that a commit holds the change and that its check passes.
"Decided" means that a measurement closed the item without a change.

| Item | State | Evidence |
| --- | --- | --- |
| 1 | Done | Commit `5c4f84e` repeats each task with frozen fixtures. |
| 2 | Done | Commit `9174161` puts the stable instructions first. Commit `c57f464` repairs the compaction request. The cost falls by 30.4 percent, and the request layout passes 54 of 54 checks. |
| 3 | Done | Commit `b90652e`. The review finds 92 of 120 changed numbers and flags no correct draft. |
| 4 | Done | Commit `9174161`. Decision to keep: [the hint](implementation.md#item-4-the-hint-for-request). |
| 5 | Done | Commit `9174161`. Decision to keep: [the first search](implementation.md#item-5-the-first-search). |
| 6 | Done | Commit `9174161`. Discovery offers eight candidates. Luna selected `local_files` in 24 of 24 trials of one run. |
| 7 | Decided | Excerpts cost 0.31 dollars and complete results 0.50 dollars in one comparison. [Excerpts stay](implementation.md#evidence-and-history). |
| 8 | Done | Commit `9174161`. A resumed turn keeps a local grant only in its folder. `benchmark/recovery.py` passes in three modes. |
| 9 | Done | Commit `9174161`. A blocked resume names the lease time. A resume takes the lease of an owner that exited. |
| 10 | Done | `benchmark/team.py` passes 32 of 32 checks on `c69d8708…`, and two live restarts each wrote one parent `end` with one usage row for each call. The missing end of turn 133 is not reproduced. One plausible cause is repaired in `fd730fa`. [The record](implementation.md#item-10-a-restart-between-the-children-and-the-parent). |
| 11 | Done | Commit `9174161`. A chat continues only in the same folder. |
| 12 | Decided | `benchmark/reuse.py` shows the learned skill in 9 of 9 trials before each edit. No change is kept. |
| 13 | Done | Commit `465c59c`. The runtime asks for a list of changes after the first flag of a turn. Four new cases and two changed cases hold the flow. On the candidate `a7effa8`, the median time of the task falls from 85.7 to 53.8 seconds and the cost from 0.1157 to 0.0787 dollars, with no wrong fact in twelve reports. The measurement on `d9221c7` gave the same result. [The record](guide-checks.md#live-checks-on-a7effa8). |
| 14 | Done | Commit `9174161` adds the skill. Commit `30a515c` replaces its body. [The decision](implementation.md#item-14-the-report-skill). |
| 15a | Done | Commit `5c4f84e` lists the [checks before a release](../benchmark/README.md#checks-before-a-release). |
| 15b | Partly done | The release `v0.5.5` is out on 2026-12-24, with two live results missing: Authorization at a real provider, and the live comparison. [The record](guide-checks.md#the-release-v055). The release `v0.5.0` replaced this candidate on 2026-12-23, with three live results missing. [The record](guide-checks.md#the-release-v050). The commit for `v0.4.0` is `20d4460`, the merge of `context-recovery` on 2026-12-20. Its executable is `831fff3c…`. On the packaged executable, 21 of the 26 rows of the [checklist](../benchmark/README.md#checks-before-a-release) pass offline, and each script passes. The kit holds that executable and passes 9 of 9 against a mock provider. Three results are missing: Authorization at a real provider, the live parts of two rows, and the live comparison. No tag was made. The first candidate `a7effa8` passed 25 of 26 rows, and I withdrew it for a sandbox defect on 2026-12-20. The repair is in `9bab467`. [The record of `20d4460`](guide-checks.md#the-merge-and-the-candidate-20d4460), [the record of the preview](guide-checks.md#the-checks-on-the-tip-of-the-branch), and [the record of `a7effa8`](guide-checks.md#release-checks-on-a7effa8). Commit `9ccc3ee` repairs two check scripts, and `927e86f` repairs the sign-in check. The checks of `4a54e41` repaired ten defects in `fd730fa`. |
| 16 | Done | Commits `9174161` and `1cd3299`. `benchmark/messages.py` passes 31 of 31 cases. |
| 17 | Done | Each message of the guide and of the plan has a reproduction and a recovery. Four more messages name the file or the next step. Commit `76ded6c` adds the next step to three errors of a Python script. [The record](implementation.md#item-17-the-messages-that-stop-a-reader). |
| 18 | Partly done | The static build `4ba49c133ac7cefb…` of `cf7d63a` passes its checks and is not published. [The record](implementation.md#static-build-of-the-new-source). |
| 19 | Done | Commit `0addb57` adds the check. `benchmark/branch_keys.py` passes 6 of 6 races. |
| 20 | Open | The command `walnut sql` takes one statement. Two read statements in one call give `Multiple statements provided`. `walnut sql "create table t(x); insert into t values (1)"` gives `no such table: t` and creates nothing, so the message is wrong. I see the same on `v0.2.0`, `v0.3.0`, and `831fff3c…` on 2026-12-20. The cause is not examined. This does not block the release. |
| 21 | Open | The script of the sign-in check has two limits. `granted()` in `benchmark/authorization.py` needs exactly one grant row for a root, so a second delegated agent in the same chat gives a false failure. `allowed()` accepts `HTTP 500` and a timeout, because each failure of a call starts with `HTTP ` or `MCP `. A stricter rule can refuse an output that starts with one of these prefixes. |
| 22 | Open | A help request for some commands creates and opens the default workspace, and can upgrade it. On `v0.5.5`, `walnut mcp add --help`, `config --help`, `sql --help`, `skill --help`, and `chat --help` do so. The last two then ask the model provider for the Luna route. An unknown word starts a turn. `walnut --help` and `provider --help` create no workspace. The repair `9e2a94c` of 2026-12-16 did not cover these forms. Open the workspace after the arguments are read, or read the help before the workspace opens for each command. Add a smoke case for each command. |

Two changes of 2026-12-16 are not items of the plan: the interrupt of
`walnut run` in `0066d2f` and the workspace path of a child command in
`7601798`. Four more are of the same day: help before the workspace
opens in `9e2a94c`, the workspace of the detached daemon in `a358504`,
the next step in three Python errors in `76ded6c`, and the skip of a
Python case without the runtime, also in `76ded6c`. The release checks
of 2026-12-16 repaired ten more defects in `fd730fa`. Each repair has a
check. See [the record](guide-checks.md#defects-that-the-checks-found).

## Delivery order

Keep the original item numbers for links and comparison. Follow the phases
below. Each row gives the order within a phase and the condition to proceed.
Start the release checklist now. Update it after each change.

| Phase | Items in order | Exit condition |
| --- | --- | --- |
| 1. Establish the baseline | 15a checklist, 1 repeated runs | Reproduce the baseline with fixed inputs and independent answers. |
| 2. Protect recovery | 11 folder identity, 8 local grants, 9a busy status, 9b takeover, 10 parent completion | No silent folder change, unauthorized effect, duplicate owner, or stranded parent in the recovery cases. |
| 3. Protect data and explain failures | 19a reject unsupported merges, 16 denials, 17 diagnostics | A failed merge leaves main unchanged. Each error gives a valid next step. |
| 4. Measure cost and review quality | 2 stable instructions, 7 history, 3 evidence | Record a separate decision for each experiment. Verify every answer. |
| 5. Reduce repeated work | 6 ranking, 4 request errors, 5 search, 12 reuse, 14 reports, 13 drafts | Measure discovery, execution, correctness, time, and tokens on previous and unseen inputs. |
| 6. Extend support | 19b primary keys, 18 static build | Verify each feature independently. Keep the safe rejection or existing build if a check fails. |
| 7. Qualify the release | 15b archive and upgrades | Record the result for each required path on the exact candidate. |

Land each independent fix separately. A failed performance experiment
returns to the last verified behavior. Record the negative result and
continue. Keep the recovery and data checks mandatory even if a faster
variant fails. The proposed defaults below resolve the design questions
for planning. They do not describe existing behavior.

## Rules for each change

1. Record the source revision, working changes, model settings, inputs,
   and binary digest. Use disposable workspaces. Keep user data out of
   benchmark fixtures.
2. Build Rust with `cargo build --release --locked`. For scripted model
   replies, follow the [separate benchmark build](../benchmark/README.md).
   Keep smoke checks in `benchmark/` or notes. Add no product tests,
   comments, or docstrings.
3. Reproduce the problem first. Repeat the focused check after the change.
   For model changes, compare paired runs from item 1. Verify facts and
   effects independently. Record errors, latency, tokens, and cost.
4. Keep SQLite effects and their journal results in one transaction. Keep
   network calls outside write transactions. Enforce grants in Rust.
5. For a changed shipped skill, add the old body hash to
   `sql/previous-defaults.json`. Raise the workspace version in
   `src/store.rs` for each shipped migration. Check fresh, unchanged,
   customized, and previously upgraded workspaces. Preserve user edits.
6. Record the command, result, remaining risks, and keep or revert decision
   in the relevant note and [learnings.md](../learnings.md). Revert only
   the candidate change. Verify recovery on a copy before any downgrade.
7. Before a tag, run `bash benchmark/everyday.sh BASELINE CANDIDATE`.
   Both directories need sources and `target/release/walnut`. Use the
   last tag as the release baseline. Use the immediate predecessor for
   each isolated experiment.

## Baseline

The baseline is the three-agent comparison with `gpt-6.2-sol`. Each cell
shows pass 1 and then pass 2. The calls of Walnut include its Luna calls.
The cost of Walnut is an estimate. Pi reports its own cost. The cost ratio
is the cost of Walnut divided by the cost of Pi.

| Task | Walnut: calls, seconds, USD | Pi: calls, seconds, USD | Cost ratio | Walnut cached | Pi cached |
| --- | --- | --- | --- | --- | --- |
| Research | 7, 13.4, 0.0224 and 9, 13.9, 0.0281 | 4, 6.1, 0.0104 and 4, 6.5, 0.0108 | 2.2 and 2.6 | 28 and 36 percent | 66 and 65 percent |
| Expenses | 6, 8.8, 0.0168 and 8, 14.2, 0.0265 | 5, 8.4, 0.0102 and 4, 7.7, 0.0099 | 1.6 and 2.7 | 0 and 11 percent | 74 and 70 percent |
| Files | 9, 12.2, 0.0323 and 12, 22.6, 0.0658 | 5, 11.3, 0.0307 and 9, 18.9, 0.0379 | 1.1 and 1.7 | 43 and 41 percent | 63 and 81 percent |

Calls that gave no new fact (Measured, from the journal of the runs):

- Walnut spent 9 of 38 model calls. Three calls searched for invented
  names. Two calls read the body of `local_files`, which the shortlist
  omitted. Two calls failed in `request()`. Two calls repaired a number
  check that was too strict.
- One more call rewrote a correct draft after a false flag of the review
  (item 3).
- Pi spent 3 of 31 calls. Two calls used `python`, which this machine does
  not have. One command stopped early.

## Instrument

### 1. Repeat the runs and add unseen inputs

- **Evidence**: Measured: the files cell rose from 0.0323 to 0.0658 USD
  between passes. Pass 2 added `--final-answer`. These are different
  prompts. The difference cannot establish repeatability.
- **Current state**: [agents.py](../benchmark/agents.py) runs each cell
  once. The runner and its README changes are pending in the working tree.
- **Change**:
  1. Track the runner and documentation. Add `--runs N` and an explicit
     binary path. Store each trial in a separate directory.
  2. Freeze the fixture files and prompt bytes across builds. Record their
     hashes, agent versions, model, effort, order, and pricing assumptions.
     Alternate build order. Run the prompt variant as a separate experiment.
  3. Add a spreadsheet with new columns, another small code base, and a
     second research question. Verify reference values independently.
     Reserve unseen cases for validation. Replace them if used for tuning.
  4. Report each trial, median, range, failures, timeouts, and paired
     differences. Separate main model and Luna calls, input, cached input,
     and output. Count empty searches, errors, skill reads, and revisions.
     Check answers against sources even when the automated score passes.
- **Check**: after adding the options, run
  `python3 benchmark/agents.py --agents walnut,pi --runs 3` for the
  reference comparison. Six tasks give 36 trials. For changes to Walnut,
  pair the baseline and candidate on the same fixtures, three runs each.
  Keep Pi as a reference. Report estimated and provider costs separately.
- **Done when**: all trials are accounted for and a second run can use the
  same inputs. Treat three runs as a screening sample. Repeat ambiguous
  comparisons before claiming savings.

## Cost and speed of a turn

### 2. Keep the developer message stable in a turn

- **Evidence**: 15 of 32 consecutive main model call pairs had gaps of
  618 to 637 tokens. See the [cache calculation](#cache-calculation).
- **Current state**: [model.rs](../src/model.rs) appends `developer()`
  after history. [history.sql](../sql/history.sql) does not retain that
  message. Even a fixed trailing message moves when the history grows.
- **Change**:
  1. Capture the serialized requests in a disposable scripted run. Compare
     the first differing field across calls, including the snapshot from
     [respond.sql](../sql/respond.sql).
  2. Place stable guidance before history. Use the user row time as the
     labeled turn start. Keep a short live time and current grants at the
     end. Remove the changing file count unless a task needs it.
  3. Check clock questions, a long pause, grant changes, file writes,
     and compaction. Keep runtime permission checks independent of wording.
- **Check**: compare unchanged prefix bytes offline. Separately report
  provider cache reads for first calls, short prompts, ordinary follow-ups,
  and changed history. Run item 1 and the five everyday tasks.
- **Done when**: the stable prefix extends through unchanged history in
  scripted follow-ups. Keep the change only if measured cost falls without
  worse answers or permission behavior. Report latency and per-task
  exceptions. No fixed cache hit rate or savings percentage is assumed.

#### Cache calculation

On 2026-12-15, read `tok_in` and `cached` from `_usage` for `kind='model'`
in ID order within each of the six saved Walnut databases. The run folders
under `benchmark/.runs/` were `agents-20261215-195122-e0913f55` and
`agents-20261215-201951-22dc7bbe`. These are local records.
Subtract the next cached count from the previous input count. The 15
gaps in the observed band total 9,331 tokens. The other 17 pairs had
zero cache reads. At [runner prices](../benchmark/agents.py), recovering
only those 9,331 tokens saves an estimated
`9331 × (0.0000025 − 0.0000001) = 0.0223944` USD, or 11.7% of 0.1919 USD.
Matching Pi's cache share gives a separate estimate of 37 to 52%.
Neither calculation establishes the effect of this change.

### 3. Give the reviewer the complete evidence of a small turn

- **Evidence**: Measured: in pass 2 of the research task, the review
  flagged a correct draft as `unsupported` at 0.99. The threshold is 0.85
  (`src/decisions.rs:356`). The turn then made one more model call and one
  more Luna call. The new draft stated the same facts. Estimated: 0.004 USD
  and 2.6 seconds, in a run of 0.0281 USD and 13.9 seconds.
- **Current state**: `review()` (`src/decisions.rs:330`) gives the reviewer
  the first 800 characters of the last four results. The turn had three
  results with 1,843 to 3,255 characters. The reviewer saw 2,514 of 7,897
  characters. One excerpt ends at line 303 of `local.rs`. The draft cited
  the lines 293 to 306. Nothing marks an excerpt as cut.
- **Hypothesis**: a correct draft looks unsupported when the support of a
  claim is outside the excerpt.
- **Change**:
  1. Build the request, draft, digest, and team fields first. Reserve
     their serialized size. Add results in order while the final serialized
     review text fits the 50,000-character limit in `judge()`. Cap raw
     evidence at 40,000 characters. Avoid duplicate team results.
  2. Mark omitted results and excerpts with their journal IDs. Reduce
     excerpts before serialization. Never slice the serialized object.
     Handle an oversized draft explicitly. Keep the threshold at 0.85.
  3. Verify that the exact text sent to Luna parses and retains the draft
     and digest. Exercise quotes, newlines, Unicode, team output, and
     payloads just below, at, and above the limit.
- **Check**: replay 20 independently verified drafts and 20 copies with a
  false material claim. Include the original false flag. Use the six
  comparison runs and 14 everyday samples. Verify that each changed claim
  is visible and contradicted by the source. Isolate decision caches.
- **Done when**: all payload checks pass. Record false flags and missed
  errors separately. Keep the change only if false flags fall without
  more missed errors. Report added Luna tokens and total turn cost.

### 4. Make a failed `request()` cheap

- **Evidence**: Measured: in pass 2 of the files task, two model calls
  failed. The model wrote `json.loads(request(...))` and
  `request(...)['matches']` inside a list. Each result held a Python
  traceback of 399 and 636 characters.
- **Current state**: `request()` returns a descriptor
  (`src/wasm/cpython.rs:78`). The host runs a descriptor only when it is
  part of the final value of the code (`src/tools.rs:572`). `host()` runs a
  call at once and returns text. The prelude returns the full traceback for
  each exception (`src/wasm/cpython.rs:205`). The `python` skill says that
  a pure `request(...)` expression runs natively. No skill says what
  `request()` returns inside a larger expression.
- **Change**:
  1. When user code fails, return the failing line, the error type, and the
     message. Do not return the frames of the prelude and of the standard
     library.
  2. When the failing line calls `request()`, add one sentence:
     "`request()` returns a descriptor. Make it the final expression, or
     use `host()`."
  3. Add the same sentence to the `local_files` skill. Its body has 832
     characters. The route gives at most 1,200 characters
     (`sql/route.sql`).
  4. Raise the workspace version and add the old body to
     `sql/previous-defaults.json`.
- **Proposed default**: keep descriptors lazy. Preserve the replay rules in
  [cpython.rs](../src/wasm/cpython.rs). Never execute a descriptor as a
  side effect of formatting a diagnostic.
- **Check**: replay both failures, a valid final descriptor, a list of
  descriptors, and an immediate `host()` call in a disposable workspace.
  Check the journal for missing or duplicate effects.
- **Done when**: both mistakes give the correct hint, valid calls keep
  their behavior, and previous and unseen file runs show no new failures.

### 5. Guide the first search

- **Evidence**: Measured: the first search used invented names in three of
  six runs. In pass 1 of research, the names were `O_NOFOLLOW` and
  `open_local_read`. In pass 2 of research, they were `O_NOFOLLOW` and
  `open_local`. In pass 2 of files, the model used six names such as
  `DEFAULT_TEAM`. Each search found nothing. Each cost one model call.
- **Current state**: `search_local` takes literal text
  (`src/local.rs:667`). The `local_files` skill shows the form of a search
  with the placeholders `symbol` and `text`. It does not say how to choose
  the term.
- **Change**:
  1. Add one sentence to `local_files`: "Search first for rare words of
     the request. Do not invent identifier names. Search `fn ` in a file to
     list its functions."
  2. Raise the workspace version and add the old body to
     `sql/previous-defaults.json`.
- **Check**: the command of item 1 for Walnut on research and files.
- **Done when**: the first search finds a match in at least 5 of 6 runs.

### 6. Repair the shortlist of skills

- **Evidence**: Measured: in both runs of the files task, `local_files`
  was the sixth candidate. The list keeps five. `sql` and `team` came first
  as exact names. Then `artifacts`, `batch`, and `decide_batch` came before
  `local_files` in name order. Each had two matched terms. Luna chose
  `artifacts`. The model then spent one call to read `local_files`. The
  [ranking replay](../benchmark/README.md#replay-skill-discovery-offline)
  saw the same cause. The current order missed two natural requests. In
  each of them, a sibling skill matched the same number of terms.
- **Offline check** (Measured on the three prompts with the shipped
  catalog of 31 skills): the current order reproduces the three recorded
  lists. Eight slots add `local_files`, `research`, and `team_report` to
  the files list. The other two lists do not change. The bm25 order with
  all terms puts `local_files` fourth for files and drops `artifacts`.
- **Current state**: `sql/skills.sql:22` puts exact names first. Lines 23
  to 25 order by matched terms, then by name, and keep five rows.
- **Hypothesis**: Luna chooses `local_files` for files when the list
  offers it.
- **Change**:
  1. Add the three prompts of the comparison to `benchmark/ranking.py`.
     Use the shipped catalog. The targets are `local_files`, `spreadsheets`,
     and `local_files`.
  2. Compare two rules in the replay: eight slots with the current order,
     and bm25 with all terms.
  3. Keep a rule only when it offers `local_files` for files, each named
     case, and at least 8 of 10 natural requests. It must offer at least 42
     of the 44 targets at 130 catalog rows.
  4. Adopt that rule in `sql/skills.sql`.
- **Check**: `python3 benchmark/ranking.py`. Then the command of item 1 for
  Walnut on files. Read the `route` row of each run.
- **Done when**: `local_files` is among the candidates, and Luna selects it
  in at least 2 of 3 runs.

### 7. Compare excerpts with complete active results

Update of 2026-12-17. The [offline replay](history-replay.md) found
25 changes to earlier history. Walnut now keeps recorded results until
compaction. The comparison of provider costs below remains open.

- **Evidence**: Measured: in pass 2 of the files task, the last model call
  read no cached tokens. Its prompt had 7,230 tokens. Estimated: about
  0.018 USD, 27 percent of that run. The turn had nine results. The third
  result, with 2,208 characters, became the seventh most recent result
  before that call. The history then changed in the middle.
- **Before the change**, `sql/history.sql:24` replaced a long result with an
  excerpt. A result is long when it has more than 2,000 characters. The
  rule applies when the result is older than the six most recent results.
  The [remediation note](remediation.md#timing-and-history-size) measured
  the size of the history with this rule. It did not measure cost or cache
  behavior.
- **Hypothesis**: retaining complete active results may improve cache use.
  The observed zero cache read does not establish its cause.
- **Change**: after item 2, compare the current excerpts with complete
  active results until compaction. Use `ef097c4` as the baseline.
- **Check**: replay the same 20 calls with results of 3,000 to 6,000
  characters. Inspect requests around the sixth and seventh results and
  across compaction. Include a task that needs an early fact. Measure
  common prefix bytes, peak input, and compactions offline. Repeat paired
  provider runs and include the cost of compaction and evidence retrieval.
- **Done when**: record cost, cached share, latency, overflow, and answer
  quality for each rule. Adopt full results only if total cost falls and
  correctness and recovery hold under the context limit.

## Resume and sessions

### 8. Reauthorize local access on resume

- **Evidence**: the [guide checks](guide-checks.md#verified-findings) state
  that a resumed turn has no access to local files after a restart. It asks
  nothing. Each read, edit, and command fails. The model gets `error: start
  chat with walnut --allow-local`.
- **Current state**: `local::begin` (`src/local.rs:71`) writes the turn
  into the state of the process. It runs when a turn starts
  (`src/runtime.rs:171`). `runtime::run` (`src/runtime.rs:548`) and
  `resume_turns` (`src/runtime.rs:588`) do not call it. `grants()`
  (`src/local.rs:87`) reads the `permissions` row of the turn from the
  journal. It also needs the state of the process.
- **Dependency**: complete item 11 first. A previous grant records what
  happened. It cannot authorize a new process by itself.
- **Change**:
  1. Bind local access to the acquired turn and verified folder before any
     pending tool or model work. Keep new turns and same-process retries
     distinct from restarted turns. Clear temporary state on exit.
  2. In [local.rs](../src/local.rs), mask historical local permissions
     until the current process authorizes access. Calling `begin()` alone
     retains `local` and skips the prompt in [tools.rs](../src/tools.rs).
     Keep the original scope as a ceiling. Preserve the existing interactive
     approval path for turns that can ask.
  3. In chat, show the original folder and ask on first access after a
     restart. Respect denial for the turn. For named runs, require an
     explicit current grant within the original scope. Keep `--yolo`
     unavailable on resume. Never infer edit or command approval from reads.
  4. Block local effects on folder mismatch or missing identity. Tell the
     user where to resume or how to start a new turn. Keep unrelated
     workspace work available. Never grant local access to a batch of
     open turns from a single interactive approval.
  5. Check native tools, WebAssembly host calls, workers, and delegated
     children. Require valid delegation and prevent wider child access.
- **Check**: exercise chat, bulk resume, named runs with and without
  `--allow-local`, workers, and children. Restart after a grant, a denial,
  and a pending tool call. Use folders with identical names for files
  and different contents. Inspect reads, writes, commands, and the journal.
- **Done when**: allowed reads use the original folder. Denied cases cause
  no local effect and give a reason. No pending effect runs twice.

### 9. Explain a blocked resume and take over a dead process

- **Evidence**: the guide checks state that `/resume` answers
  `session busy` until the lease ends after a crash. The default lease is
  120 seconds. `walnut resume` during the lease prints nothing and exits
  with code 0.
- **Current state**: `resume_turns` treats the error `session busy` as a
  pending turn (`src/runtime.rs`). A new owner needs an expired lease
  (`acquire()` in `src/runtime.rs`). The same function makes the owner, a
  random text. `_runs` stores the session, the owner, and the deadline
  (`sql/schema.sql`).
- **9a. Report contention**: show the session and remaining lease time on
  standard error. Keep structured output valid. For bulk resume, continue
  other sessions. Return failure for a hard error, otherwise return 3 for
  unfinished work and 0 for completion. Document the change and check
  existing callers. Named runs already use 3 for pauses in
  [run.rs](../src/run.rs) in the working tree.
- **9b. Recover early only with proof**:
  1. Keep a fresh random token per acquisition. Include boot identity,
     process namespace, process ID, and process start time. Preserve old
     owner records until expiry.
  2. Require a matching boot and namespace and reliable proof that the
     original process exited. If identity or visibility is uncertain, wait
     for expiry. Treat an unreadable process record as unknown.
  3. Replace only the exact observed owner and deadline in one conditional
     SQLite write. If it loses the race, reread state. Keep renewal,
     release, and journal writes conditional on the winning token.
  4. Model competing claims and stalled heartbeats in
     [Runtime.tla](../formal/Runtime.tla). Follow [formal checks](../formal/README.md).
     Stop new work on lost ownership. Recheck before effects and commits.
- **Check**: kill an owner and resume within two seconds. Race two
  resumptions. Exercise a live owner, reused process ID, legacy row,
  different boot, hidden process, and stalled heartbeat.
- **Done when**: exactly one contender acquires the lease, the old owner
  cannot renew or commit, and ambiguous cases wait. Ship 9a independently
  if 9b cannot meet these conditions.

### 10. End the parent when all children fail

- **Evidence**: the
  [session review](session-usage.md#findings-and-proposed-checks) describes
  turn 133. It is the only open turn. Three tasks failed and one was
  cancelled. The team budget shows 32,992 tokens of 20,000. The cause of
  the missing end is unknown.
- **Current state**: `blocked()` in `src/team/lifecycle.rs` releases the
  parent when no waited task is queued or running. The fix of 2026-12-15
  ends a task at its deadline. Since 2026-12-16, `benchmark/team.py`
  checks the end of the parent. One `end` follows a failed, a cancelled,
  and an exhausted child, and a restart (`fail-parent`, `cancel-parent`,
  `budget-parent`, `restart-one-end`).
- **Change**: reproduce ordinary failures, cancellation, and exhausted
  budgets separately. Trace the last child transition, wait release,
  parent dispatch, and final journal write. Fix the first failed transition.
  Keep a bounded completion path when there is no model budget left.
- **Check**: restart between the last child transition and parent completion.
  Include a mixed success case and a still-running sibling.
- **Done when**: the parent waits for required work, records one `end`
  with accurate child outcomes, and starts no extra child after exhaustion.
  Repeat resume and confirm that usage is counted once.
- **Result** (2026-12-16): `benchmark/team.py` passes 32 of 32 checks,
  and two live restarts each wrote one parent `end`. See
  [the record](implementation.md#item-10-a-restart-between-the-children-and-the-parent).

### 11. Continue the chat of the current folder

- **Evidence**:
  [learnings.md](../learnings.md#2026-12-14--chat-reopen-looked-broken)
  records that `last_session` picks the newest chat from any directory. A
  chat that started in `~/wal` continued a task from `~/ploplet`. `_log`
  does not record the working directory. A separate workspace for each
  project avoids the mix. The default workspace still mixes the chats of
  all folders.
- **Current state**: `last_session` (`src/chat.rs:326`) orders `_log` by
  `id` only. The body
  of a `user` row is the request text. The history, the recall, and the
  skill scan read the whole body (`sql/history.sql:19`,
  `src/runtime.rs:399`, `sql/skills.sql:14`).
- **Change**:
  1. Store the canonical folder and filesystem identity in private
     per-turn metadata in the same transaction as the user row. Leave
     prompt text unchanged. Treat legacy rows as unknown. Check migration,
     backup, restore, and deletion. Keep absolute paths out of model input.
  2. Continue only the newest eligible chat for the same folder. Start
     fresh if none matches. Keep explicit session selection available.
     Show the folder on explicit continuation. Apply item 8 before tools.
  3. Keep workspace memory and skills shared as documented. Explain that
     separate workspaces provide project separation. Check past-chat
     retrieval for unintended automatic continuation across folders.
- **Check**: alternate two folders in one workspace. Try a third folder,
  a symlink alias, a replaced directory, and a legacy session.
- **Done when**: matching folders reopen their chats. Unknown or different
  folders cannot silently inherit another chat or its local authority.

## Learning and reviews

### 12. Count and raise the reuse of learned skills

- **Evidence**: in the
  [discovery comparison](skill-discovery.md#live-comparison), Luna selected
  the target skill in 2 of 2 trials. The model executed it in 0 of 2. Each
  condition has two samples. The
  [session review](session-usage.md#findings-and-proposed-checks) found no
  proposal and no specialization in the live workspace. The
  [Futamura note](futamura.md#open-questions) asks how often a verified
  skill is reused.
- **Current state**: the journal holds the parts. `_decisions` holds the
  offered list in its `internal:route` row. `_log` holds the selected skill
  in its `route` row. `_skill_runs` holds each run of a program skill. No
  view joins them.
- **Hypothesis**: the model executes a skill more often when the context
  shows it as a ready final expression with named inputs.
- **Change**:
  1. Prototype the query as a temporary view called `_skill_funnel`.
     Track each skill and section through offer, selection, execution,
     and verified success.
     Include turns with no offer. Count retries separately. Add a view
     only if the query needs to ship.
  2. Write three repeated tasks in `benchmark/`. Each task runs twice in a
     new workspace. The second run should use the skill of the first.
  3. Run the baseline three times for each task.
  4. Test two edits one at a time. Edit one shows the selected skill as a
     ready final expression. Edit two shows the input names and types.
     Bind values from the current request. Exclude old private values.
  5. Keep an edit only when execution rises and each answer stays correct.
- **Check**: create the temporary view for each run. Compare
  `SELECT * FROM _skill_funnel` with the journal and verified answers.
- **Done when**: the note reports the execution rate before and after, with
  three runs for each task.

### 13. Avoid the second full draft

- **Evidence**: Measured in the
  [session review](session-usage.md#findings-and-proposed-checks): turn
  1614 took 402.7 seconds. Two drafts took 107.3 and 85.0 seconds around a
  conflict review. The word sequence similarity of the two drafts was
  0.911. Seven requests hold 382 of 584 model calls. `sql/history.sql:36`
  asks for a "complete standalone replacement", because one revision
  replaced the inventory with a clarification (turn 1599).
- **Hypothesis**: a list of replacements costs less than a second full
  draft. It also keeps the verified parts of the first draft.
- **Change**:
  1. Measure drafting, review, and verification separately on a fresh task
     with three files.
  2. Test variant one: the children resolve a disagreement before the
     parent drafts.
  3. Test variant two: for a draft of more than 6,000 characters, the model
     returns a list of replacements. SQL applies the list to the first
     draft. Bind edits to the original digest. Reject missing, ambiguous,
     or overlapping matches. Fall back to a complete replacement on
     failure. Review the reconstructed answer before publishing it.
  4. Read the facts of each draft against the sources.
- **Done when**: the note records seconds, tokens, and fact errors for the
  current flow and for the two variants. A variant stays only when the
  fact errors do not rise and total time or token use falls.
- **Result** (2026-12-16): 21 live runs. The fact errors stay at zero in
  each variant. Variant one takes 1.9 times the time. Variant two takes
  26 percent less time. See
  [the measurement](implementation.md#item-13-the-second-full-draft).
  The runtime implements variant two without the threshold of 6,000
  characters. See
  [the implementation](implementation.md#item-13-variant-two-a-list-of-changes-in-the-runtime).

### 14. Add a `report` skill

- **Evidence**: [learnings.md](../learnings.md) records that one report
  took 23 calls and about 250k tokens to save and export. The `artifacts`
  skill now names `walnut export ID PATH`. The 31 shipped skills have no
  skill for a report from start to end.
- **Change**: add a skill `report` of 400 characters or fewer. It shows one
  query that makes the table, one call of `save_artifact` with `inputs`,
  and the command `walnut export ID PATH`. Raise the workspace version.
- **Check**: run three previous and three unseen report tasks in disposable
  folders. Verify the table, artifact inputs, exported bytes, and source
  totals independently. Check the path without command approval too.
- **Done when**: authorized runs produce the correct file. Without approval,
  give the artifact ID and export command. Never claim an export that did
  not occur. Compare calls with the current skill. Target eight or fewer.

## Checks and releases

### 15. Close the check backlog and add a release checklist

- **Evidence**: before 2026-12-16, these lessons named paths without a
  recorded end-to-end run. The scripts under `benchmark/` now record a run
  for each path. The Candidate column of the checklist gives the result:
  - Compiled on 2026-12-14 without a run
    ([learnings.md](../learnings.md)): the team lease, the cancellation
    guard on merge, the model status check, the retry cancellation of
    Ctrl+C, the compaction of unread mail, the ordered MCP replay, and the
    MCP `isError` result.
  - Not exercised ([state machines](state-machines.md)): the WebAssembly
    refusal of an outbox insert in a branch, the resume of a pending host
    call, the team retry path for branches, and a detach with the grant
    recheck through a chat.
  - Not run on 2026-12-14: the child task records of the terminal status.
  - Not repeated for 0.3.0
    ([guide checks](guide-checks.md#open-questions)): a sign-in at a real
    OAuth provider, an MCP approval that an agent makes, a recovery after a
    stop during an MCP call, a learned skill that calls a tool, the
    thresholds of a Luna review, compaction, the SQL timeout, the web
    search, the message `invalid Zip archive`, and the rule that `--yolo`
    excludes delivery.
  - Not repeated by the independent run
    ([remediation](remediation.md#not-repeated)): the approval prompt for
    local delegation, the Git operation in Bubblewrap, job retries and
    suspension, the task merge and cancel paths, redirect resolution,
    artifact export, and the history preview sizes.
  - The [command review](cli-review.md#migration-and-open-questions) asks
    for a comparison of fresh, continued, paused, and nested calls with
    redirected input.
  - A workspace that kept a table without checks gets the rebuild at the
    next workspace version (`src/store.rs:247`). Check it with one bad row.
  - Release discipline ([learnings.md](../learnings.md)): tag only from a
    clean tree. Run the guide checks on the binary from the archive. Test
    the upgrade with workspaces that the executable of each tag made.
    Build the list of prior hashes from each commit of `sql/seeds.json`.
  - A full codebase review started six finder agents in parallel. The API
    rate limit stopped two finders and the coordinator, so the verify pass
    did not run ([review](codebase-review.md#gaps-and-open-questions)).
- **Current state** (2026-12-16): `benchmark/README.md` has the checklist.
  `benchmark/guide/` holds the seven guide scripts with 240 checks.
  `benchmark/` holds one script for each scripted row of the checklist.
  The candidate `4a54e41` has a passing result for 25 of the 26 rows on
  2026-12-16. The [record](guide-checks.md#release-checks-on-4a54e41)
  holds the numbers and the open row.
- **15a. Start in phase 1**: add a checklist to `benchmark/README.md`.
  Give each path above an entry with the command, expected result,
  executable type, digest, date, and evidence link. Track reusable guide
  scripts in `benchmark/`. Recover or reconstruct missing steps from the
  [guide checks](guide-checks.md). Mark unverified paths explicitly.
- **15b. Finish in phase 7**:
  1. Build from a clean tree. Verify old seed hashes and upgrades from
     each tagged workspace. Include edited skills, bad rows, pending work,
     interrupted upgrades, and a restore from the automatic backup.
  2. Run the relevant [formal checks](../formal/README.md), scripted
     suites on the benchmark build, and the paired everyday comparison.
     Document each result separately.
  3. Unpack the candidate archive in a clean folder. Check its digest.
     Repeat guide and recovery checks on the packaged executable. Include
     the working tree's new backup, restore, and `--fresh` paths if shipped.
     Check cancellation, failed restore, and concurrent access on copies.
  4. Verify review findings independently. Record skipped, failed, and
     blocked cases with reasons. Rerun affected checks after any rebuild.
- **Done when**: every required path has a passing result for the candidate.
  Hold the tag for unresolved failures or missing required evidence. Omit
  optional features that failed their checks and requalify the archive.

## Clarity, portability, and edge cases

### 16. Give one message for each denial

- **Evidence**: the
  [session review](session-usage.md#findings-and-proposed-checks) lists
  turns 309 to 348 and 2097 to 2106. They show confusion about chat
  history, saved memory, and deletion grants. The guide checks state that a
  denied table gives two messages: `not authorized` and `access to
  TABLE.COLUMN is prohibited`.
- **Current state**: both texts come from SQLite. Walnut returns the error
  of the authorizer at `src/sandbox.rs:424` and `src/sandbox.rs:522`. Only
  the destructive grant has its own text (`src/sandbox.rs:446`).
- **Change**:
  1. Map the error of the authorizer to one Walnut message.
  2. Name the denied operation and the narrowest applicable grant.
     For a permanent restriction, explain the supported alternative.
     Never suggest a flag that cannot authorize the operation.
  3. When several targets are plausible, such as a chat, a memory row, or a
     file, name the scope.
- **Check**: six scripted denials: a table, a column, a system table, a
  write in read mode, a delivery insert, and a destructive statement.
- **Done when**: each denial gives one accurate message and leaves data unchanged.

### 17. Repair the messages that stop a reader

- **Evidence**: the [guide checks](guide-checks.md#open-questions) list
  seven messages. The note advises: measure them on fresh tasks before a
  change.
- **Change**:
  1. Count the six other messages in the next 20 fresh tasks. The message
     of a denial is item 16.
  2. Repair each message that a task meets.
  3. Add each repaired message to the troubleshooting table of the guide.
- **Candidates**: the folder in `unable to open database file`, the option
  in `unknown option`, one line for a Python script at the time limit, and
  a clear error for a webhook row without `url`.
- **Done when**: reproduce each error, verify the suggested recovery, and
  document the corrected message. Record any cases still unseen.

### 18. Build a static binary

- **Evidence**:
  [learnings.md](../learnings.md#2026-12-15--binary-portability) records
  that the release binary needs `GLIBC_2.38` and `GLIBC_2.39`. In
  `ubuntu:22.04` it stops with two "version not found" errors. SWE-bench
  images use Ubuntu 22.04. A static build is not tested.
- **Current state**: `Cargo.toml` uses `rusqlite` with bundled SQLite.
  `Cargo.lock` holds `aws-lc-rs` 1.20.0 and `ring` 0.17.14. Each needs a C
  compiler for the target. This machine has `musl-gcc` and the target
  `x86_64-unknown-linux-musl`.
- **Change**:
  1. Run `rustup target add x86_64-unknown-linux-musl`.
  2. Run `CC_x86_64_unknown_linux_musl=musl-gcc cargo build --release
     --locked --target x86_64-unknown-linux-musl`.
  3. Check linkage. Run the packaged binary in `ubuntu:22.04`. Build a
     separate static benchmark executable for suites that require the
     benchmark transport. Record both hashes.
  4. Check Git in Bubblewrap, the CPython download, network certificates,
     terminal signals, and the guide in the container.
- **Done when**: publish a separately labeled static artifact only after
  these checks pass. Retain the current build and document its platform
  requirements if the static build fails.

### 19. Merge a branch with a `WITHOUT ROWID` table

- **Evidence**: [learnings.md](../learnings.md) states that a branch merge
  still cannot snapshot `WITHOUT ROWID` tables. Undo has tracked these
  tables by primary key since 2026-12-14 (`src/undo.rs:98`).
- **Current state**: `public_tables` (`src/wasm/branch.rs:264`) lists each
  public table. `table_rows` (`src/wasm/branch.rs:274`) reads `rowid` from
  each table (`src/wasm/branch.rs:282`).
- **19a. Reject safely**: detect unsupported tables before applying any
  changes. Name the table and reason. Keep the branch available. Verify
  that an attempted merge with an ordinary table and an unsupported table
  leaves both main tables unchanged.
- **19b. Support primary keys**:
  1. Use [undo.rs](../src/undo.rs) as a reference for ordered primary key
     columns. Represent composite keys with typed values. Preserve the
     existing integer path for ordinary tables.
  2. Update snapshots, change detection, conflict checks, and row actions
     in [branch.rs](../src/wasm/branch.rs). Cover inserts, updates, deletes,
     table creation, and replacement. Treat key changes as removal and
     insertion. Respect SQLite key equality and collations. Reject cases
     where equivalence cannot be established.
  3. Preserve atomic merge and journal writes. Update
     [WasmBranchMerge.tla](../formal/WasmBranchMerge.tla) for changed
     assumptions. Retain explicit rejection for unsupported cases.
- **Check**: run `walnut wasm branch race` in disposable workspaces.
  Include single and composite keys, text and binary keys, concurrent
  edits to the same and different rows, key changes, and a late constraint
  failure. Compare main and branch contents with independent queries.
- **Done when**: supported merges copy exactly the intended changes.
  Conflicts and unsupported cases leave no partial merge. Track 19a and
  19b separately. An explicit error completes only 19a.

## Follow-up checks from the research notes

Record each result in the linked note. For unresolved product choices,
document the observed limit and leave the existing behavior in place.

| Item | Investigation | Evidence to record |
| --- | --- | --- |
| 9 | [Heartbeat stalls](formal-verification.md) | Hold a database lock beyond expiry. Record when the driver detects ownership loss and whether any later effect commits. |
| 8, 16 | [Decision proofs](formal-verification.md) | Map SQLite results to each Boolean input. Compare observed decisions with the formal cases, including missing rows. |
| 19 | [Other merge cases](wasm-runtime.md) | Exercise unique value swaps, views, and triggers. Document supported cases and verify atomic rejection for the rest. |
| 15 | [Model Context Protocol cancellation](mcp-client.md) | Stall a socket read. Measure cancellation and timeout. Verify pending call recovery without automatic duplication. |
| 15 | [Scheduling and durability](sqlite-runtime.md) | Measure wake delay under load and check backup recovery after interruption. Distinguish process crashes from power loss. |
| 10 | [Delegation](runtime-guarantees.md) | Trace nested child usage and shared budget exhaustion. Verify one charge per call and one terminal outcome. |
| 12 | [Variable inputs](futamura.md) | Change a threshold and keep a fixed business rule. Check both on unseen data. Fall back to the model on mismatch. |
| 17 | [Compatibility aliases](cli-review.md) | Inventory documented commands and callers. Verify replacements before proposing retirement. |
| 5, 6 | [Git prompts](current-runtime-checks.md) | Compare matched prompts with and without Git. Record first tool, approval, and answer quality. |
