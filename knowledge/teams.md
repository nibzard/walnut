# Run a team of Walnuts

Use one agent for simple work. Delegate when assignments can run
independently, or when a second agent must check the evidence. Each helper
uses model tokens.

```sh
export WALNUT_DB="$(mktemp -d)/demo.db"
walnut import examples/expenses.csv
walnut "Delegate two tasks. Count rows in input_1_1 and sum c7. Use verify=true and compare the results."
walnut team tree
```

Expect 47 rows and €10,195.15. The parent runs the queue while it waits.
For background work, run `walnut worker` with the same workspace.

`walnut team --help` lists the commands. `/team` in a chat sets the models
and the limits. `/skill team` shows the procedure of the model.

## What a helper can do

- All agents share the workspace. A name is a role, not a wall.
- A helper inherits the approved local reads of the session that queues it,
  at any depth. A worker must run in the same folder. The model can
  withhold the reads with `local: false`.
- A helper never gets commands, local edits, webhooks, or `--yolo`. It can
  run SQL that has no undo only when the process that runs it and the turn
  that delegates it both have `--allow-destructive` or `--yolo`.
- A temporary agent retires when its task ends. A named agent stays until
  `walnut team retire NAME`, which also stops its schedules.
- Before each main model request, a helper gets up to eight new messages
  and evidence references. A message cannot interrupt a call.

A schedule, a job, and a team task have separate IDs. `/watch task ID` and
`/cancel task ID` use the ID of a task.

## Isolate a worker

With `isolate`, a worker changes a copy of the workspace. Walnut merges the
copy when the worker ends.

```python
request("delegate", {"tasks": [
  {"task": "Create table iso and insert one row",
   "isolate": True, "verify_sql": "SELECT count(*) = 1 FROM iso"}
]})
```

- `verify_sql` runs on the copy. An empty result, `0`, `false`, or `null`
  fails the task.
- The merge covers your tables and `/workspace`. It stops with
  `branch merge conflict on ...` when both sides changed one row, one file,
  or the definition of one table. Walnut then discards the copy.
- `walnut undo TURN`, with the turn of the parent, reverses a merge.
- The workspace can have at most 128 MiB. Each copy is a full copy, so use
  this for a few workers.

## Luna and the size of a team

Luna suggests a profile for each turn: `solo`, `team` (4 workers, 8
agents), `fleet` (16, 64), or `massive` (32, 1000). The main model decides
if it delegates. A value that you set with `walnut config` wins over the
profile. **Without a limit of your own, one turn can start up to 1000
agents.**

If `team_model` is empty and `team_model_cheap` or `team_model_strong` has
a value, Luna also selects the tier of the workers.

## Limits

| Setting | Default | Meaning |
| --- | ---: | --- |
| `team_workers` | 4 | Tasks at the same time in one process, up to 32 |
| `team_max_agents` | 5 | Assignments for one budget |
| `team_swarm_max_agents` | empty | Largest number of agents that a profile can set |
| `team_max_depth` | 2 | Levels of delegation |
| `team_max_tokens` | 0 | Tokens of all helpers, with Luna. `0` is no limit |
| `team_deadline_seconds` | 0 | Time from the start of the queue. `0` is no limit |
| `team_isolate` | 0 | `1` gives each worker a copy |
| `team_model`, `team_model_cheap`, `team_model_strong` | empty | Models of the workers. Empty uses the main model |
| `team_models` | empty | The models that a task can select. Empty permits each one |

The limits also apply with `--yolo`. Walnut checks them between steps, so
calls in flight can pass a limit. They are not a billing cap. Cancellation
stops future steps. It does not reverse committed work.

A task fails after three failed runs, and a failed task stops the work that
depends on it. `walnut team tree` shows the errors.
