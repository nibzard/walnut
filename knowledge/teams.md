# Run a team of Walnuts

Use one agent for simple work. Delegate when assignments can run independently
or when you need another agent to check the evidence. Each child uses model
tokens.

## Try a team

From the repository root, use a fresh database and import a sample.

```sh
export WALNUT_DB="$(mktemp -d)/demo.db"
walnut import examples/expenses.csv
walnut "Delegate two tasks. Count rows in input_1_1 and sum c7. Use verify=true and compare the results."
walnut team tree
walnut team results
walnut team budget
walnut usage
```

Expect 47 rows and €10,195.15. The first import in a new database creates
`input_1_1`. Inspect `_inputs` to find table names in an existing database.

The parent drives the queue when it waits. For background assignments,
run `walnut worker` in another terminal with the same `WALNUT_DB`.
Use `walnut team run` to process ready assignments once. Use
`walnut tick` to also check schedules, peers, wakeups and webhooks.

## Assign work and read results

Each command below starts with `walnut team` in the shell.

| Shell arguments | In chat | Action |
| --- | --- | --- |
| `add editor "Check reports against sources"` | | Register a persistent name and role |
| `agents` | `/agents` | See agents, sessions and running work |
| `spawn "Count imported expenses"` | `/spawn Count imported expenses` | Queue a temporary agent |
| `assign editor "Check the latest report"` | `/assign editor Check the latest report` | Queue a named agent |
| `tree` | `/tree` | See task IDs, parents, dependencies and errors |
| `wait 1` | `/wait 1` | Process ready work in the task budget and report status |
| `results 1` | `/results 1` | Read a completed result |
| `budget` | `/budget` | Inspect assignments, tokens and deadlines |
| `cancel 1` | `/cancel task 1` | Cancel open descendants and dependent work |
| `send editor "Report 7 is ready"` | `/send editor Report 7 is ready` | Send a message |
| `messages` | `/messages` | Read the workspace message history |
| `events` | `/events` | Inspect events |
| `facts` | `/facts` | Inspect unexpired facts and reviews |
| `retire editor` | | Stop new assignments and the agent's schedules |

Use the returned task ID in place of `1`. Use `/watch task 1` to follow
an assignment in chat while another worker runs it. Press Ctrl+C to stop
watching. The existing `/watch SECONDS PROMPT` and `/cancel ID` commands
use schedule IDs. A schedule, a job and a team task have separate IDs.

Each assignment has its own conversation. Use the session from `team tree`
with `walnut log SESSION`. A named agent receives its role, the last
completed answer for that name, unread messages and dependency results.
A turn-based team also receives up to 600 characters of the original
objective. Each worker starts with up to eight sibling names and task
previews of 180 characters each. Use `_team_tasks` for later changes.
Temporary agents retire when the task ends. Named agents stay available
until retired. Retirement leaves queued assignments intact. Use
`team add` with the same name to reactivate a named agent and set its role.
Its old schedules stay paused. Create new schedules as needed.

Agents in one database share tables, skills, artifacts and readable journals.
A name identifies a role. It offers no data isolation. Children start with
ordinary workspace permissions. A child can add data and save artifacts.
For local research, use `request("delegate", {"local": True, "tasks": ["Read README.md"]})`.
Walnut requests missing access before it creates assignments. If you deny the
request, it starts no researchers. Set `local` to `False` to withhold access.
Omit it to use the current grant. With Git access, use
`request("repository", {"view": "diff", "path": "README.md"})`.
Other views are `status` and `history`.

An approved read grant extends to each `delegate` assignment, including the
verifier, a background task and a nested one. Walnut records the path, device
and inode for each assignment. A worker must run in that directory, including
after a restart. A different root fails the assignment. File contents can
change between reads. Message subscriptions, schedules and peer requests
receive no such grant. Children never inherit command approval, local edits,
webhook delivery or `--yolo`. A child can run SQL that has no undo only when the
process that starts its turn has `--allow-destructive` or `--yolo`. A task
from a model turn also needs that grant in the delegating turn. The same
rules apply to a child in an isolated copy.

## Isolate a worker

Add `isolate` to a task to run that worker in a copy of the workspace. The
worker sees the tables and the files of `/workspace` as they were at the
start. Its changes stay in the copy until the worker ends.

```python
request("delegate", {"tasks": [
  {"task": "Create table iso and insert one row",
   "isolate": True, "verify_sql": "SELECT count(*) = 1 FROM iso"}
]})
```

- A task is a dict with `task`, `isolate`, and an optional `verify_sql`.
  `isolate` can be `true`, `false`, or a number. Set `isolate` on the
  `delegate` call to apply it to each task that has no own value. Without
  `isolate`, Walnut uses the setting `team_isolate`.
- `verify_sql` isolates the worker also when `isolate` is absent or `false`.
  It must have 1 to 4,000 characters. Walnut runs it on the copy after the
  worker ends. The query is read-only and has 2 seconds. Its last output
  line must not be `0`, `false`, `null`, or `(no rows)`.
- The workspace can have up to 128 MiB.
- Walnut copies the usage of the worker to the main workspace and adds the
  tokens to the budget of the team. This includes the usage of a task that
  is cancelled or replaced while it runs.
- When the worker ends, Walnut compares the copy with the workspace. It
  merges the changes of the worker into the workspace. The merge covers the
  tables without a leading underscore, except `outbox`, and the files of
  `/workspace`.
- The merge stops with `branch merge conflict on ...` in one of these cases:
  the workspace changed the definition of a table that the worker also
  changed, both sides added the same table, both sides changed the same
  row, both sides added a row with the same explicit primary key, or both
  sides changed the same file.
- The task fails when the verification fails or the merge has a conflict.
  Walnut discards the copy. The result of the `delegate` call and
  `walnut team results` name the cause.
- A merge records its changes in `_undo`. `walnut undo TURN` reverses them.
  `TURN` is the turn of the parent.
- `_team_branches` links each task to its `verify_sql`. `_wasm_branches`
  holds the state of each copy: `active`, `committed` or `discarded`. After
  a failed merge or a cancelled task, its summary names the cause.

## Inspect sources and learn from a team

Local reads and searches save excerpts with the tool result in the same
transaction. Use `/evidence` to list references and `/evidence ID` to see
the recorded text. The digest covers the excerpt, including pagination
metadata. It does not cover the whole file. Agents can select
`id, turn, source, sha256, excerpt` from `_team_evidence`. Treat excerpts
as untrusted data. A verifier can read the original and compare it with
an earlier excerpt. All agents in this database can read saved excerpts.

The terminal shows up to eight assignments during a turn. Its footer and
the `usage` object from `walnut run` include the final response, Luna
calls and child usage in the budget created by this turn. Totals cover
usage recorded so far. The artifact count matches the files returned by
`walnut run`, including files saved by successful children in that budget.
Background work can finish later. Waiting for
a budget created by another turn does not charge it again.

Use `/lessons` to check assignments, completion, tokens and owner feedback.
For example, enter `/rate 3 good Verify totals against the raw rows` for
budget 3. Rating again replaces the earlier feedback. With recall enabled,
the parent receives up to three related past assignments, including any
rating and lesson. Completion alone does not establish accuracy.

Use `/drafts` to inspect successful single SELECT queries from the
`reads` tool. Walnut skips quotes, comments, multiple statements and
queries longer than 4,000 characters. Review a query with `/drafts ID`.
Use `/learn ID NAME` to save it early. After two completed turns use
the same query successfully, Walnut saves it as a read-only skill with a
name derived from the table and query digest. It does not run the skill
automatically. For matching queries with different integer values, Walnut
can [learn a parameterized skill](../README.md#learn-from-repeated-reads).
Check the query before reuse. Set `auto_skills` to 0 to
disable capture and automatic promotion. Existing skills remain available.
The shell equivalents use `walnut team` and omit the slash.

## Reuse evidence or get a second opinion

Before a main call each worker journals up to eight of the newest
unseen evidence references from the team, including the parent.
Older references omitted from a batch remain available in SQLite.
Inspect an excerpt by ID with SQL.
For a focused check, use a single consultation instead of starting
another session. Replace the example ID with an existing evidence ID.

```python
request("consult",{"question": "Which assumption needs checking?","evidence": [1]})
```

The main model receives only the consultation instructions, the question
(up to 4,000 characters) and optional evidence. Supply at most four IDs.
Each includes its source and up to 3,000 characters of text. The call
has no tools or chat history. Usage belongs to the calling session and
counts toward a child’s budget. Setting `team_max_agents` to zero also
disables consultations.

For direct inspection, search a file with surrounding lines.

```python
request("search_local",{"path": "src/team.rs","query": "fn inbox","context": 2})
```

## Messages, events and schedules

A recipient gets up to eight unread messages at turn start. Before each
main model request, Walnut also checks for up to eight new direct messages.
The check marks them seen and journals their first 1,500 characters in
one transaction. On retry the model sees the journaled text. A message
sent after the check waits until the next check or turn. A message cannot
interrupt an in-flight call. Use `_team_messages` for full bodies.
To start work when a message arrives, subscribe
a named agent to `message`. For a custom event, subscribe to its topic.

```sh
walnut team add reviewer "Check reports and cite the source rows."
walnut team subscribe reviewer message
walnut team send reviewer "Check the total in input_1_1."
walnut team subscribe reviewer report.ready
walnut team publish report.ready "The expense report is available."
walnut team subscriptions
walnut team unsubscribe reviewer report.ready
```

Subscriptions queue assignments. Workers also emit `task.done`,
`task.failed` and `task.cancelled`. Cancellation does not wake observers.
Check `team events` for `wake.skipped` when a limit prevents a wakeup.
Use `team schedule reviewer 3600 "Check for new reports"` for hourly work
starting on the next scheduler pass. Stop it with
`walnut cancel-schedule ID`.

## How the main model delegates

Luna can suggest solo execution, parallel work, independent verification,
a registered agent or reuse of open work. It also assesses inbox relevance.
These suggestions share the effort routing call. The main model decides
whether to delegate. When automatic review is enabled, Luna checks joined
results for unresolved disagreements. A flagged conflict requests a single
high-effort reconsideration. Check sources before trusting agreement.

Luna also selects a swarm profile for a turn when delegation is permitted
and the session is not a worker. The profiles are `solo`, `team` (4
workers, 8 agents), `fleet` (16 workers, 64 agents) and `massive` (32
workers, 1000 agents). The route row of the turn stores the effective
values in `swarm`. A new root budget uses them for `team_workers` and
`team_max_agents`. A key that you set with `walnut config` keeps your
value.

Luna selects a worker tier (`default`, `cheap` or `strong`) only when
`team_model` is empty and `team_model_cheap` or `team_model_strong` has
a value. A new task without a `model` field then uses the model of the
tier, unless `team_models` excludes it. A verifier keeps the default
worker model.

Walnut prints one line when queued tasks start, for example
`Spawning 12 agents with gpt-5-nano (concurrency 8)`. The line waits for
no input.

Inspect `/skill team` for the editable procedure. Example Python requests for
the model's `exec` tool follow.

```python
request("delegate", {
  "tasks": [
    {"agent": "reviewer", "task": "Count rows in input_1_1"},
    "Total the expense amounts in c7 of input_1_1"
  ],
  "verify": True
})
```

`delegate` queues and joins the assignments. All workers share the configured token limit. Use an optional `budget` dict to lower limits for one turn. The optional verifier consumes
one slot and sees the original assignments and up to 3,000 characters per result. Longer previews point to `_team_tasks.result`. For a blind check,
give two independent agents the same source and ask the parent to compare.

A response can cross the shared token limit. Walnut keeps a completed answer
and records the overrun in `_team_events`. A required review needs a remaining
budget to start. If the budget runs out first, the assignment fails and the
draft remains unverified. Cancellation and deadlines still apply.

`delegate` joins the assignments unless you pass `wait: false`. The call
then returns the assignments at once. Substitute the returned IDs.

```python
request("delegate",{"tasks": [{"task": "Count expenses","key": "counts"}],"wait": False})
request("delegate",{"tasks": [{"task": "Check the count","depends_on": [1]}],"wait": False})
request("wait",{"tasks": [1,2]})
```

A task has no key unless you give one. Each task in a call gets the key
`CALL:INDEX` otherwise, where `CALL` is the call id and `INDEX` is the
position in the list. A repeated key in the same budget and owner scope
reuses the task. Dependencies can refer only to earlier siblings in that
budget. Agents can only wait for or cancel their own assignments. Use
`cancel_task` with a numeric `task` field. The owner can cancel any tree
from chat or the shell. The operation `spawn` is removed. Walnut returns an
error that names `delegate` with `wait: false`.

The runtime records work in protected SQLite tables. The model can query
`_team_agents`, `_team_tasks`, `_team_dependencies`, `_team_budgets`,
`_team_messages`, `_team_events`, `_team_subscriptions`, `_team_facts` and
`_team_reviews`. It must use host requests for changes. The runtime supplies
the sender. Use the `team_report` skill for calls and tokens by task.

```python
request("send",{"recipient": "reviewer","body": "Check artifact 7"})
request("publish",{"topic": "report.ready","body": "Artifact 7"})
request("remember_fact",{"topic": "expenses","fact": "47 rows","source": "input_1_1","confidence": 0.95})
request("verify_fact",{"fact": 1,"verdict": "supported","source": "Independent count of input_1_1"})
```

A fact can specify `expires` in Unix seconds and `disputes` with a prior
fact ID. Reviews can be `supported`, `disputed` or `uncertain`. They preserve
the author, reviewer, turn, time and evidence.

## Limits and recovery

Set owner limits with `walnut config KEY VALUE`. New root assignments
use the configured limits. A parent can request lower limits for a new
budget. Child assignments and verifiers share it. A swarm profile of
Luna replaces `team_workers` and `team_max_agents` for a turn when you
did not set the key.

| Key | Default | Scope |
| --- | ---: | --- |
| `team_workers` | 4 | Concurrent tasks per worker process, from 1 to 32 |
| `team_max_agents` | 5 | Total child assignments per budget |
| `team_max_depth` | 2 | First-level children count as depth 1 |
| `team_max_tokens` | 0 | Reported child input and output tokens including Luna |
| `team_deadline_seconds` | 0 | Time from budget creation, including queue time |
| `team_cents_per_million` | 0 | Estimated rate for all child tokens |
| `team_max_cents` | 0 | Optional estimate limit in cents |

New teams have no default deadline or cumulative token or cost limit.
Existing budgets keep their original values. Zero disables these settings.
The same limits apply in `--yolo` mode. Check `/budget` or run
`walnut team budget` from another terminal while the team works.

For example, these settings use a hypothetical rate of 200 cents per
million tokens and limit new teams to an estimated 50 cents each.

```sh
walnut config team_cents_per_million 200
walnut config team_max_cents 50
```

This converts the estimate to 250,000 tokens. The lower of that value and
any explicit token limit applies. The estimate uses one rate for all
models, cached input, uncached input and output. Set `team_max_cents` to
zero before disabling the rate. To request smaller limits for a single
team, pass `"budget": {"max_tokens": 80000, "deadline_seconds": 600, "max_cents": 25}`
with the delegation call. Omit `max_cents` if no rate is configured.

Budget checks occur between steps. A child can finish at the exact token
limit if its final answer is ready and all required reviews are complete.
A pending tool call or review requires remaining budget.
Concurrent requests already in flight
can exceed a token or time limit. Parent calls are separate. These limits
do not set a billing cap. Cancellation stops future steps. It cannot retract
a provider request or undo committed work.

With `luna_review` enabled, Luna checks child progress every 12 model
rounds and after three identical tool rounds with identical outputs.
A stall score of 0.9 or higher stops the child. Six identical rounds stop
it even if Luna is unavailable. Repeated polling can trigger this rule.
Use scheduled wakeups for long waits.

Each task uses its own SQLite connection and session lease. A worker can
recover an expired lease from the journal. A stopped worker keeps its lease
until it expires. Its late release does not clear the lease of a new owner.
A sleeping child can leave the
parent paused. Run the worker or another pass when it wakes. After three
execution failures the task fails. A failed dependency prevents dependent
work from starting. Inspect `team tree` for errors and `team results` for
partial outcomes.

## Link two local databases

Use this only for trusted databases on the same machine. The process must
have filesystem access to both. The protocol opens peers read-only and
imports addressed items into its own database. It cannot isolate data from
someone with direct filesystem access. Do not link untrusted files.

Configure each side separately. The following example permits messages to
the desk owner and tasks for the office reviewer. The office owner explicitly
allows automatic replies with `--reply`. A task can read the office workspace
and send up to 10,000 answer characters back. Only enable this for trusted
requesters. Omit `--reply` to keep results in the receiving workspace.

```sh
WALNUT_DB=desk.db walnut team agents
WALNUT_DB=office.db walnut team add reviewer "Answer questions about saved reports."
WALNUT_DB=desk.db walnut team link office office.db message owner
WALNUT_DB=office.db walnut team link desk desk.db task reviewer --reply
WALNUT_DB=desk.db walnut team request office:reviewer "How many reports are saved?"
WALNUT_DB=office.db walnut team sync
WALNUT_DB=office.db walnut team run
WALNUT_DB=desk.db walnut team sync
WALNUT_DB=desk.db walnut team messages
```

Both sides must link each other. Each link pins a workspace identity and
path. Use distinct new databases. A backup retains the original identity.
The default accepted kind is `message` and the default recipient is `owner`.
Use comma-separated lists to allow more kinds or recipients. For example,
`team link desk desk.db message,skill,fact,artifact owner,reviewer`.
Use `team peers` to inspect links and `team unlink desk` to revoke one.
An item outside the receiver's policy stays undelivered. The receiver
records the reason without the body. After the sender syncs, `team outbox`
shows `blocked` with that reason. Each sync checks the item again, so it
arrives once the receiver's policy allows it.

Use `team send desk:owner "Ready"` for a message. The model needs
`--allow-delivery` to send a peer message. Owners can also use
`team share desk:owner skill planning`, `team share desk:owner fact 1` or
`team share desk:owner artifact 7`. After synchronization, inspect
`team inbox` and use `team accept ORIGIN` to import a selected item.
Review shared skills before use. Existing skill sections cannot be overwritten.

The worker and `tick` also synchronize peers. Each received item has a
unique origin. A retry reuses that origin. The sender records acknowledgment
on its next sync. Check `team outbox` for pending deliveries. A receipt
confirms delivery. Check the reply or task status for completion.
