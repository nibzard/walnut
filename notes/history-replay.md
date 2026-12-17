# Replay of the bug review

Research date is 2026-12-17. See the [original comparison](/notes/2026-12-17-walnut-vs-pi-bug-review.md)
and [history query](../sql/history.sql).

## Verified findings

I read the journal in read-only mode. For each of the three sessions in
the comparison, I replayed rows in order in memory. Before each model
row, I ran the history query with the session and turn. I compared the
previous array of items with the start of the new array.

| Query | Model calls | Changes to earlier items | Largest history in characters |
| --- | ---: | ---: | ---: |
| `ef097c4` | 64 | 25 | 156,270 |
| Keep recorded outputs until compaction | 64 | 0 | 236,693 |

The 25 affected calls used 250,697 uncached input tokens. This measures
the original calls. The replay used the same recorded actions in both
cases. It compared history, excluding instructions and the clock. It
used Python JSON formatting for team messages. Character counts include
encrypted reasoning and do not predict billed tokens.

The Pi event log confirmed 7 calls and 55,576 total tokens. The skill
replay reproduced the loss of `local_files` with the worker prefix.
The [worker test](../smoke/cases/worker-skills/case.json) checks the
original assignment. The [history test](../smoke/cases/stable-history/case.json)
checks the recorded output across seven requests.

## Open questions

How often do larger histories cause earlier compaction? Do cache savings
cover those costs? Paired provider runs are still needed to measure cost,
latency, repeat reads and finding quality. The replay cannot establish a
cache lifetime or show why a worker repeated a read.
