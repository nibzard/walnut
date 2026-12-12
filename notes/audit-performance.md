# Walnut audit performance

2026-12-12. Sources include local journal turn 371, team budget 3, tasks 8–12,
[model history](../walnut/agent.py), [delegation](../walnut/team.py),
[store setup](../walnut/db.py), and [session selection](../walnut/cli.py).

The turn took about 112 seconds. Usage from the user row through the end
includes 80 model calls and 12 Luna calls. Input totaled 855,486 tokens,
including 695,114 cached tokens. Output totaled 16,526 tokens. The five
workers used 796,520 tokens. Eight of 85 result rows start with an error.
Task 8 counted earlier teams in its sample through usage row 194.
Filter by budget and parent turn before comparing teams.

Four concurrent tasks took 37 to 76 seconds. The parent assigned the
verifier after all four finished. No queued verifier could use a free slot.
Task 8 took 20 model calls and 73.6 seconds of model time.

Local smoke checks used timeit medians. Five fresh interpreter runs
took 21 ms for pass, 130 ms for importing walnut.cli and 85 ms for
importing openpyxl alone. These times overlap. With a temporary database
and an open owner connection, five batches of 100 Store opens and closes
averaged about 1.16 ms per operation in the median batch. Five batches
of 1,000 last_session calls with 207 trailing model rows gave 0.0075 ms
per lookup in the median batch. These checks exclude writer contention.

Open questions include whether focused reads preserve evidence quality
and how much deferred imports save on complete commands.

## Startup measurements

On 2026-12-12 I compared a copy of the working tree from before the
changes with the revised [command dispatcher](../walnut/cli.py),
[terminal](../walnut/terminal.py) and [workbook reader](../walnut/workspace.py).
Each sample started a new interpreter from the same uv environment.
I ran `python3 -m walnut.cli` under `/usr/bin/time -f %M` with captured
output. Each version had a separate database. I alternated the order and
discarded the first pair. The table shows medians of 11 pairs. The
commands produced identical output. Timings exclude uv startup.

| Command | Before (ms) | After (ms) | Before (MiB) | After (MiB) |
| --- | ---: | ---: | ---: | ---: |
| `--help` | 181.4 | 123.6 | 40.1 | 33.3 |
| `sql 'SELECT 1'` | 180.3 | 122.1 | 41.5 | 34.6 |

Both commands left the agent and openpyxl unloaded. A comma-separated
file imported without openpyxl. A workbook read returned the expected
header and value. The first workbook read now pays the import cost.

## Live audit comparison

On 2026-12-12 I used a fixed copy of the original Walnut source and a
fresh database for each `walnut run --allow-local` invocation. Each team
size includes the parent. Team runs reserve one delegate for verification.
The control used the original code and omitted the skill instruction.
The other runs used the new [performance_audit skill](../walnut/skills.py).
A preliminary version reused the web research skill name. I excluded
those pilot runs and checked that both skills coexist on new databases
and that an edited web skill survives an upgrade.

> Work alone. Read the performance_audit skill and apply it. Find
> optimization opportunities in the Walnut agent. Audit this source
> snapshot read-only. Report up to five findings with source symbols,
> evidence and a way to measure each. Keep the answer under 350 words.
> Do not edit files.

For teams, replace the first sentence with “Use exactly 2 delegated agents
including a verifier, plus yourself.” Use 4 delegates for five agents.
Count all calls in each isolated database. Measure time from the first
journal row to the last. Count result rows that start with `error:`.
Check each answer against the snapshot for a source symbol, supporting
evidence and a proposed measurement.

| Agents | Seconds | Calls | Total tokens | Uncached input | Errors / results | Supported findings |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1, control | 47.12 | 20 | 199,914 | 34,622 | 2 / 17 | 5 |
| 1, skill | 56.39 | 20 | 217,530 | 40,277 | 0 / 17 | 5 |
| 3, skill | 54.71 | 29 | 107,258 | 41,737 | 1 / 20 | 2 |
| 5, skill | 92.90 | 71 | 540,846 | 128,449 | 1 / 57 | 5 |

All four answers identified the latest usage lookup. Both solo runs and
the smaller team found repeated scans of turn rows. The larger team also
identified directory traversal in [local search](../walnut/local.py) and
the batch wait in [team scheduling](../walnut/team.py). The count measures
support for the code paths. It gives no weight to likely savings.

The solo control hit a Lua error and exceeded the read limit. The solo
skill run avoided both errors but returned 70,666 characters of tool
output versus 70,197 for the control. The three-agent run hit a Lua
syntax error. The five-agent run exceeded the read limit once. The skill
guides the model and cannot guarantee compliance. Each condition ran
once. Some independent runs overlapped. Can repeated trials reduce
output and preserve coverage across other tasks?

## Focused reads

I asked two solo runs to locate four definitions in the same snapshot
using search_local with zero context. One waited for each result. The
other used one Lua list. Both returned the correct paths, signatures
and line numbers for Agent._history (664), drain (544), last_session
(20) and sheets (126). Both had zero tool errors.

| Method | Seconds | Main calls | Luna calls | Uncached input |
| --- | ---: | ---: | ---: | ---: |
| Sequential | 7.68 | 5 | 2 | 5,827 |
| Batched | 4.36 | 2 | 1 | 2,216 |

This pair supports batching independent lookups. The review call count
also changed. The full audit did not show a consistent saving.
