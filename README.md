<p align="center">
  <img src="logo.svg" alt="Walnut, a smiling walnut wearing a database cylinder as a hat" width="180">
</p>

# Walnut

Walnut is a knowledge-work agent that lives in one SQLite file. That file
holds your conversations, your data, the agent's procedures, and a journal
of every step. If a run stops, Walnut continues from the journal.

```text
   you ──▶ walnut ──▶ model ──▶ exec ──▶ SQL or Lua ──▶ ~/.walnut.db
```

This README starts simple and goes deeper section by section. Stop reading
when you have what you need.

1. [Quick start](#quick-start): first answer in one minute
2. [Everyday use](#everyday-use): chat, files, and outputs
3. [Teach Walnut](#teach-walnut): skills and saved knowledge
4. [Automate](#automate): schedules, webhooks, and secrets
5. [Call Walnut from another agent](#call-walnut-from-another-agent)
6. [How it works](#how-it-works): execution, permissions, and recovery
7. [Reference](#reference): commands, settings, and exit codes

## Quick start

You need Python 3.11 or later, [uv](https://docs.astral.sh/uv/), and an
OpenAI API key.

```sh
export OPENAI_API_KEY=sk-...
uv run walnut "What is 16 + 17?"
```

Walnut creates `~/.walnut.db` on the first run. To use another file, set
`WALNUT_DB`:

```sh
export WALNUT_DB=./project.db
```

Run `uv run walnut --help` to see all commands.

## Everyday use

### Chat

Run `uv run walnut` to open a chat. Each new chat continues the latest
conversation in the same database.

| You want to | Run |
| --- | --- |
| Open a chat | `uv run walnut` |
| Ask once and return to the shell | `uv run walnut "your message"` |
| Start a separate conversation | `uv run walnut --new "your message"` |
| Browse conversations | `uv run walnut sessions` |
| Read a transcript | `uv run walnut log [session]` |

Inside the chat, these commands are available:

| Chat command | Action |
| --- | --- |
| `/help` | Show commands |
| `/sessions` and `/switch ID` | Find and open a recent conversation |
| `/new` | Start a new conversation in this workspace |
| `/resume` | Recover the unfinished turn of the current conversation |
| `/skills` and `/artifacts` | Browse procedures and saved files |
| `/usage` | Inspect calls, tokens, cache hits, and time |
| `/exit` | Leave the chat |

Chat tips:

- Press Tab to complete commands when readline is available.
- End a line with a backslash (`\`) to continue on the next line.
- Press Ctrl+C to interrupt work. Press Ctrl+D to leave.
- Set `NO_COLOR=1` to disable color. Piped output stays plain.

### Work with files

Import a file, ask a question, and export the result:

```sh
uv run walnut import expenses.xlsx
uv run walnut "Find the three largest expenses and save a chart."
uv run walnut artifacts
uv run walnut export 3 chart.svg
```

- `import` loads XLSX and CSV files into SQLite tables. It also accepts
  Markdown, plain text, and JSON.
- `artifacts` lists saved outputs. Add an ID to see where an output came
  from, for example `uv run walnut artifacts 3`.
- `export ID PATH` writes a saved output to disk.

Walnut can also research the web:

```sh
uv run walnut "Research this question and save a cited Markdown brief."
```

Charts are self-contained SVG or HTML. Walnut stores and exports these
bytes without rendering or sanitizing them. Inspect active formats as text
before you open them.

### Undo and back up

```sh
uv run walnut undo
uv run walnut backup snapshot.db
```

- `undo [turn]` reverses the tracked changes of the latest turn, or of the
  turn that you give.
- `backup PATH` saves a consistent snapshot, even while Walnut runs.

### Give extra permissions

By default, the model cannot delete or change existing data, and it cannot
send webhooks. Grant these permissions for one turn only:

```sh
uv run walnut --allow-destructive "Remove duplicate rows from expenses."
uv run walnut --allow-delivery "Post the weekly summary to our webhook."
```

A permission applies to that turn and stays with it during recovery.

## Teach Walnut

### Skills

A skill is a short procedure stored in the `skills` table. The model finds
and reads skills when it needs them. The initial prompt does not include
skill bodies, the database schema, or saved facts.

The model uses queries like these to discover skills:

```sql
SELECT skill, section FROM skills ORDER BY skill;
SELECT body FROM skills WHERE skill = 'research';
SELECT skill, section FROM skills WHERE body LIKE '%chart%';
```

You can add a skill yourself, or ask Walnut to save one:

```sh
uv run walnut sql "INSERT INTO skills(skill, section, body) VALUES ('planning', 'Review saved procedures', 'Run SELECT skill, section FROM skills ORDER BY skill;')"
```

Facts about skills:

- Each section describes when to use the procedure.
- Walnut installs each starter skill one time per database. Your edits and
  deletions survive restarts.
- The model needs `--allow-destructive` to update or delete a section.
- Skills give instructions. They grant no permissions.

### Saved knowledge

The model saves knowledge during a turn. It creates its own tables, views,
and indexes as needed. Older databases keep their tables and the saved
queries in `_helpers`.

### Executable skills

A skill with one section named `sql` or `lua` is a program:

```sql
INSERT INTO skills VALUES
  ('inventory', 'sql', 'SELECT skill, count(*) FROM skills GROUP BY skill');
```

Ask Walnut to run `inventory`. The model calls
`exec` with `{"language":"skill","code":"inventory"}`.

- The program runs with the same limits and permissions as direct execution.
- Walnut pins the source before it runs. Recovery uses that version, even
  after an edit.
- Run the `skill_report` skill for success and elapsed time by version.
- The `evaluation` skill shows how to check results against independent
  criteria.
- `_skill_runs.result_id` points to the output in `_log`.
  `_skill_runs.usage_id` points to the model call in `_usage`. Count a
  shared model call only one time when you total tokens.

## Automate

### Schedules

```sh
uv run walnut schedule 2027-01-15T09:00:00+01:00 "Summarize my open tasks"
uv run walnut schedule 2027-01-11T09:00:00 --calendar weekly --zone Europe/Zagreb "Summarize open tasks"
uv run walnut schedule 2027-01-15T09:00:00+01:00 --every 86400 "Check the inbox"
```

| Kind | How to write it | Behavior |
| --- | --- | --- |
| One time | Time with a UTC offset | Runs one time |
| Fixed interval | `--every SECONDS` | Merges missed runs into the latest one |
| Daily or weekly | `--calendar daily` or `weekly` with `--zone` | Keeps the local time |

At a clock change, a calendar schedule uses the first occurrence of a
repeated hour. It moves a missing hour forward by the offset change.

Manage schedules:

- `uv run walnut schedules` lists upcoming work.
- `uv run walnut cancel-schedule ID` stops a schedule and its unstarted jobs.

### Run due work

Nothing runs until something calls `tick`:

```sh
uv run walnut tick
```

`tick` runs due jobs, wakes paused turns, and sends queued webhooks. To run
it every minute on Linux, install the [systemd timer](adapters/systemd/README.md).
Run `uv run walnut resume` to recover unfinished turns by hand.

### Webhooks and secrets

The model sends data out of Walnut only through the `outbox` table. It adds
a webhook row inside its transaction. Then `walnut deliver` or
`walnut tick` sends the row with an idempotency key. Delivery retries a
failed row up to five times.

To give a webhook a credential, store a secret and bind it to hosts:

```sh
printf '%s\n' "$TOKEN" | uv run walnut secret SLACK_TOKEN hooks.slack.com
```

A payload refers to the secret as `{{secret:SLACK_TOKEN}}`. Walnut fills it
in only at delivery time, only for the bound hosts, and only over HTTPS.
Error messages hide secret values.

## Call Walnut from another agent

`walnut run` runs one turn without a terminal. It writes one line of
JavaScript Object Notation (JSON) to standard output.

```sh
uv run walnut run --session review "Find the three largest expenses."
printf '%s\n' "Which are recurring?" | uv run walnut run --session review -
uv run walnut run --db ./scratch.db --text "What is 16 + 17?"
```

A typical response:

```json
{"status":"ok","session":"review","turn":2,"answer":"33","artifacts":[],"error":null}
```

- The same fields appear on failure. Each artifact has an `id`, `name`, and
  `format`.
- `--text` prints only the answer and sends errors to standard error.
- Give the prompt as one quoted argument. Use `-` or omit it to read
  standard input. A prompt argument takes precedence over standard input.
- Without `--session`, each call starts a new conversation and returns its
  ID. Pass that ID to continue.
- `--resume` recovers an unfinished turn without a new message. It keeps the
  original permissions.
- `walnut log agent-review` shows the journal for `--session review`.
- `--non-interactive` and `--json` at the top level are aliases for `run`.

Agent sessions never replace your own conversation. All sessions share the
workspace data, so sessions are **not a security boundary**. Use `--db PATH`
to give a caller a separate workspace. Agent mode leaves webhooks queued
for `walnut deliver` or `walnut tick`.

## How it works

```text
         Strong model
       plans and learns
               │
              exec
          ┌────┴────┐
         SQL       Lua
          │         │
          └────┬────┘
             SQLite
               │
       Cheap decision model (Luna)
```

### One tool: `exec`

The model has one tool, `exec`. It writes SQL for database work and Lua for
other calculations. Lua runs in a bounded subprocess. Lua can return a
workspace request for sources, artifacts, and other host work.

In SQL mode, the model can send several statements in one call:

```sql
CREATE TABLE totals AS SELECT category, sum(amount) AS total
FROM expenses GROUP BY category;
SELECT sum(total) FROM totals;
```

- Walnut runs the statements in order and returns the last result.
- Walnut checks permissions for each statement.
- The batch shares one time budget (`sql_timeout`).
- An error rolls back the full batch and reports the statement number.
- Walnut commits the changes and the journal entry together. The model omits
  `BEGIN` and `COMMIT`.

The owner command `walnut sql` runs one statement outside the sandbox.

### Permissions

The runtime, not the prompt, enforces permissions. The model can read its
own tables and some harness tables, such as `_log`, `_usage`, and
`_decisions`. It cannot attach databases, open transactions, or create
temporary objects. It can only add rows to `outbox`. Destructive SQL and
webhook delivery need the flags in [Give extra permissions](#give-extra-permissions).

### Recovery

Every step goes into the `_log` journal in the same transaction as its
effect. Network calls happen outside write transactions. If a turn stops,
`walnut resume`, `/resume`, or `walnut run --resume` continues from the
last committed step.

### Luna decisions

Luna is a cheap model for many small judgments. The model calls it
through Lua:

```lua
return request("decide", {text="Due today", question="Is this urgent?"})
return request("choose", {text="Train", options={"air","land"}})
return request("decide_batch", {query="SELECT id, body FROM mail LIMIT 50", question="Is this urgent?"})
```

Read the answers with SQL:

```sql
SELECT item, answer FROM _decisions WHERE turn = 2 AND call_id = 'example';
```

- A batch accepts up to 100 unique integer or text IDs. Each row has one
  text value of up to 50,000 characters. Give `options` for choices.
- Walnut runs up to 12 Luna calls at the same time. Change this with
  `uv run walnut config luna_workers 4` (1 to 32).
- Identical inputs share one request. A matching model, question, options,
  and text reuse the latest saved answer across sessions. Use `fresh=true`
  for a new judgment.
- Walnut saves the inputs before it calls Luna. It commits each answer with
  its journal entry. Recovery skips completed rows. An interrupted group
  can repeat requests that it did not commit.
- Inputs and answers stay in the database as readable data. Send only data
  that is suitable for the model provider.

By default, Luna also selects the reasoning effort of the main model. To
compare with a fixed effort:

```sh
uv run walnut config route 0
uv run walnut config effort medium
uv run walnut usage
uv run walnut config route 1
```

### Context and caching

The main model receives stable session instructions, a session cache key,
and the growing conversation. The provider can reuse the prompt prefix.
`uv run walnut usage` shows cached and uncached input tokens and the cache
percentage. Times add up across calls, including concurrent calls.

When usage reaches `compact_at`, Walnut summarizes the completed steps and
keeps the current request. A long turn can compact more than one time. The
full journal stays in `_log`. A new summary changes the prompt prefix.

## Reference

### Commands

| Command | Action |
| --- | --- |
| `walnut [prompt]` | Open a chat or ask once |
| `walnut --new [prompt]` | Start a new conversation |
| `walnut -c [prompt]` | Continue the latest conversation |
| `walnut run [prompt]` | Run one turn for another agent |
| `walnut sessions` | Browse recent conversations |
| `walnut log [session]` | Read a transcript |
| `walnut import PATH` | Save a file and load spreadsheet tables |
| `walnut artifacts [ID]` | List outputs or inspect their sources |
| `walnut export ID PATH` | Write a saved output |
| `walnut sql STATEMENT` | Run SQL as the owner outside the sandbox |
| `walnut backup PATH` | Save a consistent SQLite snapshot |
| `walnut undo [turn]` | Reverse tracked changes |
| `walnut usage [session]` | Inspect tokens, cache hits, and time |
| `walnut config [key [value]]` | Read or change settings |
| `walnut schedule WHEN PROMPT` | Schedule work |
| `walnut schedules` | List upcoming work |
| `walnut cancel-schedule ID` | Cancel a schedule and its unstarted jobs |
| `walnut tick` | Run due jobs and send queued webhooks |
| `walnut resume` | Recover open turns and send queued webhooks |
| `walnut secret NAME HOSTS` | Read a secret from standard input for comma-separated hosts |
| `walnut deliver` | Send queued webhooks |

### Settings

Run `uv run walnut config` to see the current values. Run
`uv run walnut config KEY VALUE` to change one.

| Key | Default | Meaning |
| --- | --- | --- |
| `model` | `gpt-6.2-sol` | Main model |
| `luna` | `gpt-6-luna` | Cheap decision model |
| `route` | `1` | Let Luna select reasoning effort (`1`) or not (`0`) |
| `effort` | `medium` | Reasoning effort when `route` is `0` |
| `luna_workers` | `12` | Concurrent Luna calls (1 to 32) |
| `compact_at` | `100000` | Token count that starts compaction |
| `max_rows` | `50` | Rows returned to the model for each result |
| `max_chars` | `8000` | Characters returned to the model for each result |
| `sql_timeout` | `10` | Seconds for each SQL batch |
| `lease` | `120` | Seconds that a worker holds a session |

### Environment variables

| Variable | Meaning |
| --- | --- |
| `OPENAI_API_KEY` | Required. Key for planning, search, and Luna |
| `WALNUT_DB` | Database path. Default is `~/.walnut.db` |
| `NO_COLOR` | Set to `1` to disable color |

### Exit codes for `walnut run`

| Code | Meaning |
| --- | --- |
| 0 | Turn finished |
| 1 | Runtime error |
| 2 | Invalid input, or no open turn to resume |
| 3 | Turn paused until its scheduled wake time |
| 4 | Session busy or unfinished |
| 130 | Interrupted |

## Learn more

- [Walnut in two pictures](knowledge/architecture.md)
- [HTML spec](walnut-spec.html): the database and the run loop
- [Knowledge index](knowledge/index.md): decisions, intent, and records
- [Implementation learnings](learnings.md)
- [Systemd adapter](adapters/systemd/README.md)

## License

Walnut uses the [MIT License](LICENSE).
