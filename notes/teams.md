# Teams

The [user guide](../knowledge/teams.md) describes the behavior. This file
holds the reasons.

## One fork primitive (2026-12-19)

`delegate` and `spawn` did one job with two argument shapes, and `spawn`
ignored `local: true`. `delegate` with `wait: false` replaced it.

A helper now passes the approved local reads on to its own helpers. Before,
only a direct helper got them, and its parent could not give them. The
owner approves a folder, and a helper at any depth reads only that folder.
[TeamGrants.lean](../formal/lean/TeamGrants.lean) models the rule.

## Luna selects the size (2026-12-24)

The profile is data in the `route` row. `sql/route.sql` calculates it, and
a value of the owner wins. Risks:

- A profile can raise the limit of a turn from 5 agents to 1000. Set
  `team_max_agents` or `team_max_tokens` for a hard limit.
- Each worker makes one Luna call for its route and one for its review.
- No live Luna has selected a profile yet. The smoke cases script it.

## How many workers can SQLite hold? (2026-12-24)

1,000 Lua programs in WebAssembly, on a machine with 8 fast cores:

| Method | Programs for each second | Written |
| --- | ---: | ---: |
| Each worker writes, 1 to 32 threads | 300 to 380 | 75 MB |
| A new read connection for each worker, 8 threads | 654 | 0.7 MB |
| **One read connection for each thread, one writer, 8 threads** | **7,563** | 0.7 MB |
| The same with 32 threads | 3,757 | 0.7 MB |
| A full copy for each worker (50 workers, 2 MiB) | 55 | 122 MB |

SQLite has one writer, so let the threads read and let one thread write all
results in one transaction. Use a full copy only for a few workers.

On 1,000 news headlines of
[`ag_news`](https://huggingface.co/datasets/fancyzhx/ag_news), a keyword
filter in Lua kept 40% of the rows with 86% correct labels in 0.16 seconds.
The other 60% need a model.

## Open questions

- Does a real model pass `wait: false` for background work?
- Does a real Luna select `solo` for a small request?
