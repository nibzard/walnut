# Walnut manual

This manual says what the program does not say itself. For the rest, ask
the program:

- `walnut --help-all`, `walnut run --help`, `walnut team --help`,
  `walnut mcp --help`, and `walnut provider --help` list the commands.
- `/help all` in a chat lists the chat commands. `/skill NAME` shows a
  procedure that the model uses.
- `walnut config` lists the settings with their values.
- An error message names its repair.

## Build

On Linux, install Rust 1.97 or later and a C compiler.

```sh
cargo build --release --locked
export PATH="$PWD/target/release:$PATH"
```

Set `OPENAI_API_KEY`, or type `/providers` in the first chat. Then try the
[worked example](../examples/work/) or this import. The file holds 47
expenses with a total of €10,195.15.

```sh
walnut run --text --attach examples/expenses.csv "Count the rows and total the Amount (EUR) column."
```

## Workspaces

One SQLite file holds your chats, tables, files, skills, secrets, and the
journal. Walnut uses the path of `--db`, then of `WALNUT_DB`, then
`~/.walnut.db`. A command that the agent runs gets the same path.

- Tables without a leading underscore are yours. Tables with one belong to
  Walnut. `walnut sql` can change both.
- All chats, agent sessions, and helpers share the workspace. **A session is
  not a security boundary.** Use a separate file to separate work.
- Each Walnut reads one workspace schema. It refuses a different one and
  changes nothing. Open the file with the Walnut that made it, or run
  `walnut --fresh` to save a backup and start again.
- If you open an ordinary SQLite database, Walnut saves a backup and adds
  its own tables.
- Managed backups are in `PATH.backups/`, and Walnut keeps them until you
  remove them. `walnut restore` saves the current workspace first. Close
  other chats and workers before a restore. Then review the restored
  schedules, because they can repeat external actions.

## Chat

`walnut` continues the latest chat of the current folder. Type `/` for the
commands. End a line with `\` to continue on the next line. Press Ctrl+C to
interrupt the work, then `/resume` to continue it.

Walnut recalls up to ten recent preferences, four imported tables, and
three earlier turns that match your words. Jobs and agent sessions take no
part in recall. `walnut config recall 0` stops it. This does not restrict
SQL access. `/forget` removes a preference, but earlier messages stay
searchable.

"Today" uses local midnight. "Last week" is the previous Monday through
Sunday. A delay starts when Walnut receives the request.

## Local files and commands

In a chat, Walnut asks before the first read of the launch folder and
before each edit and command.

| Answer | Effect |
| --- | --- |
| Enter or `y` | Allow the reads of this chat, or the one edit or command |
| `r` | Allow reads only, and skip the edit or command |
| `g` | Allow reads and the Git status, history, and differences. Hidden tracked files and old revisions can go to the model. Needs Bubblewrap |
| `n` or Ctrl+C | Deny |
| `yolo` | Allow this and all later requests of this chat |

`/permissions read`, `ask`, and `yolo` set the same access. A new chat, a
switch, or an exit clears it.

- Reads stay below the launch folder. They skip hidden names and symbolic
  links.
- **A command runs with your full account access.** It can read secrets and
  use the network, and `walnut undo` cannot reverse it. If Walnut stops
  during a command, check the result before you retry.
- After an edit, Walnut parses the file with `python3`, `rustfmt`, `gofmt`,
  `node`, or `bash` if the program is on your `PATH`. No report does not
  prove that the file is correct.

## Permissions

The runtime enforces permissions. A skill, a web page, or an answer of a
model grants nothing.

| Flag | It permits |
| --- | --- |
| `--allow-local` | Local reads from the start, with no edits or commands |
| `--review` | Local reads, and each edit and command with your approval |
| `--allow-destructive` | SQL changes that have no undo, such as a dropped column or a dropped virtual table |
| `--allow-delivery` | Webhooks |
| `--yolo` | All of the above without a question, except webhooks. Use it only with trusted content |

- A resumed turn keeps `--allow-destructive` and `--allow-delivery`. It
  needs a new approval for local access, in the original folder.
- `--yolo` applies to new turns of this process. It does not apply to
  `worker`, `resume`, or `run --resume`.
- `walnut --allow-local worker` gives local reads to **each** job that the
  worker starts.
- A helper gets the local reads of the session that queues it, unless the
  call sets `local` to `false`. It never gets commands, edits, or delivery.

## Files and tables

- `walnut import` and `/attach` save a file, copy it to `/workspace`, and
  load CSV and XLSX sheets into tables `input_ID_1`, `input_ID_2`, and so
  on. The columns are `c1`, `c2`, and so on. `_inputs` maps them to the
  headings.
- `/workspace` is a file store inside the workspace file. Scripts read and
  write it. They cannot open your local files.
- Charts are SVG or HTML. Walnut does not sanitize them. Read a file from
  an unknown source as text before you open it.

### Paste a file

Put a file in a block with its name. Walnut saves it in `/workspace` and
sends the model one line about it, not the content.

````text
Compare these meals with my plan.

```meals.csv
date,meal,calories
2026-10-01,breakfast,380
```
````

- The name needs a known extension and no space or path. A block with
  another label, such as ```` ```python ````, stays text.
- Use four backticks when the content has a line that starts with three.
- The closing line must be a line of its own.
- Walnut never replaces a file of `/workspace`. It adds a number to the
  name.
- A plain table of 10 lines or more becomes a file without a block. Put it
  in a code block to keep it as text.
- The prompt of a schedule or of a worker assignment imports nothing.

## Undo

`walnut undo [TURN]` reverses the tracked changes of one turn: rows,
tables, `/workspace`, imports, and the local files that the model edited.
It keeps a local file that changed later and reports it. It does not
reverse commands, `walnut sql`, sent webhooks, or calls of tool servers.

## Skills

A skill is a row in the `skills` table: a short procedure, or one program
in a section named `sql`, `reads`, `lua`, `python`, `wasm`, `wat`, or
`wasi`. Ask Walnut to save one, or add it yourself:

```sh
walnut sql "INSERT INTO skills(skill, section, body) VALUES ('inventory', 'sql', 'SELECT skill, count(*) FROM skills GROUP BY skill')"
```

Add a second row with the section `description` to say what a program does.
Walnut finds a skill by its name, section titles, and description, not by
its code. Your changes to the shipped skills survive a restart.

### Learn a calculation

Walnut can turn a repeated read-only calculation into a verified skill:

1. Ask Walnut to propose a skill from the results of at least two turns.
   The procedure is `/skill specialize`.
2. Solve one more example with a new input in a later turn.
3. Ask Walnut to verify the proposal against that turn. Walnut runs the old
   and the new code on one copy of the current data and compares the
   outputs.
4. Run the skill, for example `regional-total ["east", 25]`.

A passed check shows equal outputs on these examples. It does not show that
the first answer was right. A changed schema makes the skill stale. The
row `learning_policy` in `skills` sets the number of examples.

### Answer without the main model

With `walnut config direct 2`, a verified skill can answer a repeated
request with no call of the main model. Luna selects the skill and the
values, and the runtime checks them. **Luna can accept a wrong match**, so
the default is `0`. Read the [measurements](../notes/skills.md#direct-answers)
first. `1` records the direct answer and still asks the main model. Compare
the two on your own requests:

```sh
walnut sql "SELECT d.turn, d.body->>'$[0].skill' AS skill, count(e.id) AS fresh, coalesce(max(e.output=d.body->>'$[0].output'),0) AS same FROM _log d LEFT JOIN _executions e ON e.turn=d.turn AND e.skill IS NULL AND e.ok WHERE d.kind='direct' AND d.body->>'$[0].state'='shadow' GROUP BY d.id"
```

Ignore the turns in which `fresh` is `0`.

## Automate

A schedule stores a prompt and a due time. An open chat runs it on time.
When no chat is open, `walnut worker` runs it.

Ask in chat for a reminder, for example "remind me at 13:00 to close the
window". The message appears above your prompt, and it uses no tokens. A
reminder that comes due while Walnut is closed appears when you open a
chat. Say "stop the reminder" to cancel it. Walnut asks before it cancels
a scheduled task.

```sh
walnut schedule 2027-01-15T09:00:00+01:00 "Summarize my open tasks"
walnut schedule 2027-01-15T09:00:00+01:00 --every 86400 "Check the inbox"
walnut schedule 2027-01-11T09:00:00 --calendar weekly --zone Europe/Zagreb "Summarize open tasks"
walnut worker
```

- A job does not see your chats. Name the tables and skills in the prompt.
- After downtime, missed runs of one schedule become one run. A calendar
  schedule keeps the local time at a clock change.
- `/tasks` and `/result JOB` show the results.
- Team tasks, team schedules, import routines, and paused turns always need
  a worker.
- `walnut worker --once` makes one pass. The
  [systemd timer](../adapters/systemd/README.md) runs it each minute.
- A paused turn that fails when it wakes gets two more attempts, after 30
  seconds and after two minutes. It then stays open for `walnut resume`.

### Import routines

Use the [recurring analyst](../examples/recurring/README.md) to try a
rule without a model. A routine is a skill section named `routine`. Its
body is one read-only SQL query. The worker runs it in a separate database
with the imported CSV as `input` and one row in `response(answer)`. It
reads the original bytes. Edits to the imported table do not affect it.
Columns `c1`, `c2` and so on contain text in file order. Check numeric
values before you cast them.

1. Ask Walnut to save a rule, or use `walnut routine load NAME PATH.sql`.
2. Run `walnut routine preview NAME SAMPLE_ID` on an imported CSV. Review
   the headings, query and result. Test quiet and alert cases.
3. Run `walnut routine enable NAME SAMPLE_ID 'week-*.csv'` with the last
   sample you checked. This pins the query and headings. Preview again
   after edits. Enable the edited skill to replace the active rule.
4. Import matching files and run `walnut worker`. A file import and its
   queue entries commit together. The worker handles up to 32 entries
   per pass. It runs each distinct file digest once per active rule,
   even if the filename changes. Include a period or an event ID in the
   content if identical values represent different events.
5. Check `walnut routine list` or `/tasks`. Use `walnut routine receipt ID`
   for the file, query digest, attempts and result. The worker prints
   alerts locally. Check receipts after a crash because a process can
   exit after the commit and before it prints.
6. Use `walnut routine pause NAME` to stop the rule. Pausing or replacing
   a rule cancels queued and waiting work. Re-enable it to start a
   separate subscription for future imports.

Zero rows mean quiet. Any other result raises a local alert unless the
first column is named `question` and its first value is nonempty text.
That pauses the run. Use `walnut answer ID TEXT` and run the worker.
The query receives the text in `response.answer`. The word `skip` closes
the task. If the headings differ, import a corrected file and use
`walnut routine replace ID FILE_ID` or skip the task. Corrected imports
can already have a run. Replacement reuses that run. Use
`walnut routine retry ID` for a failed query, up to three attempts total.

The first routine command installs the views `walnut_tasks`, `walnut_events`,
`walnut_runs`, `walnut_attempts`, `walnut_capabilities` and
`walnut_skill_usage` for import routines. The `walnut_context` view gives
journal entry lengths in characters. Use `walnut show TURN` for model use
on other turns. The [event adapter](../adapters/events/README.md) accepts
JSON from local programs.

### Answer a delegated turn

The agent can pause with a Lua call such as
`return walnut.host('ask_user',{question='Which Acme?'})`.
Use `walnut questions` or `/tasks` to find the question ID.
Use `walnut answer Q6 Croatia` or `/answer Q6 Croatia` with that ID.
A worker continues the same turn with your reply. An answer does not
grant access. For a paused `walnut run`, exit code 3 can mean a question
or a timer. The answer field shows the pending question when there is one.

### Share selected content

Start with a fresh workspace and copy only named items.

```sh
walnut export analyst.db --template skill:traffic soul
walnut export review.db --share skill:traffic file:2 schedule:1
```

Templates accept named skills and optional `soul`. A shared workspace
also accepts selected files and ordinary schedules. Schedules have no due
time. Review their prompts and create a schedule to run them. Preview
and enable routines separately. Neither command overwrites a file or
copies the source secret store, providers, permissions, memory, or chat log.
Files, skills, prompts and personality text can themselves contain secrets.
Review every selected item before sharing. A full backup keeps private data.

### Webhooks and secrets

The model adds a row to `outbox` with `--allow-delivery`. A chat,
`walnut deliver`, or a worker sends it with an idempotency key, at most
five times. `walnut run` only queues it.

```sh
printf '%s\n' "$TOKEN" | walnut secret SLACK_TOKEN hooks.slack.com
```

Write `{{secret:SLACK_TOKEN}}` in the payload. Walnut fills it in at
delivery, only for the bound hosts and only over HTTPS. The workspace and
its backups hold each secret as plain text.

## Teams

Walnut can delegate work to other Walnuts in the same workspace. See
[Run a team](../knowledge/teams.md).

## Call Walnut from a program

`walnut run` runs one turn without a terminal and prints one line of JSON.

```sh
walnut run --session review "Find the three largest expenses."
printf '%s\n' "Which are recurring?" | walnut run --session review -
```

```json
{"status":"ok","session":"review","turn":2,"answer":"33","artifacts":[],"error":null}
```

Each call without `--session` starts a new conversation. `--attach` saves
files even if the turn fails. The journal of `--session review` is
`walnut log agent-review`.

| Exit code | Meaning |
| --- | --- |
| 0 | Turn finished |
| 1 | Runtime error |
| 2 | Invalid input, or no open turn to resume |
| 3 | Turn paused for a timer or an answer |
| 4 | Session busy or unfinished |
| 130 | Interrupted. The turn stays open for `--resume` |

## Python in the sandbox

Walnut runs small programs in the embedded Lua. It uses CPython 3.15 in
WebAssembly for the Python library, and downloads it on first use to
`~/.cache/walnut/cpython-wasi`. If the download fails, get
`python-3.15.2-wasi_sdk-33.zip` from the
[release page](https://github.com/brettcannon/cpython-wasi-build/releases/tag/v3.15.2)
and install it:

```sh
walnut wasm install-cpython --path PATH \
  --sha256 b8a63559c56760bbdc310dedb74fd69d10bcbafae26b705bea0ad353ad256888
```

`walnut wasm install-pkg FILE...` adds packages of pure Python to
`/workspace/.pylib`. A native extension is refused.

`/skill python`, `/skill lua`, and `/skill sql` show the functions that a
script can call. Three rules matter to a reader of a journal:

- Each SQL statement of a script commits when it runs. A later error does
  not undo it. The files of a script are saved only if it ends well.
- The final expression of a program is its result.
- Each call to the runtime is a row in `_wasm_effects`.
  `walnut wasm replay TURN CALL_ID` runs the program again from these rows,
  without a network, and compares the output.

### WebAssembly modules

A module exports `run`. To call the runtime, it imports `effect` from
`walnut`, which takes the address and length of a JSON request and of a
buffer for the response. This module reads the clock:

```wat
(module
  (import "walnut" "effect" (func $effect (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"kind\":\"clock_now\"}")
  (func (export "run") (result i64)
    (drop (call $effect (i32.const 1024) (i32.const 20) (i32.const 4096) (i32.const 1024)))
    (i64.const 7)))
```

Run it with `walnut wasm exec wat clock.wat`. In SQL,
`wasm_eval(wasm_wat(TEXT), FUNC, INPUT)` runs a pure function.

### Try a change in a copy

`branch_race` runs each candidate on a copy of the workspace, runs its
`verify_sql`, and commits the first one that passes. See
`/skill speculate`. A copy cannot edit local files or run commands, and the
workspace can have at most 128 MiB.

## Tool servers

A server of the Model Context Protocol (MCP) offers tools to the model.
Register it once, then attach it to the chats that need it.

This server offers one tool. It needs the Python package `mcp`.

```python
from mcp.server.mcpserver import MCPServer
from mcp.types import ToolAnnotations

mcp = MCPServer("calculator")

@mcp.tool(annotations=ToolAnnotations(readOnlyHint=True))
def add(a: int, b: int) -> int:
    """Add two numbers."""
    return a + b

mcp.run()
```

```sh
walnut mcp add calculator -- python3 "$HOME/mcp-servers/calculator.py"
walnut mcp call calculator add '{"a": 2, "b": 3}'
```

Type `/mcp calculator` in a chat to attach it.
`walnut mcp auto calculator on` attaches it to each new chat.

| Policy | Read-only tools | Other tools |
| --- | --- | --- |
| `ask` (default) | Ask for each call | Ask for each call |
| `reads` | Run | Ask for each call |
| `allow` | Run | Run |

- **A server runs with your account.** It also decides which of its tools
  are read-only, and Walnut does not check that. A read-only tool can cost
  money.
- Without a person, a call that needs approval fails. Set the policy to
  `reads` or `allow` for a server that `walnut run` or a job uses.
- A helper asks you before its first call, also with `--yolo`.
- Bind a key to a server with the scope `mcp:NAME`. Pass it in a header, or
  in an environment variable with `--env NAME=SECRET`:

```sh
printf '%s\n' "$PARALLEL_API_KEY" | walnut secret parallel_key mcp:parallel
walnut mcp add parallel --url https://mcp.parallel.ai/mcp \
  --header 'Authorization=Bearer {{secret:parallel_key}}' --policy reads --auto
```

- `--oauth` opens a sign-in. If the browser is on another computer, copy
  the address of its last page and paste it into the terminal.

## Model providers

Walnut uses the OpenAI Responses API, not Chat Completions. `/providers`
adds a provider and its key in a menu. The same with commands:

```sh
printf '%s\n' "$ZAI_API_KEY" | walnut secret zai_key api.z.ai
walnut provider add zai --url https://api.z.ai/api/v1 --secret zai_key
walnut config model zai/glm-5.4
```

- The prefix `zai/` selects the provider in `model`, `luna`,
  `search_model`, and `team_model`. A name without a registered prefix uses
  `OPENAI_API_KEY` and `OPENAI_BASE_URL`.
- Luna needs a `/decisions` endpoint. If no provider has one, set `route`,
  `direct`, and `luna_review` to `0`.
- Web search needs a provider with the `web_search` tool, or an MCP server:
  `walnut config search_model mcp:SERVER`. Check that the terms of a plan
  permit Walnut.

## Luna

Luna is a small model that answers with a probability, a choice, or a
score. It selects the effort and the context of a turn, reviews a draft
against the evidence, and answers questions of the main model
(`/skill luna`). It grants no permission, and its review does not prove an
answer.

`walnut config route 0` stops the routing and `luna_review 0` stops the
review. Direct questions still work. `walnut usage` shows each kind of
call.

## Settings

| Key | Meaning |
| --- | --- |
| `model`, `luna` | Main model and decision model |
| `search_model` | Model for web search, or `mcp:SERVER`. Empty uses the main model |
| `route`, `luna_review` | Set to `0` to stop the routing or the draft review |
| `effort`, `effort_mode` | Effort when `route` is `0` or `effort_mode` is `fixed` |
| `direct` | `0` off, `1` record only, `2` answer |
| `recall`, `skill_discovery` | Offer earlier chats and preferences, or matching skills |
| `auto_skills` | Set to `0` to stop proposals and checks of skills |
| `luna_workers` | Luna calls at the same time, from 1 to 32 |
| `context_window`, `compact_at` | Capacity of the model, and a threshold for a summary, in tokens. `0` waits for an overflow error of the provider |
| `context_mode` | `1` adds result IDs to a summary, `2` also lets the model ask for one. [Measured](../notes/context.md), with no gain |
| `max_rows`, `max_chars` | Largest result that the model gets |
| `sql_timeout`, `command_timeout`, `mcp_timeout` | Limits in seconds |
| `lease` | Seconds that a process holds a session |
| `cpython_fuel`, `cpython_memory`, `query_max_bytes` | Limits of one Python script. Raise the last two together |
| `cpython_auto_install`, `cpython_wasm_dir` | Download CPython, or the folder that holds it |
| `mcp_spill_bytes`, `mcp_pool` | Largest saved result of a tool server, and `1` to keep its process open for 60 seconds |
| `webhook_private` | Set to `1` to permit private addresses |
| `team_*` | See [Run a team](../knowledge/teams.md#limits) |

Environment: `OPENAI_API_KEY`, `OPENAI_BASE_URL`, `WALNUT_DB`, `NO_COLOR`,
`WALNUT_CPYTHON_WASM` (replaces `cpython_wasm_dir`), and `SSL_CERT_FILE`
(replaces the built-in certificates).
