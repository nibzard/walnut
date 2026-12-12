# Coordination experiment on 2026-12-12

The [four questions](../benchmark/coordination.md) cover message delivery,
sibling visibility, verifier context and local read grants. I checked the
explanations and function references against [Agent](../walnut/agent.py)
and the [team runtime](../walnut/team.py). Each correct explanation with
a relevant function earns one point. All four correct answers happen to
be negative, so a bare yes or no earns no credit.

The [runner](../benchmark/run.py) used the same file snapshot in both
batches, with digest
`35fb2e309113ee6a8dd19b7d77ce38818eb840ec17f7779bc3a8216e6c62ae8d`.
The first batch ran solo, natural and team, then reversed that order.
The second ran shared twice. Each trial had a new database, a 50-request
limit and a 180-second timeout. Models were gpt-6.2-sol and gpt-6-luna.
Only the [benchmark harness](../benchmark/README.md) changed.
The private run IDs are `20261212-124756-8af68265` and
`20261212-125201-c2680342`.

```sh
uv run python3 benchmark/run.py --live --case coordination --repeat 2 --calls 50 --timeout 180
uv run python3 benchmark/run.py --live --case coordination --repeat 2 --calls 50 --timeout 180 --modes shared
```

| Mode | Seconds | Calls | Cached input | Uncached input | Output | Total | Repeated excerpts | Score |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Solo 1 | 40.879 | 18 | 82756 | 28246 | 1935 | 112937 | 0/13 | 4/4 |
| Solo 2 | 32.611 | 17 | 82391 | 28044 | 1554 | 111989 | 0/19 | 4/4 |
| Natural 1 | 35.247 | 14 | 66503 | 28142 | 1975 | 96620 | 0/13 | 4/4 |
| Natural 2 | 30.264 | 14 | 46327 | 21861 | 1737 | 69925 | 0/21 | 4/4 |
| Team 1 | 51.967 | 50 | 160176 | 78527 | 6205 | 244908 | 14/29 | Capped |
| Team 2 | 51.325 | 50 | 215734 | 85717 | 5673 | 307124 | 21/34 | Capped |
| Shared 1 | 76.679 | 40 | 200516 | 69356 | 6187 | 276059 | 0/13 | 4/4 |
| Shared 2 | 91.179 | 49 | 204466 | 77071 | 6781 | 288318 | 3/20 | Capped |

## Interpretation

Both natural runs chose solo work. Both team runs spawned three
specialists. The first shared run used two specialists. The second added
an independent verifier. No trial recorded direct messages. This leaves
the effect of better mail delivery unresolved. SQL and dependency
results remain available without messages.

Counts include Luna. Capped trials report committed usage only. The last
trial reached the broker limit with 49 calls recorded. A repeated excerpt
is another turn reading identical nonempty text. I excluded empty results
and counted each digest once per turn in both batches. The runner now
applies that correction directly. These are stored excerpts. The model
can see shorter versions after truncation. Some overlap helps verification.

In a separate local check, a two-file batch reading agent.py and team.py
returned 1,967 content bytes per file with a continuation at byte 6,000.
[The reader](../walnut/local.py) supplies the original offset before
[batch truncation](../walnut/agent.py). Following it skips 4,033 bytes.
The full excerpt is still accessible in SQLite. How often did models miss
relevant evidence? Would correct pagination and search within a single
file reduce the number of calls? Compare that change before adding
coordination rules.

Two repetitions on one narrow audit do not establish which strategy
wins on independent tasks. The shared instruction ran in a later batch.
The request cap prevents scoring the unfinished reports. No billed cost
was measured.
