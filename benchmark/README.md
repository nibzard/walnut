# Compare a solo Walnut with a team

Run from the repository root on Linux with Landlock and libseccomp. The default uses synthetic model replies in solo, natural and team modes.
It exercises delegation, concurrent readers, independent verification,
usage accounting and isolation without sending data to a provider.

Build a separate benchmark executable. The regular release excludes the
[benchmark transport](../src/benchmark.rs).

```sh
cargo build --locked --release --features benchmark
cp target/release/walnut target/walnut-bench
cargo build --locked --release
python3 benchmark/run.py --native target/walnut-bench --case finance
python3 benchmark/run.py
```

The Python runner starts Rust under the same restrictions.
The native variant runs the model loop, Python in a WebAssembly sandbox, tools, team workers and
SQLite transactions in Rust. It receives no provider key. Its only model
connection is a socket inherited from the runner. The broker enforces the
request limit for the entire trial. The native worker checks the WebAssembly
runtime with a module that returns 7 before starting the timer.
The timer covers the parent turn and its assignments. The same Python
code reads the journal and calculates usage after the timer stops.

Use `--modes solo natural team independent shared pooled` to run all six
modes. Compare the snapshot hashes, prompt, limits and settings in the
two manifests. The native manifest also records the binary digest.
The offline finance probe reads the meeting notes and checks execution.
Only live trials produce a finance score.

## Run a live comparison

Review the [file list](run.py) and [prompt](prompt.md) first. Live runs
send model inputs, including selected source text, to your configured
provider. The broker reads `OPENAI_API_KEY` and `OPENAI_BASE_URL`.
Each repetition runs every selected mode and can incur substantial charges.

```sh
python3 benchmark/run.py --live --case coordination --repeat 2 --calls 50 --timeout 180
python3 benchmark/run.py --live --case roadmap --modes solo shared independent
python3 benchmark/run.py --live --case parallel --modes solo team pooled --repeat 2 --calls 50 --timeout 180
```

1. The runner snapshots the listed working files once, including local
   edits. It rejects symlinks. It hashes each file and records the prompt,
   arm instructions, models and settings in `manifest.json`.
2. Each arm gets a new process, source copy, home, temporary directory,
   SQLite database, model cache key prefix and empty conversation. Recall
   is disabled. The order alternates each repetition.
3. The solo arm disables delegation. Other modes allow five assignments.
   Natural lets Walnut choose. Team requests delegation with no prescribed
   research method. Shared asks the parent to collect evidence once.
   Independent requests direct inspection by each agent and verification.
4. Results go to the printed directory under `benchmark/.runs/`. The
   directory is hidden and Git ignores it. The trial database and source
   copy are temporary. Keep the matching source revision for review.
5. Check `summary.json` for completion counts and medians over valid
   runs. Inspect each trial for individual tasks, source operations,
   answers and usage. Review failures before comparing medians.

A valid run returns an answer, has a file read or search somewhere
in the trial and completes all assignments. Team, shared and independent
modes require delegation. Only independent requires a dependent task and
source operations by every worker. These checks cover execution. A
nonempty search term can return zero matches. Verify evidence sharing,
source support and verifier behavior manually.

The trace retains journaled call usage, direct message counts (sent and
marked seen), and hashes of nonempty file excerpts by turn. Repeated
excerpts count additional turns that read an identical excerpt. Overlapping
ranges with different content and search results are outside this metric.
Repeated reading can be intentional. When a worker fails, the runner
collects the available trace before removing private state. Usage can omit
in-flight requests. Treat it as a lower bound. Keep failures in the
completion count even when medians exclude them.

## Score the coordination case

Use [four source questions](coordination.md) for a focused comparison.
Award one point for each correct answer with a relevant function and
accurate explanation. Recheck the following reference behavior against
the source snapshot if the implementation changes.

- `model::respond` polls up to eight new direct messages before each main
  request. Messages sent after the poll wait for a later request.
- The startup snapshot in `team::execute` lists up to eight siblings
  with the same budget and parent.
- `team::execute` includes the first 3,000 characters per dependency.
- `team::execute` rejects a different approved directory identity.

Record the proposed improvement separately. Compare the same snapshot,
question and limits. Avoid generalizing this narrow case to large audits.

## Score the parallel case

The [parallel case](parallel.md) asks three questions about separate
modules. Award one point per correctly explained answer with a relevant
function. For this snapshot, `recall-period.sql` spans November 30 through
December 6, 2026 in local time. `fetch` sets a 2,000,000-byte limit
and handles `BodyExceedsLimit`. `run_with_pool` in `src/wasm/cpython.rs`
allows 32,000 characters of Python. `run_python_outcome` gives the script
30 seconds.

The pooled arm uses the team prompt. Its broker gives main model calls
one key per trial and moves the session identity from the first message
of the request to its end. This is a joint experiment. It cannot isolate
the effect of either change. Compare cached input divided by total input,
uncached input, output, elapsed time and scores. The trace lists session,
call type, input, cached input and output in that order. Check first calls
separately. A high overall cache share can come from within-session reuse.

## Score the finance case

The [finance case](finance.md) repeats a five-task review of the Studio
Orah files in `examples/`. The snapshot adds those five files. The
sandbox cannot read `expenses.xlsx`, so agents use `expenses.csv`. It
holds the same 47 claims.

Live runs score each answer automatically against `FINANCE` in
[the runner](run.py). Each matched fact gives one point, up to 11. Each
`FALSE` pattern subtracts one point. The trial JSON lists `missed` and
`false` keys, and `summary.json` reports `median_score`. The patterns check
amounts and IDs, not reasoning. Read each `review-*.md` before you trust
a score.

```sh
python3 benchmark/run.py --live --case finance --modes solo team --repeat 3 --calls 60 --timeout 300
```

The reference answer has these facts. Approved claims total €9,106.35,
pending claims €992.80, and rejected claims €96.00, for €10,195.15 in all.
Training is €310.00 over with all claims and €170.00 under on approved
claims. Travel is €32.20 over in both views. Hotel #41 costs €178.00 a
night against a €160.00 cap. Claims #21, #33 and #44 lack receipts. Taxi
#8 is below the receipt threshold. The meeting notes name Atlas for
invoice 2026-008, but the export names Lumen.

## Score the roadmap case

Score each randomly named `review-*.md` before opening its trial JSON.
Answers may reveal their own strategy. Check claims against the files
with matching hashes. Assign one point for each item below.

- Each of the three ranked recommendations cites a real file and
  function or line. Award one point per recommendation, up to three.
- Each cited implementation supports the specific claim. Award one point
  per recommendation, up to three.
- The answer explains why the top item takes priority.
- It challenges a recommendation with a credible counterargument.
- It identifies an unresolved question and a way to resolve it.
- It gives measurable release checks for all three changes.

Record the score out of ten, unsupported claims and important missed
issues. Compare paired scores, wall time, uncached input, output and
parent share of total tokens. Inspect the specialist and verifier answers
for corrections that reached the final answer. Separate evidence quality
from speed. Synthetic scores and token counts have no predictive value.

## Isolation and limits

The [worker](worker.py) applies [Landlock and seccomp](isolation.py)
before starting the Rust binary. It can read the selected files, Python
runtime libraries and a few system files. It writes only in private
state. It starts without credentials or inherited standard input. Startup
probes reject host file access, source writes and new network sockets.
The source excludes Git history, local databases, benchmark code, results,
research notes and previous audit answers.

The only model channel is an inherited socket to a trusted broker.
The broker accepts the configured response and decision models and
rejects hosted search tools. It has no provider traffic in offline mode.
The request limit counts broker requests per arm, including Luna.
Provider retries and requests already in flight can outlast the worker.
A fresh cache prefix cannot guarantee a cold provider cache. Compare
reported cached tokens. The clock, model service and host load can vary.

Use a trusted checkout, dependencies and broker. These controls limit
accidental disclosure and state reuse. They do not isolate kernel
metadata or defend against hostile native code. Files on the allowlist
can contain sensitive text. Keep secrets out of those files and treat
saved reports as private. Use separate virtual machines for untrusted
runtime changes.

## Compare everyday tasks

Run `bash benchmark/everyday.sh /path/to/baseline /path/to/candidate`
from the repository root. Each directory must contain a trusted
`target/release/walnut` binary and Rust sources. Use the
SQLite command-line program and Linux. This live comparison makes paid
provider calls. It runs the normal read-only local tools in a directory
with eight copied source files. It does not use the isolation broker
described above. Only use source files approved for the provider.

The [runner](everyday.sh) repeats five prompts three times per version.
It reverses version order in round two. A third arm asks the candidate
to use two delegates on the multi-file task. All runs use fresh databases.
Only the continuation task shares a session with a setup turn. The runner
imports the same expenses file before each expense prompt.

The printed directory contains input hashes, databases, answers and
`metrics.csv`. The [measurement query](everyday.sql) includes the scored
parent turn and all tasks in its budget. It excludes setup turns. Calls
include Luna. Errors count result rows with an error at the top level
or inside a batch. Characters count tool output before model encoding.
Inspect the answers separately before comparing timings.

Use the following criteria for the December 2026 snapshot. Check the
reference values again if the source or fixture changes.

| Task | Required evidence |
| --- | --- |
| Repository research | `src/local.rs`, `opened`, absolute and dot-prefixed parts rejected, `O_NOFOLLOW` for intermediate and final components |
| Expenses | 47 rows, 1,019,515 cents, OPS leads with 388,095 cents |
| Code review | Overlapping pending reads can send twice before the status update. The receiver must honor the fallback key `walnut-outbox-{id}` for deduplication. |
| Multiple files | Cite `team.rs` for `LIMITS` (5), `seeds.json` for `max_chars` (8,000), `artifact.rs` for sheet limits (20,000 rows and 100 columns), and `outbox.rs` for delivery attempts (5). |
| Continuation | KESTREL-42 and 15,675 cents |

## Compare three agents on everyday tasks

Run `python3 benchmark/agents.py --agents walnut,pi --runs 3` from the
repository root for 36 paid trials. Use `--tasks research,expenses,files`
for the original set or `--tasks ledger,parcel,retention` for the new set.
Run `python3 benchmark/reference.py` to calculate reference values.
Each agent gets a fresh copy of the relevant files. The runner alternates
order and limits each trial to ten minutes. With no options, all three
agents run once per task. They use `gpt-6.2-sol` through `OPENAI_API_KEY`.

To compare two Walnut builds, use `--agents walnut --binary BASELINE
--candidate CANDIDATE --fixtures PREVIOUS/fixtures --runs 3`. Use the
printed run folder for `PREVIOUS`. Keep the same prompt option. Check
the file and prompt hashes in `manifest.json`. Read `summary.json` for
minimum, median, maximum, and paired differences. Failed runs count
separately. Search and skill counters recognize output and query patterns.
Verify those counts against the journal before drawing conclusions.

Walnut runs with `--allow-local` in a new workspace and imports the
expenses file before its turn. Pi runs in print mode with `--offline`,
without a session, extensions, MCP servers, skills and context files.
`mini` runs with `uvx` in yolo mode and its default prompt. The
[runner](agents.py) sets `MSWEA_CONFIGURED`, or `mini` starts a setup
dialog. It sets `MSWEA_COST_TRACKING` to `ignore_errors`, or `mini`
stops when it cannot price the model.

The script looks for each value next to its name in the answer. Read the
answers before you compare agents. The printed folder holds the answers,
the raw output, the usage and `results.json`.

Pass `--final-answer` to add one sentence to each prompt. The sentence
asks for the complete answer in the final message. `mini` states almost
no answer with and without the sentence, because its default prompt
frames each task as an issue to fix.

The table prints the cost of each run. Pi and `mini` report their own
cost. Walnut stores no cost and no cache writes. The script estimates
its cost from its tokens with the prices in `PRICES` in the runner. It
prices the uncached input of the main model at the cache write price. At
the plain input price, the estimate is up to 16 percent lower.

## Compare tool output

Pass a third directory to [everyday.sh](everyday.sh) to compare three
versions. This mode replaces the team trial with a third version on each
task. It rotates the order across three rounds. The run makes 45 scored
requests plus nine setup requests for the continuation task. Each request
can use multiple paid calls.

## Measure local computation and history previews

Run the offline comparison from the repository root. Use a multiple of
six repetitions to balance the position of each configuration.

```sh
cargo build --release --locked --features benchmark
cp target/release/walnut target/walnut-local-bench
python3 benchmark/local.py --native target/walnut-local-bench --repeat 12
cargo build --release --locked
```

[The runner](local.py) generates 48 claims per seed. Each configuration
starts with the same claims in a new isolated workspace. The runner rotates
the order across seeds. The broker supplies scripted responses and never
calls a provider. The [native worker](../src/benchmark.rs) runs three turns.

1. Read the claims and count the rows.
2. Find the category of claim 17 and sum that category in cents.
3. Recover the exact reference of claim 24 from the first result.

The second turn uses two separate SQL calls, one Python program with
two calls to the runtime or a single SQL query with a subquery. The third turn uses either full history or a preview.
With a preview, the broker executes the suggested journal query through
Walnut. This deliberately measures the cost of retrieving missing evidence.

The runner checks all answers against the fixture, compares journal and
broker counts and exits with an error on any failed trial. Each trial
records the input size and tool output size for every main model request.
Input bytes measure compact UTF-8 JSON for the input array only. They
exclude instructions, tool definitions and Luna. Timing includes loading
the fixture and running the turns. No live token or cost estimate applies.

The printed directory contains a manifest with hashes, individual trials,
`summary.json` with medians and valid counts, and `paired.json` with median
differences by seed. Each difference is the second value minus the first.
Only pairs with two valid runs contribute. Check failures before using
the medians. Use the live finance case to check model behavior. Its summary
now separates main model calls, host calls and tool results.

## Compare live solo finance trials

Use the same [finance prompt](finance.md), source snapshot and runner
for both executables. Save each benchmark build under a separate name.
Run the baseline first in the first pair and the candidate first in
the next pair. Each live trial sends example data to the configured
provider and incurs model charges.

```sh
for binary in target/walnut-bench target/walnut-local-bench target/walnut-local-bench target/walnut-bench
do
  python3 benchmark/run.py --live --case finance --modes solo --calls 50 --timeout 300 --native "$binary"
done
```

Record the four directories printed by the runner in order. Supply the
baseline first in each pair, even when it ran second. For example, with
the directory names stored in shell variables, run this command.

```sh
python3 benchmark/compare.py --pair "$first" "$second" --pair "$fourth" "$third"
```

The [comparison](compare.py) checks matching manifests and consistent
binary order. It reports the median candidate minus baseline change
across complete pairs. It lists failed samples and exits with an error
if a pair is incomplete. Keep the report with the manifests.

Each tool trace groups exec requests by model response. A batch with
multiple calls indicates a single model decision. It does not imply
concurrent execution. The aggregate flag detects common function names
in submitted code. A host call count comes from the SQLite journal.
Python requests include file reads, so a Python count alone cannot show
that the model computed a result locally. Inspect the answers and
missing score patterns as well as the token counts. A single-turn
finance trial cannot measure previews of earlier turns.

The default finance case leaves the workbook unimported. The local
reader handles text files, so the category limits in the binary workbook
can be inaccessible.

The comparison recalculates both scores with the current amount matching
rules and keeps the original scores for reference. Exact numeric boundaries
prevent a travel total of €1,432.20 from matching the €32.20 overrun.
Scores still require a human check for the meaning of each amount.

## Measure reuse of a model-written skill

Build the benchmark binary and run the [learning benchmark](learning.py).
It uses generated binary data. A live run sends requests to the configured
provider. Two repetitions run one training task and four evaluation tasks.

```sh
cargo build --release --locked --features benchmark
cp target/release/walnut target/walnut-learn-bench
python3 benchmark/learning.py --live --native target/walnut-learn-bench --repeat 2
cargo build --release --locked
```

The training prompt describes a binary record layout and asks the model
to write, store and execute a Python skill. The runner checks the signed
total independently. It requires the executed source to match the saved
body. Only that one SQLite skill transfers to the warm workspace.
Every trial starts in a separate process with a new database. The cold
workspace gets no learned skill. Both receive the same prompt and file
within a pair. The runner alternates order and changes the data per pair.

The summary reports exact answers and skill execution separately.
Differences are warm minus cold over pairs with two correct answers.
The training token count is separate. A failed transfer returns a
nonzero exit code. The task names the skill and describes the format.
It measures reuse given a hint. It does not assess spontaneous discovery
or inferring a format from bytes alone.

## Measure automatic skill discovery

Build the native benchmark and run [discovery.py](discovery.py).
Two repetitions make eleven live turns including training.

```sh
cargo build --release --locked --features benchmark
cp target/release/walnut target/walnut-discovery-bench
python3 benchmark/discovery.py --live --native target/walnut-discovery-bench --repeat 2
cargo build --release --locked
```

The model creates and verifies a Python skill and writes its description.
Each evaluation starts with a new workspace and chat recall disabled.
The runner reverses the order on alternate seeds. It checks the answer,
candidate list, routing decision and executed source independently.

| Condition | Transferred skill | Discovery | Request |
|---|---|---|---|
| Cold | No | On | Compute the total |
| Manual | Yes | Off | Compute the total |
| Automatic | Yes | On | Compute the total |
| Named | Yes | On | Compute the total with an explicit skill hint |
| Control | Yes | On | Count bytes and skip the total |

Compare the first three conditions on identical prompts. A correct
answer can come from newly generated code. Check the execution count
before attributing a result to reuse. The control checks for unnecessary
execution. The summary includes calls, usage and elapsed time. The
older learning benchmark disables discovery to preserve its manual
lookup comparison.

## Replay skill discovery offline

Run the [ranking replay](ranking.py) from the repository root. It makes no
model calls and uses disposable workspaces.

```sh
cargo build --release --locked
python3 benchmark/ranking.py
python3 benchmark/ranking.py --journal ~/.walnut.db
```

[Skill discovery](../sql/skills.sql) offers eight candidates for each
request. The replay compares three rankings. Each runs with the first 12
request terms and with all terms. It reads the stop list and the
leading-term bound from [the shared rules](../sql/terms.txt). Both variants
keep complete names with hyphens or underscores for exact matching.

- `alphabetical` fills free slots in name order after exact names. The
  runtime used it before December 13, 2026.
- `matched` orders candidates by the number of matched terms. It is the
  current query.
- `bm25` ranks an FTS5 index of the skill name and description. The index
  uses the porter tokenizer.

The designed cases pair a request with one target skill. A named request
states the skill name. A described request states the task in the words of
the skill name. A natural request uses inflected words. A late request
states the task after the twelfth term. Four more cases replay the two
discovery prompts with the learned skill under two names. Each catalog
holds the starter skills, 12 learned-style skills and 0, 20, 50 or 90
distractor skills. The summary counts the targets that each ranking
offers. The runner stops if the binary and the Python engine return
different lists.

`--journal` replays the prompts of one workspace with its own catalog. It
opens the database read-only and saves no prompt text. It counts the
recorded candidate lists that each ranking reproduces and the lists that
it changes. Without saved skill runs, a journal has no target and cannot
score relevance.

The designed cases isolate each mechanism. They do not estimate rates for
a real workspace. Latency is the median of 200 queries in the Python
engine. Its hash function runs in Python, so compare rankings and ignore
the absolute time.

December 13, 2026 snapshot. Offered targets out of 44:

| Catalog rows | `alphabetical` | `matched` | `bm25` |
| --- | --- | --- | --- |
| 40, first 12 terms | 13 | 33 | 34 |
| 130, first 12 terms | 2 | 32 | 34 |
| 40, all terms | 16 | 43 | 44 |
| 130, all terms | 2 | 42 | 44 |

The alphabetical order offered 2 of 44 targets at 130 catalog rows.
Ranking by matched terms with all terms offered 42. The bm25 ranking with
all terms offered 44. The 12-term cap removed each of the ten late
requests. Exact names did not help. A hyphenated name never equals one
term. The `matched` ranking missed two natural requests, where a sibling
skill matched the same number of terms. Per query, `alphabetical` took
0.8 ms, `matched` took 5.3 ms with all terms and `bm25` took 0.9 ms, plus
a 0.5 ms index build.

The runtime adopted `matched` with all terms on December 13, 2026. A
rerun reproduced the table above. The [runtime](../src/chat/recall.rs) keeps the
first 12 terms for two lookups: the past-chat search and the rule that
offers `specialize`. With a scripted model reply and 130 catalog rows, a
turn with four terms took 44 ms before and after the change. A paste of
10,000 terms took 0.63 s, against 0.05 s before. The cost of the scan
grows with the terms and with the catalog rows. Without the bound, the
`specialize` rule added about 1.5 s to a large paste for each earlier
large paste among the last 40 requests. See the
[research note](../notes/skill-discovery.md).

The journal replay used 40 prompts and 28 starter skills. The
alphabetical query reproduced 11 of 14 recorded lists, which it produced.
`matched` with all terms reproduced 7. It changed four skill sets and one
order. It lengthened the mean list from 1.1 to 1.25 skills. `bm25` with
12 terms and with all terms changed four and eight lists. It lengthened
the mean list to 1.4 and 1.5 skills. Without targets, treat these as
changes and not gains.

## Compare learning over time

Build the release binary, then run the [longitudinal benchmark](longitudinal.py).
It uses disposable workspaces and a local server with scripted replies.
It runs without provider credentials by default.

```sh
cargo build --release --locked
python3 benchmark/longitudinal.py --repeats 12
```

Pass `--baseline PATH` to run the original learner with a saved Walnut
binary. Otherwise the same binary runs all three modes. In the original
mode, scripted replies use only the built-in learner. In general mode
the model proposes a procedure after two completed computations. A later
turn supplies an unseen input. A separate turn verifies the proposal.
The benchmark adds data, exercises reuse, changes the schema and checks
the fallback. A final trial offers an older result and a procedure that
fits only its training examples. Both must fail verification.

The output has one JSON record per trial. Each step includes elapsed
seconds, model calls, request bytes and synthetic token counts. A local
Python calculation checks the expected output independently. Totals
include training and recovery. The `training_` fields count extra turns
for the proposal and its check. Automatic checks run inside normal
turns. Their recorded time is already in the totals.

To ask the configured provider for three procedures, pass
`--live-proposals`. This sends the editable `specialize` procedure and
synthetic training inputs and code. It can incur charges. The provider
receives no holdout examples. The runner reports provider usage separately
under `live_proposal`. Other responses remain scripted. A failed trial
stops the run. The benchmark measures execution and transfer under a
fixed call plan. It cannot establish routing quality or token savings.

## Track the premise on each major change

The [premise benchmark](premise.py) measures if Walnut turns repeated
inference into computation. Run it before and after a major change. It
needs `valgrind` and the CPython runtime. It uses scripted replies and no
provider key.

```sh
cargo build --profile ci --locked
python3 benchmark/premise.py
```

Ten task families run 20 times each in one workspace. The data grows
three times. The schema changes once. Two requests in each family look
like the learned task but need a different answer. Python calculates each
expected answer independently.

| Field | Meaning | The run fails if |
| --- | --- | --- |
| `avoided` | Repeats that finish with zero model calls | It falls |
| `direct` | Repeats that finish with no call of the main model | It falls |
| `coded` | Repeats that a learned program answers | It falls |
| `wrong` | Incorrect answers from learned programs | It is not zero |
| `learn` | Median tasks before a learned program answers | It rises |
| `instructions` | Median processor instructions for a learned answer | It rises by more than 5% |

The scripted model uses a skill only if Walnut offers it in the request.
`missed_discovery` counts the valid skills that Walnut did not offer.
The targets are 90% for `avoided` and 2 for `learn`.

The suite sets `direct` to `2`. Its scripted Luna is always correct, so
`direct` tests the runtime and not the judgment of Luna.
`luna_on_traps` counts the lookalike requests that used a Luna call.

`instructions` covers the full `walnut run` process for the eight SQL
families. It excludes the two Python families, because CPython does not
finish under `valgrind`. The count depends on the build profile, the
compiler and the processor. Compare only builds from the same setup.
It is a substitute for energy, not a measurement in joules.

The result compares with [premise.json](premise.json). After an intended
change, run the benchmark with `--update` and review the new values. If
you edit the suite, run `--update` on the base commit first.

### Test Luna on lookalike requests

The [lookalike test](lookalikes.py) trains ten skills and then sends 392
requests: 280 lookalikes, 56 reworded requests, and 56 repeated requests.

```sh
python3 benchmark/lookalikes.py
python3 benchmark/lookalikes.py --luna measure --jobs 8 --json measure.json
python3 benchmark/lookalikes.py --luna live --jobs 8
```

The first command uses a scripted Luna that accepts each match. It shows
which requests only Luna can reject. It needs no key and has no cost.
`measure` records each probability of the provider. `live` applies the
limits of Walnut and fails if one lookalike gets a direct answer. These
two modes send synthetic requests to the provider. On 2026-12-23, one
`measure` run used 760 calls and 684,296 input tokens.

The [second set of wordings](lookalikes-2.json) has 310 lookalikes and 50
reworded requests. Each wording is different, and each one runs once. The
limits of Walnut were fixed before this set was written.

```sh
python3 benchmark/lookalikes.py --luna live --jobs 8 \
  --wordings benchmark/lookalikes-2.json --values 1
```

The test fails if a direct answer is wrong. This includes a correct
request that gets the wrong skill or the wrong values. On 2026-12-23, it
failed with 2 wrong answers in 300 lookalikes that reached Luna.

## Measure the WebAssembly runtime

Run the [WebAssembly benchmark](wasm_os.py) from the repository root. It
uses temporary workspaces and a local model stub. It makes no provider
calls. It needs the CPython interpreter that Walnut downloads on first
use.

```sh
cargo build --release --locked
python3 benchmark/wasm_os.py
```

Pass `--binary PATH` to test another executable. The script prints one
JSON report with four suites. Each time includes the start of the
command-line program.

| Suite | It measures |
| --- | --- |
| `udf_vtab` | A SQL call of `wasm_eval`, and `wasm_vtab` over 1,000 rows |
| `effects_branch` | A module with three effects, the replay of that call, and a race of three candidates |
| `tier2_futamura` | A Python skill that Walnut compiles to WebAssembly. The script stops if the module and the Python code give different sums |
| `cpython_wasi` | A Python script that reads a file and writes a table. It also measures the undo of that turn |

The `cpython_wasi` suite reports an `error` when the interpreter is not
installed. The [runtime note](../notes/wasm-runtime.md) holds recorded
results.

## Measure a swarm of Lua actors

Run the [swarm matrix](swarm_matrix.py) and the
[AG News benchmark](swarm_hf.py) from the repository root. Each script
starts Walnut in `swarm-bench` mode, which needs the `benchmark` feature.
Both scripts use temporary workspaces and make no model calls.
`swarm_hf.py` downloads 1,000 rows of `fancyzhx/ag_news` from the Hugging
Face Datasets Server.

```sh
cargo build --profile ci --locked --features benchmark
python3 -I benchmark/swarm_matrix.py --bin target/ci/walnut --out benchmark/.runs/swarm-matrix.json
python3 -I benchmark/swarm_hf.py --bin target/ci/walnut --out benchmark/.runs/swarm-hf.json
```

`swarm-bench` runs N sandboxed Lua actors on one workspace. Each actor
reads a slice of rows, computes in Lua, and stores one result row for each
input row.

| Mode | Connection of an actor | Commit |
| --- | --- | --- |
| `shared_wal_rw` | Its own connection in WAL mode. A busy handler retries for 5 seconds, as `busy_timeout=5000` does. | Each actor writes its result rows. |
| `shared_wal_ro_batch` | A read-only connection. | The coordinator commits all results in one transaction. |
| `isolated_copy` | A connection to a private copy of the workspace. | The coordinator merges each copy back. |

Each cell does one warm-up run and three measured runs with the same
actors and thread count. The scripts print the median of the measured runs.
They stop when an actor fails or a result row is missing. `swarm_matrix.py`
takes `--grids` to select the grids, and `--repeat`, `--actors`, and
`--threads` to change the sizes. Pass `--dir` to put the workspaces on
another file system. `swarm_hf.py` takes `--tuned` to use the Walnut busy
backoff with the SQLite memory statistics off, and `--cache` to reuse the
downloaded pages.

The [swarm I/O note](../notes/swarm-io-experiment.md) holds the measured
results of 2026-12-24 and the bottleneck analysis.

## Checks before a release

Use a clean checkout and disposable workspaces. Record the date, revision,
archive checksum, extracted binary checksum, host, command, and result in
[the guide record](../notes/guide-checks.md). Use the packaged executable
for each guide step. Keep benchmark builds separate. Record the executable
digest with each result. A dash means no verified candidate result yet.
Check the [backlog](../notes/improvement-plan.md#15-close-the-check-backlog-and-add-a-release-checklist)
for the original evidence. Never tag a candidate with a missing required result.

The results of the release `v0.5.5` are in
[its record](../notes/guide-checks.md#the-release-v055). The release has two
missing live results: Authorization at a real provider, and the live
comparison. The results of the release `v0.5.0` are in
[its record](../notes/guide-checks.md#the-release-v050). That release has three
missing live results. The Candidate column holds the results of 2026-12-20 on revision
`20d4460` and its packaged executable `831fff3cc6510e7f`. The
[record](../notes/guide-checks.md#the-merge-and-the-candidate-20d4460)
holds the digests, the numbers, and the missing results. The results of
`a7effa8`, `d9221c7`, and `4a54e41` are in
[the record of `a7effa8`](../notes/guide-checks.md#release-checks-on-a7effa8),
[the record of `d9221c7`](../notes/guide-checks.md#release-checks-on-d9221c7),
and [the record of `4a54e41`](../notes/guide-checks.md#release-checks-on-4a54e41).

| Path | Command or procedure and expected result | Candidate |
| --- | --- | --- |
| Source and archive | Run `bash benchmark/package.sh REVISION [FOLDER]` from a clean checkout. It refuses a dirty tree, builds with `cargo build --release --locked` and a remap of the build folder, compares the unpacked files with `sha256sum`, and copies the archive and the unpacked files to a new FOLDER. On one machine, a rebuild of the same revision has the same digest. Publish the archive that you check. | Pass. The archive is `dbc93d39e3009ba4` and the executable is `831fff3cc6510e7f`. Three builds of the same sources gave one digest of the executable. |
| Upgrade | Run `python3 benchmark/upgrade.py PATH NAME=OLD_BINARY`. Create a workspace with each prior tag. Upgrade twice. Compare user rows and edited skills. Check all previous seed hashes. | Pass: 242 of 242 checks with six old builds and a copy of a real workspace. The history has 28 commits of `sql/seeds.json`. |
| Invalid old data | `upgrade.py` upgrades an outbox and a `_wasm_effects` table with bad rows. Check the notice and the unchanged rows. | Pass: the upgrade succeeds, each bad table gives one notice, and no bad row changes. |
| Backup and recovery | Run `python3 benchmark/backup.py PATH`. It exercises `backup`, `restore`, and `--fresh`, with cancellation, concurrent access, pending work, and invalid input. | Pass: 84 of 84 checks. |
| Folder, permission, and lease recovery | Run `python3 benchmark/recovery.py PATH`. Check journal results and contention. | Pass in the modes `folder`, `same`, `other`, `none`, and `old`. |
| Parent and child completion | Run `python3 benchmark/team.py PATH`. Fail, cancel, and exhaust child budgets. Check one parent end and terminal records. | Pass: 32 of 32 checks. |
| Team lease and retries | `team.py` stops a branch worker and retries. Check one task owner and one result. | Pass: `lease-one-owner`, `lease-result`, `retry-owner`, `retry-result`, `crash-retry`, and `crash-child`. |
| Merge cancellation | `team.py` cancels before merge. Check no partial write or delivery. | Pass: the five `merge-cancel` checks. |
| Model errors | Run `python3 benchmark/faults.py PATH`. Return an incomplete response. Interrupt a retry. Check error reporting and prompt cancellation. | Pass: 16 of 16 checks. |
| Messages to the model | Run `python3 benchmark/messages.py PATH` from the repository root. Each denied, stopped and failed call must show its repair. | Pass: 34 of 34 cases. |
| Request layout | Run `python3 benchmark/prefix.py PATH` from the repository root. All checks must pass for steps, a compaction inside a turn and a compaction that opens a turn. | Pass: 67 of 67 checks. |
| Compaction | `faults.py` runs the smoke cases `compact-mid-turn` and `compact-next-turn`, then forces compaction with unread mail. Verify delivery once and retained history limits. | Pass: 10 of 10 checks. |
| WebAssembly | Run `python3 benchmark/wasm_os.py --binary PATH`. Check branch outbox refusal and pending host recovery. | Pass: four suites, replay and race match, parity 6 of 6, the CPython turn reverts cleanly. |
| Merge by primary key | Run `python3 benchmark/branch_keys.py --binary PATH` from the repository root. All six races must pass: a composite key, a binary key and a key of an unsupported type. | Pass: 6 of 6 checks. |
| Tool servers | Run `python3 benchmark/mcp.py PATH`. Check ordered replay, error results, interrupted calls and grant changes after detach. | Pass: 33 of 33 checks. |
| Authorization | Run `python3 benchmark/authorization.py PATH`. A mock provider checks the client registration, the sign-in request, the token exchange, the refresh, a denied sign-in, a wrong state, the question for an agent, and the procedure for a person. For a real provider, run `python3 benchmark/authorization.py PATH --url URL` with a dedicated account. Sign in in a browser on any computer. Paste the address of the last page of the sign-in. Type `1` at the question. The answer `2` fails the check. When the turn ends, type `/exit` and send no other message in that chat. The record is in `~/.cache/walnut/authorization/result.txt`. [The steps for a person](../notes/guide-checks.md#the-check-with-a-real-provider) name the kit with the candidate on the machine of the check. | Mock provider: 28 of 28 checks with the script of commit `927e86f`. The kit passes 9 of 9 against a mock provider in a pseudo-terminal with a typed address, also when the tool returns an error. Real provider: no result on this executable. The person must run the kit once. The last run at Notion gave 8 of 9 on `7e0528ab…` on 2026-12-20, with the script before commit `927e86f`. |
| Skills | Run `python3 benchmark/skills.py PATH`. Run a learned tool call with new inputs. Check routing, verification, and review thresholds. | Pass: 34 of 34 checks. |
| SQL limits | `faults.py` triggers a query timeout. Check rollback and the next query. | Pass: 5 of 5 checks. |
| Search and imports | Run `python3 benchmark/sources.py PATH`. Verify a web result with a live model and compare it with an independent source. Import an invalid workbook and inspect the error. | Offline: 45 checks pass and one is skipped. Live: no result on this executable. |
| Permissions | Run `python3 benchmark/permissions.py PATH`. Check delivery refusal under `--yolo`, local delegation approval, and Git in Bubblewrap. | Pass: 50 of 50 checks. |
| Schedules | Run `python3 benchmark/schedules.py PATH`. Force a retry and suspension. Check job state and wake time. | Pass: 91 of 91 checks. |
| Redirects and artifacts | `sources.py` resolves a redirect with a live model and compares exported bytes with the saved file. | Offline: the check of a redirect is skipped, because Walnut refuses a private address. Live: no result on this executable. |
| Command input | Run `python3 benchmark/input.py PATH`. Redirect input to fresh, continued, paused, and nested calls. Check exit status and structured output. | Pass: 56 of 56 checks. |
| Formal models | Run [the model checks](../formal/README.md). Verify expected counterexamples separately. | Pass: eight TLC models and five Lean files. The two expected counterexamples reproduce: `RuntimeWaste` violates `NoWaste`, and `McpCallRetry` violates `AtMostOnce`. |
| Live comparison | Run `bash benchmark/everyday.sh BASELINE CANDIDATE`. Read all answers and compare usage. | No result on this executable. On `7e0528ab…`, 33 trials were `ok`, with all facts correct on both arms. |
| Review | Verify each finding against the candidate. Record remaining limitations. | In progress. The preview found three failures in two check scripts, and commit `9ccc3ee` repairs them. It found no defect in Walnut on this executable. One defect of earlier builds stays open: row 20 of the plan. |

## Context and recovery

Run `python3 benchmark/prefix.py target/ci/walnut` from the repository
root with the Python runtime installed. This uses a scripted provider.
The checks cover long results, team mail, permission changes between
turns, workspace snapshots and both kinds of automatic compaction.

Run `python3 benchmark/context.py target/ci/walnut` for nine paid model
runs in temporary workspaces. Add `--routed` to enable Luna routing and
draft review. Use `--rounds 1` for one run per mode. The script rotates
mode order and uses the same ledger size in each group of three runs.
It checks the receipt count and final answer against the database.
Repeated reads count exact repeated read commands after normalization.
The recovery flag detects references to the journal or recovery skill.
It does not prove which evidence the model used. The cost estimate uses
the rates in [agents.py](agents.py) for all calls, including summaries.
See the [results and limits](../notes/advent-of-harnesses.md).

## Measure complete inputs

Run the [complete-inputs benchmark](complete_inputs.py) from the
repository root with the Python runtime installed. It uses temporary
workspaces and a local model stub. It makes no provider calls.

```sh
cargo build --profile ci --locked
python3 benchmark/complete_inputs.py --repeat 5 --turns \
  --json benchmark/.runs/complete-inputs.json \
  --bin base=target/walnut-before \
  --bin candidate=target/ci/walnut:query,paste
```

Each `--bin NAME=PATH[:FEATURES]` adds one executable. The features tell
the script which interfaces the scripted replies can use: `query` for
`walnut.query` and `paste` for a file block. The script runs each task on
each executable in a new workspace. It exits with code 1 when one run is
not correct.

| Task | Turns | The script checks |
| --- | --- | --- |
| `recover` | Two programs fail in turn 1. Turn 2 recovers both from the journal. | The SHA-256 of each recovered file equals the digest of the original. |
| `meals` | Read a CSV with 207 rows and 55 days. Compare it with a copy in which one amount is 250 higher. Read the file again in a new session. | The 55 daily totals equal the totals of the generator. Only `2026-10-11` changes, by 250. |

For each turn the script records the model requests, the read statements,
the request bytes, the new bytes after the longest common prefix with the
previous request, the bytes of the model rows, the journal bytes, and the
effects by kind. `--turns` prints one line for each turn. `--json` keeps
all runs.

The stub reports a fixed token usage. Request bytes, new bytes, and model
bytes are the proxies for input tokens, uncached input tokens, and output
tokens. The script does not measure tokens, model latency, or the method
that a live model selects. The scripts for the old interfaces use the
fewest calls that these interfaces need, so the old cost is a lower bound.
The [results](../notes/2026-12-19-complete-inputs.md) compare three builds.
