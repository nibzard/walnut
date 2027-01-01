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

## Keep independent contributions together (2027-01-01)

[Weidner and Kleppmann, The Art of the Fugue](https://arxiv.org/pdf/2305.00583)
show that replicas can agree on unreadable text. Each writer's characters
can stay in order while the two words mix. Some edit histories force a
choice between incompatible grouping requirements. The authors prove
maximal non-interleaving for FugueMax. The proof concerns replicated lists.

[Walnut's branch merge](../src/wasm/branch.rs) can accept distinct rows
and reject competing changes to an existing row. The
[row merge case](../smoke/cases/branch-merge-rows/) checks the stored
result. A report query can still mix two independent arguments.

For example, two helpers each supply a claim at position 1 and evidence
at position 2. Sorting by position and then helper puts both claims first.
For a report that needs each claim beside its evidence, give each section
a stable key. Sort by section rank, section key, then position within
the section. Let the parent choose the rank. Keep this rule in the report
query. A chronological activity log has a different purpose.

Open question: Does a shipped report combine ordered contributions from
multiple helpers? If so, test both completion orders against the rendered
report. Check that each claim stays beside its own evidence.

For [Pocket handoffs](walnut-pocket.md), keep divergent copies separate.
An order for two delivery records cannot tell us whether a recipient
received the same message twice.
