# Release checks and benchmarks

Run each script from the repository root on Linux. The scripts use
temporary workspaces and scripted model replies. They need no provider
key, except where a section says so. The [smoke suite](../smoke/run.py)
runs on each change. These checks run before a release or after a major
change.

## Checks before a release

Use a clean checkout and disposable workspaces. Record the date, revision,
archive checksum, extracted binary checksum, host, command, and result in
[the guide record](../notes/guide-checks.md). Use the packaged executable
for each guide step. Keep benchmark builds separate. Record the executable
digest with each result.
Never tag a candidate with a missing required result.

The [guide record](../notes/guide-checks.md#the-release-v055) holds the
results of each release and its open checks.

| Path | Command or procedure and expected result |
| --- | --- |
| Source and archive | Run `bash benchmark/package.sh REVISION [FOLDER]` from a clean checkout. It refuses a dirty tree, builds with `cargo build --release --locked` and a remap of the build folder, compares the unpacked files with `sha256sum`, and copies the archive and the unpacked files to a new FOLDER. On one machine, a rebuild of the same revision has the same digest. Publish the archive that you check. |
| Upgrade | Run `python3 benchmark/upgrade.py PATH NAME=OLD_BINARY`. Create a workspace with each prior tag. Upgrade twice. Compare user rows and edited skills. Check all previous seed hashes. |
| Invalid old data | `upgrade.py` upgrades an outbox and a `_wasm_effects` table with bad rows. Check the notice and the unchanged rows. |
| Backup and recovery | Run `python3 benchmark/backup.py PATH`. It exercises `backup`, `restore`, and `--fresh`, with cancellation, concurrent access, pending work, and invalid input. |
| Folder, permission, and lease recovery | Run `python3 benchmark/recovery.py PATH`. Check journal results and contention. |
| Parent and child completion | Run `python3 benchmark/team.py PATH`. Fail, cancel, and exhaust child budgets. Check one parent end and terminal records. |
| Team lease and retries | `team.py` stops a branch worker and retries. Check one task owner and one result. |
| Merge cancellation | `team.py` cancels before merge. Check no partial write or delivery. |
| Model errors | Run `python3 benchmark/faults.py PATH`. Return an incomplete response. Interrupt a retry. Check error reporting and prompt cancellation. |
| Messages to the model | Run `python3 benchmark/messages.py PATH` from the repository root. Each denied, stopped and failed call must show its repair. |
| Request layout | Run `python3 benchmark/prefix.py PATH` from the repository root. All checks must pass for steps, a compaction inside a turn and a compaction that opens a turn. |
| Compaction | `faults.py` runs the smoke cases `compact-mid-turn` and `compact-next-turn`, then forces compaction with unread mail. Verify delivery once and retained history limits. |
| WebAssembly | Run `python3 benchmark/wasm_os.py --binary PATH`. Check branch outbox refusal and pending host recovery. |
| Merge by primary key | Run `python3 benchmark/branch_keys.py --binary PATH` from the repository root. All six races must pass: a composite key, a binary key and a key of an unsupported type. |
| Tool servers | Run `python3 benchmark/mcp.py PATH`. Check ordered replay, error results, interrupted calls and grant changes after detach. |
| Authorization | Run `python3 benchmark/authorization.py PATH`. A mock provider checks the client registration, the sign-in request, the token exchange, the refresh, a denied sign-in, a wrong state, the question for an agent, and the procedure for a person. For a real provider, run `python3 benchmark/authorization.py PATH --url URL` with a dedicated account. Sign in in a browser on any computer. Paste the address of the last page of the sign-in. Type `1` at the question. The answer `2` fails the check. When the turn ends, type `/exit` and send no other message in that chat. The record is in `~/.cache/walnut/authorization/result.txt`. [The steps for a person](../notes/guide-checks.md#the-check-with-a-real-provider) name the kit with the candidate on the machine of the check. |
| Skills | Run `python3 benchmark/skills.py PATH`. Run a learned tool call with new inputs. Check routing, verification, and review thresholds. |
| SQL limits | `faults.py` triggers a query timeout. Check rollback and the next query. |
| Search and imports | Run `python3 benchmark/sources.py PATH`. Verify a web result with a live model and compare it with an independent source. Import an invalid workbook and inspect the error. |
| Permissions | Run `python3 benchmark/permissions.py PATH`. Check delivery refusal under `--yolo`, local delegation approval, and Git in Bubblewrap. |
| Schedules | Run `python3 benchmark/schedules.py PATH`. Force a retry and suspension. Check job state and wake time. |
| Redirects and artifacts | `sources.py` resolves a redirect with a live model and compares exported bytes with the saved file. |
| Command input | Run `python3 benchmark/input.py PATH`. Redirect input to fresh, continued, paused, and nested calls. Check exit status and structured output. |
| Formal models | Run [the model checks](../formal/README.md). Verify expected counterexamples separately. |
| Live comparison | Run `bash benchmark/everyday.sh BASELINE CANDIDATE`. Read all answers and compare usage. |
| Review | Verify each finding against the candidate. Record remaining limitations. |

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
| `cpython_wasi` | A Python script that reads a file and writes a table. It also measures the undo of that turn |

The `cpython_wasi` suite reports an `error` when the interpreter is not
installed. The [runtime note](../notes/wasm-runtime.md) holds recorded
results.
