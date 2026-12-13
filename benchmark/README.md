# Compare a solo Walnut with a team

Run from the repository root. The default uses synthetic model replies in solo, natural and team modes.
It exercises delegation, concurrent readers, independent verification,
usage accounting and isolation without sending data to a provider.

```sh
uv run python3 benchmark/run.py
```

This requires a Linux x86-64 or ARM64 host with Landlock version 3 or
later, `libseccomp.so.2`, and the project virtual environment. The runner
fails if it cannot apply the restrictions. No container service or root
access is needed.

## Compare the native and Python runtimes

Build a separate benchmark executable. The regular release excludes the
[benchmark transport](../src/benchmark.rs).

```sh
cargo build --locked --release --features benchmark
cp target/release/walnut-rs target/walnut-bench
cargo build --locked --release
uv run python3 benchmark/run.py --native target/walnut-bench --case finance
uv run python3 benchmark/run.py --case finance
```

The Python runner starts both variants under the same restrictions.
The native variant runs the model loop, Monty, tools, team workers and
SQLite transactions in Rust. It receives no provider key. Its only model
connection is a socket inherited from the runner. The broker enforces the
request limit for the entire trial. The native worker checks Monty with
a calculation before starting the timer. The Python worker checks Lua.
Both timers cover the parent turn and its assignments. The same Python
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
uv run python3 benchmark/run.py --live --case coordination --repeat 2 --calls 50 --timeout 180
uv run python3 benchmark/run.py --live --case roadmap --modes solo shared independent
uv run python3 benchmark/run.py --live --case parallel --modes solo team pooled --repeat 2 --calls 50 --timeout 180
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

- `Agent._model` polls up to eight new direct messages before each main
  request. Messages sent after the poll wait for a later request.
- `Agent._route` filters open assignments by owner. A separate startup
  snapshot in `team.execute` lists up to eight siblings.
- `team.execute` includes the first 3,000 characters per dependency.
- `team.execute` rejects a different approved directory identity.

Record the proposed improvement separately. Compare the same snapshot,
question and limits. Avoid generalizing this narrow case to large audits.

## Score the parallel case

The [parallel case](parallel.md) asks three questions about separate
modules. Award one point per correctly explained answer with a relevant
function. For this snapshot, `recall_window` spans November 30 through
December 6, 2026 in local time. `fetch` accepts exactly 2,000,000 bytes
for its size check. `run_lua` allows 32,000 characters and four seconds.

The pooled arm uses the team prompt. Its broker gives main model calls
one key per trial and moves the session identity from the instructions
to the end of each request. This is a joint experiment. It cannot isolate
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
uv run python3 benchmark/run.py --live --case finance --modes solo team --repeat 3 --calls 60 --timeout 300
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
before importing the snapshot. It can read the selected files, Python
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

See the [first live coordination comparison](../notes/coordination-benchmark.md) for scores and limits.

See [team research](../notes/team-research.md) for the updated coordination and parallel results.

## Compare everyday tasks

Run `bash benchmark/everyday.sh /path/to/baseline /path/to/candidate`
from the repository root. Each directory must contain a trusted
`walnut/` package compatible with the current uv environment. Use the
SQLite command-line program and Linux. This live comparison makes paid
provider calls. It runs the normal read-only local tools in a directory
with seven copied source files. It does not use the isolation broker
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
| Repository research | `walnut/local.py`, `opened`, absolute and dot-prefixed parts rejected, `O_NOFOLLOW` for intermediate and final components |
| Expenses | 47 rows, 1,019,515 cents, OPS leads with 388,095 cents |
| Code review | Overlapping pending reads can send twice before the status update. The receiver must honor the fallback key `walnut-outbox-{id}` for deduplication. |
| Multiple files | Cite `team.LIMITS` (5), `db.DEFAULTS` (8,000), `workspace.ROWS` and `COLUMNS` (20,000 and 100), and `outbox.deliver` (5). |
| Continuation | KESTREL-42 and 15,675 cents |

## Compare tool output

Pass a third directory to [everyday.sh](everyday.sh) to compare three
versions. This mode replaces the team trial with a third version on each
task. It rotates the order across three rounds. The run makes 45 scored
requests plus nine setup requests for the continuation task. Each request
can use multiple paid calls.

From the working tree used for the [output study](../notes/tool-output.md),
prepare separate copies. The commands leave the installed package unchanged.

```bash
variants=$(mktemp -d)
mkdir "$variants"/{base,focus,tools}
cp -r walnut "$variants/base/"
cp -r walnut "$variants/focus/"
(cd "$variants/focus" && git apply -) < benchmark/variants/focused-output.patch
cp -r "$variants/focus/walnut" "$variants/tools/"
(cd "$variants/tools" && git apply -) < benchmark/variants/read-controls.patch
bash benchmark/everyday.sh "$variants/base" "$variants/focus" "$variants/tools"
```

The first patch changes the local instructions and the starter batch
skill. The second adds optional parameters. Use `limit` from 1 to 30
for search matches and `paths_only=true` to return distinct file paths.
Use inclusive `start_line` and `end_line` for text files up to 512,000
bytes. Line numbers start at one. Use the returned absolute byte offset
with the same range to continue. Both local operations accept a positive
`max_chars` that can only lower the existing output budget. A budget too
small for the response format can return an error.

## Measure local computation and history previews

Run the offline comparison from the repository root. Use a multiple of
six repetitions to balance the position of each configuration.

```sh
cargo build --release --locked --features benchmark
cp target/release/walnut-rs target/walnut-local-bench
uv run python3 benchmark/local.py --native target/walnut-local-bench --repeat 12
cargo build --release --locked
```

[The runner](local.py) generates 48 claims per seed. Each configuration
starts with the same claims in a new isolated workspace. The runner rotates
the order across seeds. The broker supplies scripted responses and never
calls a provider. The [native worker](../src/benchmark.rs) runs three turns.

1. Read the claims and count the rows.
2. Find the category of claim 17 and sum that category in cents.
3. Recover the exact reference of claim 24 from the first result.

The second turn uses two separate SQL calls, one Monty program with
two host calls or a single SQL query with a subquery. The third turn uses either full history or a preview.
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
  uv run python3 benchmark/run.py --live --case finance --modes solo --calls 50 --timeout 300 --native "$binary"
done
```

Record the four directories printed by the runner in order. Supply the
baseline first in each pair, even when it ran second. For example, with
the directory names stored in shell variables, run this command.

```sh
uv run python3 benchmark/compare.py --pair "$first" "$second" --pair "$fourth" "$third"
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
can be inaccessible. Add `--budget-sheet` to both runs to include only
category names and limits from the workbook in the prompt. The model
still calculates actual spending and differences. The manifest includes
the exact prompt. Keep these trials separate from the default case.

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
cp target/release/walnut-rs target/walnut-learn-bench
uv run python3 benchmark/learning.py --live --native target/walnut-learn-bench --repeat 2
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
cp target/release/walnut-rs target/walnut-discovery-bench
uv run python3 benchmark/discovery.py --live --native target/walnut-discovery-bench --repeat 2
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
