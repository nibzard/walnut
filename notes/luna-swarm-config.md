# Luna sets the swarm profile of a turn

Research date: 2026-12-24. Status: prototype on the branch
`exp/luna-swarm-config`, base commit `6cb05f2`. Sources:
[`sql/route.json`](../sql/route.json),
[`sql/routing.sql`](../sql/routing.sql),
[`sql/route.sql`](../sql/route.sql),
[`src/decisions.rs`](../src/decisions.rs),
[`src/team.rs`](../src/team.rs),
[`src/model.rs`](../src/model.rs),
[`src/terminal.rs`](../src/terminal.rs), and the case
[`luna-swarm-config`](../smoke/cases/luna-swarm-config/).

The fake provider of the smoke suite gives each answer of Luna. I did
not run a real Luna model on this change.

## How Luna routes a turn

- `runtime::step` returns `Next::Route` one time for each user turn. The
  step runs only when the turn has no `route` row.
- `decisions::route` asks Luna one time for all the questions that
  `sql/routing.sql` selects from `sql/route.json`. `effort` and
  `delegation` are always candidates.
- `sql/route.sql` joins the answers into one JSON object.
  `runtime::log` writes the object to `_log` with `kind='route'`. The
  `turn` column of that row is the id of the user row. The `id` of the
  route row is a different number.
- `delegation` is a suggestion in the context of the main model. The
  main model decides whether it calls `delegate`.
- A worker turn also routes through Luna. `sql/routing.sql` excludes
  `delegation` for a session that has a row in `_team_tasks`.
- Walnut caches each answer of Luna by model, question text, and input
  text.

Before this change, the runtime did not read a limit from the route
row. A new root budget used `team_max_agents` (default 5). A drain used
`team_workers` (default 4) from 1 to 16.

## What changed

| File | Change |
| --- | --- |
| `sql/route.json` | Two choice questions after `delegation`: `swarm` and `worker`. |
| `sql/routing.sql` | Selects the two questions for a session that is not a worker and that can delegate. |
| `sql/route.sql` | Adds a `swarm` object to the route row. |
| `sql/seeds.json` | Two empty text settings: `team_model_cheap` and `team_model_strong`. |
| `src/team.rs` | `Swarm` reads the object. `spawn` uses its agent cap and its model. `drain` uses its workers and prints the notice. |
| `src/model.rs` | The developer message states the profile of the turn. |
| `src/terminal.rs` | `notice` prints one line and waits for no input. |
| `knowledge/teams.md`, `docs/index.html` | The range of `team_workers` is 1 to 32. `knowledge/teams.md` describes the profile. |

The schema does not change. `SCHEMA_VERSION` stays at 30.

### The questions

`swarm` asks how large a worker group the request needs.

| Choice | Workers | Agents |
| --- | ---: | ---: |
| `solo` | none | none |
| `team` | 4 | 8 |
| `fleet` | 16 | 64 |
| `massive` | 32 | 1000 |

`worker` asks for the model tier of the workers: `default`, `cheap` or
`strong`. Walnut asks `worker` only when `team_model` is empty and
`team_model_cheap` or `team_model_strong` has a value.

### The route row

`swarm` in the route row holds the values that apply to the turn:

```json
"swarm": {"choice": "fleet", "workers": 16, "max_agents": 64, "model": "gpt-5-nano"}
```

`sql/route.sql` calculates each value. A setting in `_config` wins for
its key:

- `workers` is `team_workers` when you set it. It is the number of the
  profile if you did not set it. The range is 1 to 32.
- `max_agents` is `team_max_agents` when you set it. It is the number of
  the profile if you did not set it.
- `model` is `team_model` when it has a value. If not, it is the model
  of the tier that Luna selected. `team_models` can exclude that model.

### The runtime

- `team::Swarm::of(db, scope)` reads the object for a `turn:N` scope.
- `spawn` uses `swarm.max_agents` as the cap for a new root budget.
- `spawn` gives `swarm.model` to a new task that has no `model` field.
  A verifier keeps the default worker model.
- `drain` runs `max(team_workers, swarm.workers)` tasks at the same
  time, from 1 to 32. It reads the workers of the budgets that have
  queued tasks. This also applies to `walnut worker`.
- The developer message tells the main model the limits of the turn:
  "The swarm profile for this turn permits up to 64 agents, 16 at a
  time."

### The notice

Each drain that has queued tasks prints one line at its start:

```text
  Spawning 12 agents with gpt-5-nano (concurrency 12)
```

- The count is the number of queued tasks. For `walnut worker`, it
  counts the queued tasks of all budgets.
- The concurrency is the smaller number of the worker limit and the
  count.
- With more than one model, the line lists the models:
  `Spawning 21 agents with gpt-5-nano, gpt-6.2-sol (concurrency 21)`.
- In a chat, the line is gold. In `walnut run` and `walnut worker`, the
  line goes to standard error. The standard output of `walnut run` stays
  one JSON object.
- The line waits for no input. An interrupt prints no line.

## What worked

- The profile is data in the route row. `sql/route.sql` calculates the
  values, and Rust reads three numbers. No new workflow is in the
  runtime.
- A turn without a `swarm` object keeps the old behavior. The 165 cases
  before this change pass unchanged.
- The same `drain` code serves a parent that waits and `walnut worker`.

## Verification

I ran the four commands of CI on the final source on 2026-12-24 at
09:52 UTC, on the binary with sha256 `f82cb613`. The `ci` profile is
incremental, so a build from scratch can give different bytes.

| Check | Result |
| --- | --- |
| `cargo fmt --check` | pass |
| `cargo clippy --profile ci --locked --all-features -- -D warnings` | pass |
| `cargo build --profile ci --locked` | pass |
| `python3 smoke/run.py --bin target/ci/walnut` | 166 of 166 cases pass |

The case `luna-swarm-config` has seven scenarios:

| Scenario | Luna answer | Settings | Result |
| --- | --- | --- | --- |
| Chat | `fleet`, `cheap` | `team_model_cheap` | Budget 64. The pty shows `Spawning 2 agents with gpt-5-nano (concurrency 2)`. |
| `fleet` | `fleet`, `cheap` | none | 12 tasks with `gpt-5-nano`. Standard error shows `Spawning 12 agents with gpt-5-nano (concurrency 12)`. |
| `massive` | `massive`, `cheap` | none | 20 tasks and one verifier. Concurrency 21 is above the old limit of 16. The verifier uses `gpt-6.2-sol`. |
| `plain` | `swarm` omitted | none | Budget 5. No `swarm` object. The notice shows the default model. |
| `bg` | `fleet`, `cheap` | none | `delegate` with `wait: False`, then `walnut worker --once`. Standard error shows `Spawning 6 agents with gpt-5-nano (concurrency 6)`. |
| `overrides` | `fleet` | `team_workers 8`, `team_model worker-default` | Workers 8, model `worker-default`. Walnut does not ask `worker`. |
| `cap` | `fleet` | `team_max_agents 5` | Budget 5. The profile cannot increase it. |

I also changed the expected concurrency of `massive` from 21 to 16 in a
copy of the case. The copy failed, so the check is effective.

A scratch script with 19 checks ran `sql/route.sql` in memory: each
profile, an unknown choice, `solo`, `delegation` `solo`, each override,
both tiers, an empty `team_model` row, and the two results of the
`team_models` allowlist. All 19 passed. The script is not in the
repository.

## Edge cases

- **Cost.** Luna can increase the agent cap of a turn from 5 to 64 or
  1000 when you did not set `team_max_agents`. Set `team_max_agents`,
  `team_max_tokens` or `team_max_cents` for a hard limit.
- **The `/team` menu writes both keys.** A preset sets `team_workers`
  and `team_max_agents`. From then on, these values cap the profile of
  Luna. The menu shows no tier setting.
- **A verifier waits for its tasks.** The notice counts it at the start
  of the drain, and it runs later in the same drain.
- **A second notice.** The notice prints for each drain that has queued
  tasks. A second `delegate` in one turn prints a second line. A scratch
  run confirmed this. Both calls used one budget with a cap of 8 for
  `team`.
- **Each worker calls Luna.** A worker makes one call for its route. It
  makes one more call for its review when `luna_review` is on. A large
  profile multiplies these calls. The runner of the smoke suite sets
  `luna_review` to `0`, so the case does not show them.
- **`team_workers` is not a ceiling.** `drain` uses the larger number of
  `team_workers` and the profile. The two numbers agree when you set
  `team_workers`, because `sql/route.sql` stores your value.
- **Numbers in two places.** The limit of 32 is in `sql/route.sql` and
  in `WORKERS` in `src/team.rs`. The numbers of the profiles are in the
  descriptions of `sql/route.json` and in `sql/route.sql`.
- **The launch guard grows.** `drain` permits `64 * workers` launches
  for each drain. That is 2048 for `massive`.
- **The Luna call is longer.** Each route call has one or two more
  questions. The cache key of Luna changes one time for each input.

## Open questions

- Does the profile need a ceiling setting of its own? The instruction
  of `massive` says that the user asks for the workload, but the
  runtime does not check this.
- Does a real Luna model select `solo` and `team` for small requests?
  The case scripts each answer.
- Does the `/team` menu need fields for the two tier models?
- `docs/manual.md` lists none of `team_model`, `team_models`,
  `team_model_cheap` and `team_model_strong`.
