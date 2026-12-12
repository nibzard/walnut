# Team research on 2026-12-12

## Method

The [runner](../benchmark/run.py) used two repetitions per mode with
gpt-6.2-sol and gpt-6-luna. The limit was 50 requests and 180 seconds
per trial. Each trial had a new process and database. The first two
batches reversed the order on repetition. I checked answers against the
source using the [scoring guide](../benchmark/README.md).

```sh
uv run python3 benchmark/run.py --live --case coordination --repeat 2 --calls 50 --timeout 180
uv run python3 benchmark/run.py --live --case parallel --modes solo team pooled --repeat 2 --calls 50 --timeout 180
uv run python3 benchmark/run.py --live --case coordination --modes team --repeat 2 --calls 50 --timeout 180
```

## Three separate files

The [parallel task](../benchmark/parallel.md) asks for concrete boundaries
in [clock.py](../walnut/clock.py), [sources.py](../walnut/sources.py)
and [exec_runtime.py](../walnut/exec_runtime.py). All six answers scored
3/3. Each team used three workers. The pooled arm kept the same team
prompt, shared one cache key per trial and moved session identity to the
last developer message for main calls. The table gives means per trial.
Cached share divides total cached input by total input across both runs.

| Mode | Seconds | Tokens | Uncached input | Cached share |
| --- | ---: | ---: | ---: | ---: |
| Solo | 7.53 | 8,703 | 6,354 | 23.6% |
| Team | 27.47 | 56,371 | 33,311 | 38.7% |
| Pooled team | 30.61 | 53,281 | 32,007 | 37.5% |

All twelve first worker calls recorded zero cached tokens. This small
sample gives no reason to switch the default cache key. Timing and
usage reflect different generated call sequences. It does not isolate
a cache implementation effect. The problems were independent but short.
Would longer independent tasks amortize the cost of starting workers?

## Coordination audit

The [earlier baseline](coordination-benchmark.md) used the same questions
and limits on an older snapshot. The correct answers changed. The new
[agent](../walnut/agent.py) checks for direct mail before main calls.
[Workers](../walnut/team.py) receive a separate sibling snapshot. The
open-assignment query still selects work owned by the session.

In the first batch, solo and natural both completed twice with 4/4
answers. Natural stayed solo both times. The requested team completed
once with 4/4. The other run stopped at the call limit. The first version
appended a changing evidence list after the live clock. The second version
journals only new references and puts the clock last. The two versions
have different source snapshots and the model chooses its own steps.
The counts include committed usage from failed trials.

| Evidence handling | Seconds | Calls | Tokens | Cached input | Score |
| --- | ---: | ---: | ---: | ---: | ---: |
| Changing list 1 | 50.181 | 41 | 170350 | 25716 | 4/4 |
| Changing list 2 | 67.849 | 50 | 605503 | 4240 | Capped |
| Journaled updates 1 | 72.488 | 49 | 459904 | 359647 | 4/4 |
| Journaled updates 2 | 73.476 | 47 | 393276 | 305382 | 4/4 |

The two final teams spent about 73 seconds each and averaged 426,590
tokens. Their combined cached share reached 79.2%. Both were close to
the experimental call limit. One answer qualified its first verdict as
“not guaranteed” and correctly described the pre-call poll and its limits.
Neither trial sent direct messages. The successful runs establish that
a team can complete this case. They do not measure the effect of messaging.
Keep delegation optional. The next useful comparison is a larger task
where each specialist has enough independent work to offset coordination.

Private run IDs in command order were `20261212-134213-713d4455`,
`20261212-134616-e8b90c48` and `20261212-134830-cfa81ab6`. The first
source digest began with `a5dae690c069`. The last two used `d374bd50ad60`.
