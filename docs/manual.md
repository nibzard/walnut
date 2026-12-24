# Walnut command and runtime manual

[Start with an example](../README.md) · [Privacy](privacy.md)

Run commands from the repository root.

Walnut is an agent with a durable environment. It extends its own
capabilities with verified skills, coordinates teams of agents, and
inspects their histories. It compiles repeated work into SQL and
WebAssembly, so what the model works out once runs again as code.

You use Walnut from the command line for files, spreadsheets, research,
and recurring tasks. The Rust runtime stays general. One SQLite database
holds your conversations, imported data, skills, and a journal of each
step. That database makes Walnut specific to you.

The main model plans the work and runs tools. Luna helps it choose relevant
context, decide how much reasoning to use, and check answers. Walnut
enforces permissions and uses the journal to resume interrupted work.

The name starts with WAL, the SQLite write-ahead log. Walnut follows the
same rule: it commits each step together with its journal entry, and it
resumes from the journal after a crash. The "nut" is the hard shell. One
SQLite file holds the memory, skills, and journal, and the runtime guards
access to it.

[Quick start](#quick-start) · [Everyday use](#everyday-use) ·
[Skills](#teach-walnut) · [Automation](#automate) ·
[Teams](#work-with-other-walnuts) · [Agent mode](#call-walnut-from-another-agent) · [Luna](#luna-decisions) ·
[Reference](#reference) · [HTML guide](https://nibzard.github.io/walnut/)

## Build Walnut

On Linux, install Rust 1.97 or later with Cargo and a C compiler. Build the
executable from the repository root. It bundles SQLite, [Wasmtime](https://wasmtime.dev/),
a WebAssembly runtime, and an embedded Lua 5.4.7 runtime with zero external
downloads. Walnut also runs Python snippets without a system Python
installation via CPython 3.15 in a WebAssembly sandbox, downloading the
interpreter on first use. See [Python in the sandbox](#python-in-the-sandbox)
if the download fails.

```sh
cargo build --release --locked
target/release/walnut --help
```

To try a separate workspace, run
`target/release/walnut run --db ./trial.db --session demo "Hello"`.
See the [formal checks](../formal/README.md).

### Upgrade a workspace

Walnut upgrades existing workspaces to schema version 27 in one transaction.
It refreshes built-in views and recognizes shipped defaults by their content.
It preserves edited skills and custom instructions. If a newer version created
the workspace, use a Walnut release that supports that version.
See the [upgrade checks](../notes/remediation.md).

## Quick start

Build Walnut as shown above. Set `OPENAI_API_KEY` for model calls.
From the repository root, run the following commands.

```sh
export PATH="$PWD/target/release:$PATH"
walnut
```

For the invoice check, see the [worked example](../examples/work/).
Try these messages one at a time. When Walnut asks to read local files,
check the folder before you type `yes`.

```text
What files are in examples/?
Read examples/meeting-notes.txt and examples/invoices.json. Does the reminder match?
/usage
/exit
```

Use `/help` for common commands and `/help all` for the full list.
Use `run` for a single task in a fresh conversation.

```sh
walnut run --text "What is 16 + 17?"
```

### Try a spreadsheet

Attach the [sample expenses](../examples/expenses.csv) to a task.

```sh
walnut run --text --attach examples/expenses.csv "Count the rows and total the Amount (EUR) column."
```

The sample contains **47 expenses totaling €10,195.15**. The import runs
locally. Model requests can include imported data and file excerpts.

Walnut creates `~/.walnut.db` on first use. Run `walnut --db ./project.db`
to open a separate workspace for one chat. Put `--db PATH` before any
command to override `WALNUT_DB` for one invocation. For example, run
`walnut --db ./project.db info` to check the file. A command that the
agent runs receives the same path in `WALNUT_DB`. For example,
`walnut export ID PATH` in a session reads the workspace of that session.
The daemon of Python receives the path too.

Walnut asks before creating a file at an explicit path in a terminal.
Scripts still create it automatically. The parent directory must exist.
To use the same project for subsequent commands in this shell, run

```sh
export WALNUT_DB=./project.db
```

Run `walnut --help` for everyday use and `walnut --help-all` for the full reference.

## Everyday use

### Chat

Run `walnut` to continue the latest chat in this folder. If no folder
matches, Walnut starts a fresh chat. Use `/sessions` and `/switch ID` for
older chats. Automatic chat recall uses the same folder. Memory, skills,
and tables still belong to the workspace. Use `--db PATH` for separation.
Use `--new` to start another chat in the same folder. If another process
still runs the latest chat, Walnut shows `Running in another process`.

| You want to | Run |
| --- | --- |
| Open a chat | `walnut` |
| Run one fresh task | `walnut run --text "your message"` |
| Ask once in this folder’s latest chat | `walnut "your message"` |
| Start a separate conversation | `walnut --new "your message"` |
| Browse conversations | `walnut sessions` |
| Read a transcript | `walnut log [session]` |

Inside the chat, these commands are available:

| Chat command | Action |
| --- | --- |
| `/help`, `/help all` | Show common commands or the full list |
| `/attach PATH` | Save a file in the workspace and load spreadsheet tables |
| `/sessions` and `/switch ID` | Find and open a recent conversation |
| `/new` | Start a new conversation in this workspace |
| `/overview` | Show workspace counts, five recent skill versions with run counts, and five recent artifacts. OK counts completed runs, not verified answers. |
| `/info` | Show the workspace path, schema, size, counts, and latest managed backup |
| `/fresh` | Back up this workspace and start a chat with factory defaults |
| `/resume` | Recover the unfinished turn of the current conversation |
| `/skills` and `/artifacts` | Browse procedures and saved files |
| `/memory`, `/remember TEXT`, `/forget ID` | Inspect, save, or remove preferences |
| `/clock` | Show local time, Coordinated Universal Time (UTC), and Unix time |
| `/history` and `/skill NAME` | Review recent questions or read a skill |
| `/permissions [read\|ask\|yolo]` and `/files [PATH]` | Change local access and inspect files |
| `/fs [PATH]` | List the files of `/workspace`, or read one file |
| `/wasm [SUBCMD]` | Inspect WebAssembly modules, effects, replay, and branches |
| `/task PROMPT`, `/watch SECONDS PROMPT` | Queue one task or repeat it |
| `/tasks`, `/result JOB`, `/cancel ID` | Review jobs, read an answer, or stop a schedule |
| `/undo [TURN]` | Confirm a reversal of tracked changes in SQLite, `/workspace`, and edited local files |
| `/agents`, `/tree`, `/budget` | Inspect a team and its limits |
| `/spawn PROMPT`, `/assign NAME PROMPT` | Queue work for a temporary or named agent |
| `/wait ID`, `/watch task ID`, `/cancel task ID` | Process, monitor or cancel delegated work |
| `/messages`, `/events`, `/facts`, `/results [ID]` | Read shared work and its sources |
| `/show TURN` | Inspect calls, result IDs, errors and usage in this chat |
| `/usage` | Inspect calls, tokens, cache hits, and time |
| `/providers` | Add providers and keys, and choose the model of each role |
| `/model` | Choose a model from the two newest available versions of each GPT family and set reasoning effort |
| `/exit` | Leave the chat |

Chat tips:

- Type `/` to see commands and descriptions. Keep typing to filter the list.
  Use the arrow keys to select a suggestion or Tab to complete it.
  Press Enter to run a unique prefix, such as `/ex` for `/exit`.
  If several commands match, type more letters.
- Type `/skill ` to complete a saved skill name. Walnut also suggests
  identifiers for `/switch`, `/forget`, `/cancel`, `/result`, and `/undo`.
- End a line with a backslash (`\`) to continue on the next line.
- Paste a file in a block with its name. See [Paste a file](#paste-a-file).
  While the block is open, Enter starts a new line. A hint shows the line
  that closes the block.
- Paste a table of 10 lines or more without a block. Walnut saves it as a
  file.
- Press Ctrl+C to interrupt work. Press it again within two seconds to exit. Ctrl+D also exits.
- Set `NO_COLOR=1` to disable color. Piped output stays plain.

### Time and dates

Walnut reads the computer clock before each main model call. It includes
the local date, time zone, UTC offset, request time, and elapsed time.
After an interactive prompt, the final timer shows active time and time
waiting for input separately. Active time includes model and tool calls.
Use `/clock` to check the time without a model call. Use `/history` to see
local request times. The schedule list uses UTC.

“Today” and “yesterday” use local midnight boundaries. “Last week” means
the previous Monday through Sunday. These lookups include the current chat.
A request such as “Run this task in 15 minutes” measures the delay from
when Walnut received the request. Actual execution depends on the worker
or the next `tick`.

### Remember preferences and find earlier work

Try these messages in one chat.

```text
/remember Use three bullets for weekly reports.
Save my weekly report procedure as a skill called weekly_brief.
/new
What format do I prefer for weekly reports?
/skill weekly_brief
```

A new chat shares the workspace. Walnut considers ten recent preferences,
five matching skills, four imported table schemas and three prior turns.
Luna can select a skill, filter unrelated history and omit irrelevant schemas.
The main model can query SQLite for more detail. Full-text search matches
words in questions and answers. For “where did we leave off?”, Walnut selects recent turns.
Scheduled jobs and agent sessions do not participate in automatic chat recall.

Use `walnut config recall 0` to disable automatic recall on the next
launch. Use `1` to enable it. This setting does not restrict SQL access.
`/forget` removes a preference. Earlier messages and journal records remain
searchable. Use a separate `WALNUT_DB` for work that needs isolation.

### Work with files

Run `walnut` in a folder that contains only files you want to share.
Ask “What is in the examples folder?” or “Summarize the meeting notes.”
In a default chat, use `/permissions read` before a code review. This grants
folder reads to the chat and its agents. It blocks local edits and
all commands, including Git. Walnut can still list, read, and search files.
This setting controls local files and commands only.

You can also choose at the first local prompt.

- Type `g` at a folder prompt to include Git status, history and differences.
  This can expose hidden tracked files and prior revisions. The option needs a
  standard checkout on Linux with Git and Bubblewrap in `/usr/bin`.
  Walnut mounts the checkout read-only and isolates the command from the network.
  Ask for one file to narrow a large diff.
- Type `r` for the same read-only access. Walnut skips a pending command or edit.
- Press Enter or type `y` to allow folder reads for the chat or approve the
  displayed command or edit once.
- Type `n` or press Ctrl+C to deny the request.
- Type `yolo` to approve the request and all later requests in this chat.
  See [Skip approvals for trusted work](#skip-approvals-for-trusted-work).

Use `/permissions` to check access. Use `/permissions ask` to restore prompts
for new requests. Starting a new chat, switching chats, or exiting clears
the interactive grant. Existing direct assignments keep their read access.

Use `walnut --allow-local` for read-only access from the start.
This mode disables edits and commands.
Walnut can list folders and read UTF-8 text below the launch folder.
It skips hidden names and cannot follow symbolic links or write local files
through this permission. Directory listings and file excerpts go to the
model and stay in the SQLite journal. Closing chat leaves earlier results
in the journal.

After a restart, resume in the original folder. Approve access again in
chat or supply `--allow-local` for a turn that already had read access.
Walnut checks the folder path, device, and directory identity. If the
folder changed or the original is unknown, start a new turn.
Existing direct assignments retain their scoped read grant.
For a single request, use `walnut --allow-local "List this folder"`.

Ask Walnut to find a phrase in local files. Search checks names and text,
skips files over 512,000 bytes for content, and stops after 30 matches,
2,000 files, or about three seconds. Narrow the search to a subfolder
or a single file. In one file, request up to five lines of context on
each side of a match. File pages report the next byte offset after the
displayed text, including when multiple files share a response.

Use `walnut --review` to enable local reads and review each proposed
edit or command in interactive chat. Try “Show the current Git branch.”
Read the proposed arguments or replacement text. Press Enter to proceed, or
type `n` to deny.
Walnut can create a text file or replace one unique passage in an existing
file up to 1 MB. It checks for changes before replacing the file.
Walnut can also change several files in one step, with up to 50 edits and one
approval. If one edit fails, Walnut restores the other files.
`walnut undo` reverses these edits. See [Undo and back up](#undo-and-back-up).

After an edit, Walnut checks the syntax of the file. It reports only
failures to the model. JSON needs no other program. Other files need a
program on your `PATH`: `python3` for Python, `rustfmt` for Rust, `gofmt`
for Go, `node` for JavaScript, and `bash` for shell scripts. The check
parses the file and does not run it. Walnut skips the check when the
program is missing or takes more than five seconds. No report does not
prove that the file is correct.

**Commands run with your full account access.** They can read secrets,
change files outside the folder, or access the network. Walnut sends command
output to the model. For output over 6,000 bytes, it sends the first 2,000
bytes and the last 4,000 bytes. Only approve commands you understand. A command
stops after 120 seconds. Change this limit with `walnut config
command_timeout`. The model can request up to 1,800 seconds for one command,
and the approval shows the limit. Undo cannot reverse commands, or the files that a
command changes.
If Walnut stops after approval, verify the outcome before you retry.

Import a file, ask a question, and export the result:

```sh
walnut import examples/expenses.xlsx
walnut "Find the three largest expenses in expenses.xlsx and save an SVG chart."
walnut artifacts
walnut export ID chart.svg
```

- `import` loads XLSX and CSV files into SQLite tables. It also accepts
  Markdown, plain text, JSON, XML, HTML, SVG, YAML, TOML, log, Python, and
  SQL files. One command can import several files. Each file also goes to
  `/workspace` as a copy for scripts. See [/workspace files](#workspace-files).
- `artifacts` lists saved outputs. Add an ID to see where an output came
  from, for example `walnut artifacts 3`.
- Replace `ID` with the chart ID from `artifacts`. Choose a new file name
  for the export.

Walnut can also research the web:

```sh
walnut "Research this question and save a cited Markdown brief."
```

Charts are self-contained SVG or HTML. Walnut stores and exports these
bytes without rendering or sanitizing them. Inspect active formats as text
before you open them.

#### Paste a file

Put a file in a block in your message. The first line of the block has
three backticks and the name of the file. Walnut imports the block as a
file in `/workspace`. The model gets one line about the file. It does not
read the content as text.

````text
Compare these meals with my plan.

```meals.csv
date,meal,calories
2026-10-01,breakfast,380
2026-10-01,lunch,520
```
````

- The model sees `Pasted file: /workspace/meals.csv (artifact 7;
  CSV table input_7_1 with 2 rows; columns c1 date, c2 meal, c3 calories)`.
  A Python script reads the file with `open('/workspace/meals.csv')`.
- A file block uses the formats of `walnut import`, but not XLSX. Only a
  CSV block makes a table.
- Walnut does not replace a file of `/workspace`. If `/meals.csv` is
  there, the new file is `/meals-8.csv`. The number is the ID of the new
  artifact. If that path is also in use, the file is `/meals-8-2.csv`.
- The file stays for the later turns of this conversation and of a new
  conversation.
- `walnut undo` of that turn removes the file, the table, and the
  artifact.

Rules of a file block:

- The last line of the block has backticks only. Use at least as many
  backticks as the first line. If the content has a line that starts with
  backticks, use four backticks for the block.
- The name has a known extension and at most 200 bytes. It can have
  letters, digits, and `. - _ + ( ) # @`. A name with a space, a path, or
  `?` stays text.
- A block with another label stays a code block, for example ```` ```python ````
  or ```` ```json ````.
- A block in four spaces or in a tab stays text. A block in a code block
  stays text.
- One message holds at most 8 file blocks and tables with 8 MB in total. A
  ninth file block stops the message. A table above the limits stays text.
- Walnut imports the blocks of a prompt that you type or pipe. It does not
  import the blocks of a schedule prompt or of a worker assignment.
- Text without a file block or a table does not change.

Walnut stops the message when a block has no closing line. It shows the
name of the block and the number of backticks. It imports nothing. The
closing line must be its own line. Press Enter after the last row of a
paste that has no line break at the end.

To paste a file from the shell, put the block in the input of the command:

```sh
{ printf '```meals.csv\n'; cat meals.csv; printf '```\n'; } | walnut "Give the daily totals."
```

The journal keeps your complete message in a `paste` row and the list of
files in a `paste_files` row. A pasted table is in the same rows. The
files count toward the limit of 64 MiB for `/workspace` when a script
starts.

**A table without a block.** Walnut also finds a table in the plain text
of your message. You do not type a block. A table has 10 lines or more
with the same number of cells. The first line has the column names.
Walnut saves it as `/workspace/table-N.csv` and as a table `input_T_1`.
The model gets one line about the file, the same as for a file block.

```text
Sum the calories of these meals.

date	calories
2026-10-01	380
2026-10-02	410
```

The example shows two rows. A table needs 10 lines or more.

Rules of a table without a block:

- All the lines use one delimiter: a tab, a semicolon, a comma, or a
  pipe.
- Each line has 2 to 100 cells.
- A table has at most 20,000 rows.
- A pipe table is a Markdown table. Its first line starts with a pipe.
  The second line can be the alignment row.
- A table in a code block or in a file block does not change. Put text in
  a code block when you want the model to read it as text.
- A schedule prompt and a worker assignment do not import a table.
- Text that can be prose stays text. Walnut does not make a table from:
  - a line with a comma and a space after it;
  - a number with a separator, for example `12,345`;
  - a line with a quote that has no end on the same line;
  - a comma table with a line after it that has the same number of
    commas.
- A semicolon with a space after it separates cells only when one line or
  more of the table has a semicolon with no space after it.
- Walnut does not stop a message because of a table. A table above a
  limit stays text.

### Undo and back up

```sh
walnut undo
walnut backup snapshot.db
```

- `undo [turn]` reverses the tracked changes of the latest turn, or of the
  turn that you give. This includes the changes of `/workspace` that the
  model made in that turn. It restores a dropped table, view, index, or
  trigger. It reverses an `ALTER TABLE` that adds or renames a column, or
  that renames a table. It also reverses `walnut import`, `walnut fs
  write`, `walnut fs rm`, and `walnut fs import`. Each of these owner
  commands gets its own turn number. It also removes a
  [pasted file](#paste-a-file) of that turn with its table and artifact.
  Other shell commands are not tracked.
- `undo` also reverses the edits that the model made to your local files
  with `edit_local`. It works from any folder. It deletes a file that the
  edit created. If a file changed after the edit, Walnut keeps the file and
  reports it. Walnut saves the earlier text of each edited file in the
  workspace, so backups contain it too.
- `backup PATH` saves a consistent snapshot, even while Walnut runs.

### Start over or restore a workspace

Use `walnut --new` or `/new` to keep your data and start a conversation.
Use `walnut --fresh` or `/fresh` to start with only the built-in defaults.
Walnut saves the old workspace first. The new workspace uses the same path.
Credentials from the environment still apply. The backup contains the
old data, including any secrets stored in the workspace.

1. Run `walnut info` to check the path and schema without creating or
   upgrading a file. Use `walnut backup` to save a managed snapshot.
2. Close other chats and stop workers that use this file.
3. Run `walnut --fresh`. Check the workspace and backup paths before
   you confirm in the terminal.
4. To recover the old workspace, exit chat and run `walnut backups`.
   Copy the identifier in the first column.
5. Run `walnut restore ID` with that identifier or use
   `walnut restore ./snapshot.db`. Confirm the replacement. Walnut saves
   the current workspace first if it exists. Review restored schedules
   and pending work before restarting workers. Restoring a snapshot can
   repeat external actions.

Managed snapshots use a directory beside the database. For example,
`project.db.backups/` holds snapshots of `project.db`. Walnut lists
these snapshots newest first. Protect them like the original file.
Walnut keeps them until you remove them. A backup at a custom path
does not appear in this list.

Walnut saves a managed snapshot before upgrading an older workspace.
If the backup fails, the upgrade stops. Creation and upgrade notices
go to standard error. Use `info` or `backup [PATH]` to inspect or save
an old version before opening it. After restoring an older version,
the next normal command upgrades it again.

### Give extra permissions

Walnut records an undo for each SQL change of the model, and `walnut undo`
reverses a turn. By default, Walnut blocks webhook requests and SQL changes
that have no undo. To permit them for a single request, put the flag before
the prompt.

```sh
walnut --allow-destructive "Drop the column notes.extra."
walnut --allow-delivery "Post the weekly summary to our webhook."
```

A change has no undo when Walnut cannot build its inverse. Examples are a
dropped column, a change of `sqlite_sequence`, a change of a shadow table,
and the drop of a virtual table. With the grant, Walnut runs the change and
prints `(not undoable: TABLE)`.

In interactive chat, these flags apply to each new turn. Both grants
persist when Walnut recovers a turn. Delivery also permits messages to
configured peers. Children do not inherit the delivery grant. A child can
run SQL that has no undo only when the process that starts its turn has
`--allow-destructive` or `--yolo`. A task from a model turn also needs that
grant in the delegating turn.

### Skip approvals for trusted work

```sh
walnut --yolo
walnut --yolo "Show the current Git branch"
walnut run --yolo "List the files in examples"
```

**Use `--yolo` only with trusted content.** It enables local reads, edits,
commands, schedules, SQL changes that have no undo, and chat undo without
confirmation.
Commands have your full account access. They can delete files or send data
over the network. The built-in webhook queue still requires `--allow-delivery`.

The flag applies to new turns in this process, including new chats. Restart
without the flag to restore prompts. Resumed turns and background workers
do not inherit automatic approval. Schedules you create remain queued.

In a chat that started without the flag, type `yolo` at an approval prompt or
run `/permissions yolo`. The grant covers the current turn and later turns of
that chat. Use `/permissions ask` to restore prompts. A new chat, a switch to
another chat, or an exit also clears the grant.

## Teach Walnut

### Learn from repeated reads

Suppose you ask Walnut to count invoices over 30 days old. Later, you
ask for the same count with a 60-day threshold. If Walnut runs both
queries as separate `reads` calls in completed turns, it can learn a skill.

```sql
SELECT count(*) FROM invoices WHERE days > :value
```

Walnut compares the skill with the original queries on current data.
It also compares both forms with a third integer. It skips promotion
if a check fails, times out, or returns a partial result. These checks
verify the query transformation. You still need to check whether the
query answers your question.

Luna can suggest the skill on a later request. The model supplies the
integer from that request. SQLite binds the value and reads the current
rows. Walnut saves the value in `_skill_inputs` with the same turn and
call identifiers as the source in `_skill_runs`.

The built-in filter learner covers one table, one column or simple aggregate,
and one integer comparison. It considers one new template per turn.
Keep the same query structure across examples. The existing learner
can still save repeated identical reads. Set `auto_skills` to `0` to stop
learning. This leaves saved skills in place.

Walnut excludes a learned filter from discovery if its source table
changes or its saved code differs from the verified version. After a
table change, two new examples can teach Walnut a replacement. The
original stays available for inspection. Save a custom version under
a new name.

To try a parameterized skill yourself, use a workspace with an
`invoices` table and a `days` column.

```sql
INSERT INTO skills VALUES
  ('overdue', 'reads', 'SELECT count(*) FROM invoices WHERE days > :value'),
  ('overdue', 'description', 'Count invoices older than :value days. Append the integer to overdue.');
```

Ask Walnut to count invoices over 45 days old with `overdue`. The tool
call uses `{"language":"skill","code":"overdue 45"}`. Read skills accept
one signed 64-bit integer. The runtime keeps the usual read permissions
and resource limits.

### Learn a general calculation

Use the editable `specialize` skill to learn a read-only calculation from
past work. The model can propose a query across several tables or a
Python calculation. Walnut checks the proposal on a disposable SQLite
copy. The original code and the proposal must give the same output on
current data. This checks equivalence on those examples. Check the
original answers against independent evidence before you rely on them.

1. Ask Walnut to run `replay_examples`. Choose successful computations
   from at least two completed turns. Identify the changing inputs.
2. Ask Walnut to propose a skill with `specialize`. Review the saved
   procedure and its examples in `_proposals`.
3. On a later turn, solve another example independently with a new input.
   After that turn ends, ask Walnut to verify the proposal against it.
4. Run the verified skill on current data. Use `replay_report` to
   inspect proposals, checks, training turns and reuse.

For example, suppose results 35 and 52 sum claims by region above a
threshold. Supply the actual result IDs from your workspace. The final
expression of a Python script can be this request.

```python
request("replay", {
    "skill": "regional-total",
    "language": "reads",
    "description": "Sum claims. Append [region, minimum cents] as JSON.",
    "code": "SELECT sum(cents) AS total FROM claims WHERE region=json_extract(:input,'$[0]') AND cents>=json_extract(:input,'$[1]')",
    "cases": [[35, ["west", 10]], [52, ["east", 55]]]
})
```

If Walnut returns proposal 1, use a result from a turn that began after
the proposal. For example, result 88 used the input `["west", 40]`.

```python
request("replay", {"proposal": 1, "cases": [[88, ["west", 40]]]})
```

Call the verified procedure with language `skill` and code
`regional-total ["east", 25]`. SQL receives one JSON text parameter
named `:input`. Lua receives the decoded argument as `INPUT` and can call
`walnut.sql_query(sql, params)` for read-only public SQL; writes, filesystem,
clock, random, and journal access fail. Python receives the decoded argument as
`value`. Inside replayed Python, reads with `sqlite3` and
`host("reads", {"code": sql})` run, and a write fails. `walnut.query` is not
available inside replayed Python.
To rerun one old computation without proposing a skill, use
`request("replay", {"result": 35})`.

Walnut rejects partial query results, writes, access to the private
journal and calls to external services during replay. It checks up to
eight examples per batch on copies up to 128 MiB. Regular verified calls
read a consistent view of the current workspace. Changes to a public
table or view definition, or to the saved code, can make a skill stale.
Run a fresh computation and use a new name for a replacement.

Set `auto_skills` to `2` to use only model proposals for new learning.
The default `1` also keeps the built-in learner for simple reads.
Setting it to `0` stops new proposals and verification. Existing skills
and individual replays remain available.

### Answer with a verified skill directly

Walnut can answer a repeated request with a verified skill and no call of
the main model. The setting `direct` controls this step.

| Value | Effect |
| ---: | --- |
| `0` | Off |
| `1` | Record the answer that the skill gives. The main model still answers |
| `2` | Answer with the output of the skill |

Luna checks that one skill fits the request and selects each value from
the request. Walnut then checks the schema, the types, and the result. If
one check fails, the main model answers as usual. Only `reads`, Lua, and Python
skills that Walnut verified are eligible. Delegated and scheduled tasks
always use the main model.

Values `1` and `2` add up to two Luna calls to a request that has an
eligible skill. These calls contain the request, the code of the skill,
and up to eight earlier requests with their inputs. They do not depend on
`route`. Set `direct` to `0` to stop them.

Luna can accept a wrong match. Before you use `2`, read
[the measurements](../notes/2026-12-23-direct-dispatch.md#live-test).
This query compares each recorded answer with the results of the main
model in the same turn. Ignore the turns in which `fresh` is `0`.

```sh
walnut sql "SELECT d.turn, d.body->>'$[0].skill' AS skill, count(e.id) AS fresh, coalesce(max(e.output=d.body->>'$[0].output'),0) AS same FROM _log d LEFT JOIN _executions e ON e.turn=d.turn AND e.skill IS NULL AND e.ok WHERE d.kind='direct' AND d.body->>'$[0].state'='shadow' GROUP BY d.id"
```

### Adjust learning in one workspace

Walnut stores the defaults in the `policy` section of `learning_policy`.
The owner can change them without rebuilding Walnut. For example, require
three completed turns for an identical read and two later examples for
a model proposal.

```sh
walnut sql "UPDATE skills SET body=json_set(body,'$.reuses',3,'$.holdout',2) WHERE skill='learning_policy' AND section='policy'"
```

| Field | Default | Effect |
| --- | ---: | --- |
| `reuses` | 2 | Minimum completed turns for an identical query |
| `training` | 2 | Minimum training examples per proposal |
| `holdout` | 1 | Minimum examples from turns that started after the proposal |
| `outputs` | 2 | Minimum distinct outputs across both batches |
| `filter` | Integer comparison | Regular expression for automatic filter proposals |

The defaults are also the minimum counts. Each batch accepts at most
eight examples. The filter pattern uses two capture groups for the source
table and a trailing integer. A missing or invalid pattern skips new
filter proposals. The pattern cannot publish a skill directly. Walnut
still compares the two original queries and a third input. Keep the
pattern narrow enough to distinguish a changing input from a fixed rule.

### Review learning

- Query `_executions` for the request, program, input, output and cost of
  each completed tool call. Use `turn_tokens` once per turn, since multiple
  calls can share a turn. A successful call can still give a wrong answer.
- Ask Walnut to run `learning_report` to see replay checks, reuse, execution
  time, and mean tokens and elapsed time per completed turn. A turn can
  include other work. Count shared turns once when combining reports.
- Use `evaluation` to check results against independent evidence.
- Use `specialize` to guide the model through saving a reusable read.
  Use `improve_learning` to review mistakes and propose edits to that
  procedure. Both are editable skills. Walnut does not change model weights.

### Skills

A skill is a short procedure stored in the `skills` table. Walnut matches
request terms against skill names, section titles and short descriptions.
It offers up to eight candidates: exact name matches first, then the candidates
with the most matched terms. Luna can select one of them during routing.
For a prose procedure, the main model receives up to 1,200 characters.
For a Python or SQL procedure, it receives the skill name, execution arguments
and up to 160 characters of description. It can inspect the source with SQL.
Selection alone never executes a skill.

To describe an executable skill, save a second row with the same skill
name and section `description`. Include the purpose, inputs and output.
Keep secrets out of skill metadata.

Skill discovery defaults to on, including for agent and scheduled
sessions. It works independently of chat recall. To disable automatic
skill suggestions, run `walnut config skill_discovery 0`. Set it to
`1` to enable it again. The `recall` setting controls past chats, saved
preferences and imported table metadata. The `auto_skills` setting
controls learning from repeated computations. These settings do not
restrict explicit SQL access.

| Try in chat | What you can inspect |
| --- | --- |
| `/skill batch` | Read several tables or files together |
| `/skill performance_audit` | Check team limits, focus reads and verify performance claims |
| `/skill luna` | Ask several questions about the same evidence |
| `/skill workspace` | Save preferences and schedule work |
| `/skill luna_report` | Inspect the SQL that counts routing and review decisions |

The model uses queries like these to discover skills:

```sql
SELECT skill, section FROM skills ORDER BY skill;
SELECT body FROM skills WHERE skill = 'research';
SELECT skill, section FROM skills WHERE body LIKE '%chart%';
```

You can add a skill yourself, or ask Walnut to save one:

```sh
walnut sql "INSERT INTO skills(skill, section, body) VALUES ('planning', 'Review saved procedures', 'Run SELECT skill, section FROM skills ORDER BY skill;')"
```

Facts about skills:

- Each section describes when to use the procedure.
- Walnut installs each starter skill one time per database. Your edits and
  deletions survive restarts.
- The model can update or delete a section. `walnut undo` reverses the change.
- Skills give instructions. They grant no permissions.

The model also saves knowledge during a turn. It creates its own tables,
views, and indexes as needed.

### Executable skills

A skill with one section named `sql`, `reads`, `lua`, `python`, `wasm`, `wat`,
or `wasi` is a program:

```sql
INSERT INTO skills VALUES
  ('inventory', 'sql', 'SELECT skill, count(*) FROM skills GROUP BY skill'),
  ('double', 'lua', 'return 21 * 2'),
  ('square', 'python', '12 ** 2');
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
walnut schedule 2027-01-15T09:00:00+01:00 "Summarize my open tasks"
walnut schedule 2027-01-11T09:00:00 --calendar weekly --zone Europe/Zagreb "Summarize open tasks"
walnut schedule 2027-01-15T09:00:00+01:00 --every 86400 "Check the inbox"
```

| Kind | How to write it | Behavior |
| --- | --- | --- |
| One time | Time with a UTC offset | Runs one time |
| Fixed interval | `--every SECONDS` | Merges missed runs into the latest one |
| Daily or weekly | `--calendar daily` or `weekly` with `--zone` | Keeps the local time |

At a clock change, a calendar schedule uses the first occurrence of a
repeated hour. It moves a missing hour forward by the offset change.

Manage schedules:

- `walnut schedule list` shows due times, errors, and team retry times.
- `walnut schedule retry ID` lets the next tick retry a failed team assignment.
  Automatic retries wait 30 seconds, then 120 seconds. After three failures,
  Walnut suspends the assignment. Its original due time stays in the database.
  Fix the cause before you request a retry.
- `walnut schedule cancel ID` stops a schedule and its unstarted jobs.

### Run due work

In chat, ask Walnut to schedule a task and review its request. You can also
queue work directly with these commands.

```text
/task Summarize the imported expenses.
/watch 3600 Count saved artifacts and report changes since the previous run.
/tasks
```

Start `walnut worker` in another terminal with the same database.
It checks due work and paused turns every ten seconds between batches.
The worker prints results. Chat shows a notice at the next prompt.
Use `/result JOB` to read an answer. Use `/cancel ID` with the schedule ID
to stop future runs. Each run uses model tokens. Repeated jobs get up to
2,000 characters from the previous completed result for comparison.

The worker has no local access by default. Running
`walnut --allow-local worker` grants **all newly started scheduled
jobs** read access to that folder. Each job runs independently of the chat.
Use a self-contained prompt and name any required skill or saved artifact.
Stop the worker with Ctrl+C. Schedules remain in SQLite.

For a single pass, run the following command.

```sh
walnut worker --once
```

`tick` runs due jobs, wakes paused turns, and sends queued webhooks. To run
it every minute on Linux, install the [systemd timer](../adapters/systemd/README.md).
Run `walnut resume` to recover unfinished turns by hand. It processes
other sessions if one is busy. It exits with 3 if any turn remains
paused or busy, or 1 on error. A live lease blocks a second owner.
On Linux, Walnut can recover early if it verifies the previous process
exited in the same boot and process namespace. Otherwise wait for expiry.

### Webhooks and secrets

Walnut queues webhook deliveries in the `outbox` table. It adds
a webhook row inside its transaction. Then `walnut deliver` or
`walnut worker --once` sends the row with an idempotency key. Delivery retries a
failed row up to five times.

To give a webhook a credential, store a secret and bind it to hosts:

```sh
printf '%s\n' "$TOKEN" | walnut secret SLACK_TOKEN hooks.slack.com
```

A payload refers to the secret as `{{secret:SLACK_TOKEN}}`. Walnut fills it
in only at delivery time, only for the bound hosts, and only over HTTPS.
Error messages hide secret values.

## Work with other Walnuts

Walnut can delegate work to other Walnuts in the same SQLite workspace.
Try this after the [spreadsheet example](#try-a-spreadsheet).

```text
Delegate two tasks. Count expenses and sum the amounts. Have a verifier check both results.
/tree
/results
/budget
```

The parent runs independent tasks concurrently and waits for their results.
The verifier starts when both tasks finish. Luna can suggest a division of
work, identify duplicate assignments, and flag conflicting results.

Use `walnut team --help` for the shell commands. For background work,
run `walnut worker` with the same database. Children share workspace
data. Each assignment inherits the approved local reads of the session
that queues it, at any depth. This includes work in the background. Set
`local` to `false` in the call to withhold them. Children receive
no command, edit, or delivery grant. A child can run SQL that has no undo
only when the process that starts its turn has `--allow-destructive` or `--yolo`.
A task from a model turn also needs that grant in the delegating turn.

Pass `wait: false` to queue work in the background:

```json
{"tasks": ["Read the report"], "wait": false}
```

The call returns the assignments at once. Save the task IDs. Call
`wait` later to join them. The operation `spawn` is removed.

Add `isolate: true` to a task to run that worker in a copy of the
workspace. Walnut checks the copy with `verify_sql` and merges its changes
into the workspace when the worker ends. See
[Isolate a worker](../knowledge/teams.md#isolate-a-worker).

A worker sees the team objective, a short list of sibling tasks and
recent evidence references. New direct messages arrive before the next
main model request. For a second opinion, Walnut can use `consult` to
send one question and selected evidence to a single tool-free model call.

Use `/evidence` for shared source excerpts, `/lessons` to inspect team
outcomes and `/drafts` for reusable read-only queries. The chat footer
includes the final response and the team's recorded consumption.
See the [isolated roadmap benchmark](../benchmark/README.md) to compare
solo and team runs on the same source snapshot.

See [Run a team of Walnuts](../knowledge/teams.md) for budgets, cancellation,
message delivery, event subscriptions, and sharing selected items between
two local databases. Each database owner must configure the link.

## Call Walnut from another agent

`walnut run` runs one turn without a terminal. It writes one line of
JavaScript Object Notation (JSON) to standard output.

```sh
walnut run --session review "Find the three largest expenses."
printf '%s\n' "Which are recurring?" | walnut run --session review -
walnut run --db ./scratch.db --text "What is 16 + 17?"
```

Repeat `--attach PATH` for each input file. Walnut reads only the named files
unless you grant wider access. It saves the files and starts the turn in
one transaction. If an attachment fails, Walnut saves none of them.
Files remain in the workspace after the task ends or a model call fails.
Use `--db` for a separate workspace. In chat, use `/attach PATH` before
asking your question. Each chat attachment takes effect immediately.

For a child process, omit `--session` or give each child a distinct name.
A fresh session separates conversation history. It still shares workspace
data. Use built-in delegation for shared budgets and task tracking.

A typical response:

```json
{"status":"ok","session":"review","turn":2,"answer":"33","artifacts":[],"error":null}
```

- Each artifact has an `id`, `name`, and `format`. The list includes files
  saved by the parent and by successful children in this turn's team.
  It excludes input attachments. `usage.artifacts` counts the returned files.
- `--text` prints only the answer and sends errors to standard error.
- Give the prompt as one quoted argument. Use `-` or omit it to read
  standard input. A prompt argument takes precedence over standard input.
- Without `--session`, each call starts a new conversation and returns its
  ID. Pass that ID to continue.
- `--resume` recovers an unfinished turn without a new message. It keeps the
  explicit grants for SQL changes that have no undo and for delivery.
  Automatic approval expires.
  To renew a previous read grant, add `--allow-local` in the same folder.
- `walnut log agent-review` shows the journal for `--session review`.
- `--non-interactive` and `--json` at the top level are aliases for `run`.

Agent sessions never replace your own conversation. All sessions share the
workspace data, so sessions are **not a security boundary**. Use `--db PATH`
to give a caller a separate workspace. Agent mode leaves webhooks queued
for `walnut deliver` or `walnut worker --once`.

## How it works

1. Walnut records your request in SQLite and finds relevant context.
2. Luna suggests effort, relevant context, and whether to delegate.
3. The main model uses `exec` to query data, run skills, or ask Luna for advice.
4. Walnut checks permissions and records tool results in the journal.
5. For eligible drafts, Luna checks for unsupported claims and unfinished work.
   The main model can revise its answer once.

### The `exec` tool

The model uses one tool, `exec`. It writes SQL for database work,
embedded Lua for fast SQL/JSON/text/SVG compute, Python when it needs Python
stdlib/wheels or `request(...)` host calls, and WebAssembly for small modules.
Set `language` to `sql`, `reads`, `lua`, `python`, `wat`, `wasm`, `wasi`, or
`skill`. Return a JSON-compatible value from Lua (or call `print()`), or end a
Python script with a JSON-compatible expression such as `sum(range(10))`.
The result holds the printed text and then the value of that expression.
Walnut cuts a result longer than `max_chars`. A note at the end gives the
full count.

For a recurring task, save the procedure as a SQLite skill. For a one-time
calculation, group and filter rows in SQL. Use a single Python script when
later operations depend on earlier results. Return the facts and source
identifiers that the model needs to check the answer.

Completed turns send only the user request and final answer in subsequent
model history. Active turns keep recorded tool outputs until compaction.
The full journal stays in `_log`. Output limits still apply when Walnut
records a tool result.

#### Inspect a turn and recover evidence

Use `/history` to find the turn number. Run `/show 42` in the same chat.
The workspace owner can run `walnut show 42` across sessions. Both commands
work after an interruption. They show call types, result IDs, sizes and
model usage. They omit prompts, arguments and output text. An error
label means that the recorded output starts with `error:`.

The model can run two editable skills with `language` set to `skill`.

- `context_index` lists the 30 largest active results in this turn.
  It estimates one token per four output characters. It excludes
  instructions, summaries and other messages.
- `recover_result 57` reads up to 2,000 stored characters from result 57
  in this session. A result ID differs from a turn number. Use the
  journal to read another range. Never repeat a write to recover output.

In ordinary `reads` queries, Walnut binds `:turn` to the active turn ID.
A read skill can also bind its integer argument to `:value`. These skills
filter journal rows. Sessions still share a workspace and direct SQL
access to `_log`.

The default `walnut config context_mode 0` keeps automatic compaction.
Mode `1` adds up to 12 recent result IDs to each new summary. Mode `2`
also lets the model request compaction once per turn with the final
Python expression `request("compact", {})`. Both modes retain the
automatic limit. See the [experiment](../notes/advent-of-harnesses.md)
before enabling either mode.

#### Lua in the sandbox

Walnut embeds stripped PUC-Rio Lua 5.4.7 (`base`, `table`, `string`, `math`,
`utf8`, `pcall`/`xpcall`; no `os`, `io`, `package`, `debug`, or `coroutine`)
inside a WebAssembly reactor module with no external download or daemon.
For fast SQL, JSON, text, and SVG compute, Walnut defaults to `lua`.

Lua scripts can access the workspace through `walnut.sql_query(sql, params)`,
`walnut.sql_exec(sql)`, `walnut.fs_read(path)`, `walnut.fs_write(path, text)`,
`walnut.clock_now()`, `walnut.rand_u64()`, `walnut.json_encode(val)`,
`walnut.json_decode(text)`, and `walnut.effect(req)`. Every effect is logged in
`_wasm_effects` for deterministic `walnut wasm replay`.

Lua scripts can also call the tools of the attached MCP servers:

- `walnut.mcp(server, tool, arguments)` calls a tool.
- `walnut.mcp_read(server, uri)` reads a resource.
- `walnut.host(operation, arguments)` runs a host tool. It needs
  `--allow-local`.

`walnut.mcp` and `walnut.mcp_read` return the raw result as a table. It has
`content`, `isError`, and `structuredContent` when the server sends it. A
failed call stops the script. Use `pcall` to catch the error. Return only
the fields that you need, because Walnut cuts a long result. The Python
functions `mcp()` and `mcp_read()` do the same.

#### Python in the sandbox

When a task needs several lookups, Walnut asks the model to gather and
filter evidence in one Python program when practical. For example, a
program can read several files and return only the matching lines with
their paths. The model reviews the evidence and can request more. For
simple totals and counts, Walnut recommends a direct SQL query.

Python runs on CPython 3.15 inside a WebAssembly sandbox. Walnut downloads
the interpreter on first use and stores it in `~/.cache/walnut/cpython-wasi`.
Walnut compares the SHA-256 hash of the download with the hash of the
release and refuses a different file. If the download fails, Walnut
reports `invalid Zip archive`. In that case, download
`python-3.15.2-wasi_sdk-33.zip` from the
[release page](https://github.com/brettcannon/cpython-wasi-build/releases/tag/v3.15.2).
Then install the file with this command:

```sh
walnut wasm install-cpython --path PATH \
  --sha256 b8a63559c56760bbdc310dedb74fd69d10bcbafae26b705bea0ad353ad256888
```

`--sha256` also checks a file from `--url`. Without `--sha256`, Walnut
checks only the default download.

The interpreter has no direct access to your files or to the network. It
reads and writes `/workspace`, a file store inside the workspace database.
See [/workspace files](#workspace-files).

The module `sqlite3` gives a script the workspace. `sqlite3.connect()`
opens it. For example, run this script with the Python language.

```python
import sqlite3

db = sqlite3.connect()
db.execute("INSERT INTO notes(body) VALUES (?)", ("draft",))
print(db.execute("SELECT count(*) FROM notes").fetchone()[0])
```

- `execute(sql, params)` runs one statement with `?` parameters. A read
  returns typed values: integers, real numbers, text, bytes or `NULL`.
- `executemany(sql, rows)` runs one statement for up to 100,000 rows.
- `executescript(sql)` runs several statements in one transaction. An
  error rolls back the whole script.
- Each statement commits when it runs. A later error does not undo it, and
  `rollback()` raises an error.
- A statement returns at most 100,000 rows and 8 MiB. A script moves at
  most 32 MiB of SQL data. These ceilings replace the limits `max_rows`
  and `max_chars` for reads into Python.
- Each statement uses the current permissions. A statement that a
  permission denies raises `OperationalError`.

The module is a package of pure Python over the runtime of Walnut. It
does not open `:memory:` or another database file. `detect_types` is not
available.

A script can also call the runtime with the functions below. Each call
uses the current permissions.

| Function | It does |
| --- | --- |
| `host("sql", {"code": query})` or `walnut.sql(query)` | Run SQL that can change data |
| `host("reads", {"code": query})` or `walnut.reads(query)` | Run read-only SQL |
| `walnut.query(sql, params)` | Run one read-only `SELECT` with parameters. It returns typed rows |
| `walnut.luna(question, text)` | Ask Luna. See [Luna decisions](#luna-decisions) |
| `walnut.outbox(payload)` | Queue a webhook. It needs `--allow-delivery` |
| `mcp(server, tool, arguments)` or `mcp_read(server, uri)` | Call a tool of an attached MCP server, or read one of its resources. See [Lua in the sandbox](#lua-in-the-sandbox) |
| `walnut.clock_now()` | Read the clock |
| `walnut.rand_u64()` | Get a random number |

The SQL functions return text. Text that starts with `error:` is a failed
query. A call that a permission denies raises `RuntimeError`.

`walnut.query` returns complete rows. It does not cut a result at
`max_rows` or `max_chars`. Each row is a dictionary. An integer stays an
integer, text stays text, and a blob comes back as `bytes`. Pass the
parameters as a list, a tuple, or a dictionary for `:name` parameters.

```python
walnut.query("SELECT name, price FROM items WHERE price > ?", [10])
walnut.query("SELECT name FROM items WHERE name LIKE :pattern", {"pattern": "wal%"})
```

A failed query raises `walnut.QueryError`, a subclass of `RuntimeError`.
The script can catch it and continue. A result larger than
`query_max_bytes` fails as one unit. Walnut does not return a part of it,
because a part can give a plausible but incorrect total.

Facts about a script:

- A script can have up to 32,000 characters and 30 seconds.
- A script can make up to 64 calls to the runtime. Each call is an effect.
  A statement through `sqlite3` is also an effect. A script can run up to
  4,096 statements.
- Each SQL change commits at once. A later error does not undo it.
- The results of all `walnut.query` calls in one script can add up to
  `query_max_bytes` bytes in the journal. When the limit stops a script,
  write the rows to `/workspace` and continue in a new script.
- Files that the script writes in `/workspace` are saved when the script
  ends without an error. An error discards them.
- The final expression must be JSON-compatible. If it is `None`, the result
  is the printed text.
- A script that made no call to the runtime can end with
  `request(operation, arguments)`. Walnut checks permissions and runs the
  operation after the script exits. Read the result in the next model step.
  A script that is only a literal `request(...)` runs without Python.

`walnut wasm daemon start` keeps Python workers warm in a background
process, so that a script starts faster. The daemon stops after 120
seconds without work. Set `cpython_daemon` to `1` to start it on first use.
The daemon opens the workspace of the command that starts it.

#### WebAssembly modules

Set `language` to `wat` for a module in the text format of WebAssembly.
`wasm` and `wasi` accept the same text. Each of the three also accepts
`@NAME` for a module that is saved in the workspace. A module exports
`run`. Its return value is the result of the call.

```wat
(module
  (func (export "run") (result i64)
    (i64.const 7)))
```

A module sees `/workspace` as its only folder. To call the runtime, it
imports `effect` from the module `walnut` and passes a JSON request.

| Request `kind` | Arguments | It does |
| --- | --- | --- |
| `sql_read`, `sql_exec` | `query` | Run SQL |
| `sql_query` | `query`, `params` | Run one read-only `SELECT`. The response is JSON with typed rows |
| `fs_read`, `fs_write`, `fs_list`, `fs_delete` | `path`, `content` | Read, write, list, and delete files of `/workspace` |
| `outbox_emit` | `payload` | Queue a webhook. It needs `--allow-delivery` |
| `clock_now`, `rand_u64` | none | Read the clock. Get a random number |

The next module reads the clock. Save it as `clock.wat`:

```wat
(module
  (import "walnut" "effect" (func $effect (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"kind\":\"clock_now\"}")
  (func (export "run") (result i64)
    (drop (call $effect (i32.const 1024) (i32.const 20) (i32.const 4096) (i32.const 1024)))
    (i64.const 7)))
```

`effect` takes the address and the length of the request, then the address
and the size of a buffer for the response. It returns the length of the
response. A module can use 50,000,000 fuel units, 32 MiB of memory, 30
seconds, and 64 effects. Files that the module writes are saved when it
ends without a trap.

Use `reads` for several read-only SQL statements. Each result gets a
number. The batch shares the output and time limits. It rejects writes
in each turn, also with `--allow-destructive`. For example, use
`SELECT count(*) FROM skills; SELECT count(*) FROM walnut_memory;`.

Python can return a list of up to eight independent file or artifact reads.
Each uses the same permissions as a single read. The results share the
output limit. See `/skill batch`. The list can also hold other values,
such as a date that the script computes. Walnut keeps each value in its
place.

For `read_local`, supply a relative `path`. The optional `offset` starts
at zero. A positive `limit` sets the maximum page size. Files use bytes
(up to 6,000) and folders use entries (up to 100). Follow the returned
byte offset to continue a file without splitting a character.

For `search_local`, supply either a literal `query` or a regular expression
in `pattern`. Both ignore case by default. For example, `"plan|region"`
matches either word as a substring with `pattern`. With `query`, it
matches the literal text including the vertical bar. For a file, set
`context` to 0 through 5 lines. Folder searches require zero context.
A folder search with no match lists up to eight files that it searched.

```python
[
  request("read_local", {"path": "examples/meeting-notes.txt"}),
  request("read_local", {"path": "examples/travel-policy.md"})
]
```

In `sql` mode, the model can send several statements in one call.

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

### /workspace files

`/workspace` is a file store inside the workspace database. Walnut saves
each file in the tables `fs_entries` and `fs_blobs`, with a SHA-256 digest
of its content. Scripts in the sandbox read and write this store. They
cannot open your local files.

- `walnut import PATH` also saves a copy of each imported file as
  `/workspace/NAME`.
- A [file block or a table](#paste-a-file) in your message adds a file
  under a name that is free.
- Python scripts and WebAssembly modules read and write `/workspace`.
- The model can use the operations `fs_list`, `fs_read`, `fs_write`, and
  `fs_delete`.
- `walnut undo TURN` reverses the changes of `/workspace` that the turn
  made. `walnut fs write`, `walnut fs rm`, and `walnut fs import` record
  their changes under a turn of their own. `walnut undo` reverses them.

Use `walnut fs usage` to check live, undo, and reclaimable content in bytes.
Use `walnut fs gc` to reclaim unreferenced content. Undo records can retain
old file contents. SQLite can reuse the space without shrinking the file.

Manage the store from the shell:

```sh
walnut fs ls [PATH]
walnut fs cat /travel-policy.md
walnut fs write /notes/plan.txt "First step"
walnut fs rm /notes/plan.txt
walnut fs import examples /examples
walnut fs export /examples copies/example
```

`fs write` reads standard input when the text is `-` or when you give no
text. `fs rm -r PATH` removes a folder. In chat, type `/fs` to list the
files and `/fs PATH` to read one file.

To add packages of pure Python for the scripts, run
`walnut wasm install-pkg FILE...`. The files go to `/workspace/.pylib`.
Walnut rejects a package with a native extension.

### Try a change in a copy

`branch_race` runs each candidate in an isolated copy of the tables and of
`/workspace`. Walnut calls each copy a branch. It then runs the
`verify_sql` of the candidate on that copy. Walnut commits the first
candidate in the list that passes. It discards the other copies. If no
candidate passes, Walnut commits nothing and reports each failure.

```python
request("branch_race", {"candidates": [
  {"label": "by-category", "language": "sql",
   "code": "CREATE TABLE totals AS SELECT category, count(*) AS n FROM expenses GROUP BY category",
   "verify_sql": "SELECT count(*) > 0 FROM totals"},
  {"label": "by-project", "language": "sql",
   "code": "CREATE TABLE totals AS SELECT project, count(*) AS n FROM expenses GROUP BY project",
   "verify_sql": "SELECT count(*) > 0 FROM totals"}
]})
```

- A candidate has a `label`, a `language`, `code`, and a `verify_sql`. The
  language can be `sql`, `reads`, `lua`, `python`, `wat`, `wasm`, or `wasi`.
- `verify_sql` is a read-only query. It must return one row with one
  nonzero numeric value. Use `SELECT EXISTS(...)` to check for a row.
- Walnut merges row, file, and index changes against the saved copy.
  Conflicting changes to the same row or file stop the merge.
  Branches cannot merge changes to views or triggers.
- A candidate can read local files. It cannot edit them or run commands,
  because Walnut cannot discard those changes with the branch.
- The workspace can have up to 128 MiB.
- The result names the committed branch and the outcome of each candidate.
  `walnut undo TURN` reverses the commit.
- From the shell, run `walnut wasm branch race FILE`. The file holds the
  JSON list of candidates. Walnut records these changes under turn `0`.
  `walnut undo 0` reverses them.
- `/wasm branches` lists the branches with their state.
- The `speculate` skill describes this procedure for the model.

### Compiled skills

After Walnut verifies a skill, it tries to compile the code of the skill to
WebAssembly. The code must be `wat`, or Python of one of these forms: one
aggregate over the rows of a read-only query, or an arithmetic expression.
Walnut compares the output of the module with the saved output on each
training example and each holdout example. It saves the module in
`_wasm_artifacts` only when all outputs are equal. Later calls run the
module without Python. If the module fails, Walnut runs the saved code.

- Walnut uses the module only while the schema digest and the saved code
  stay the same.
- `walnut wasm list` shows the saved modules.
- `walnut wasm compile SKILL` compiles the code of a skill and saves the
  module. Walnut uses the module only for a skill that passed verification.
- Set `wasm_rustc` to `1` to also compile Rust code. This needs `rustc`
  with the target `wasm32-unknown-unknown`. A model request needs command
  approval or `--yolo`. Folder read permission alone is insufficient.
  The host compiler can read local files. Walnut stops it after 30 seconds.
- The model can write a module for a verified skill with
  `request("wasm_compile", {"skill": NAME, "language": "wat", "code": "..."})`.
  Walnut compares it with the saved output on every example before it
  saves the module.
- `/wasm` in chat lists the modules and the runs that failed.

### The effect journal

Each Python script and each WebAssembly module saves its effects in
`_wasm_effects`. Walnut commits each effect with its row in that table.
`walnut wasm replay TURN CALL_ID` runs the call again without a network and
compares the output with the saved output. This example uses `clock.wat`
from the previous section in a new workspace. Use the numbers that the
first command prints.

```sh
walnut wasm exec wat clock.wat
walnut wasm replay 2 cli-2
```

```text
turn=2 call_id=cli-2
7
replayed: 7
recorded: 7
```

- `walnut wasm exec LANG CODE_OR_FILE` runs one call from the shell. `LANG`
  is `lua`, `wat`, `wasm`, `wasi`, or `python`. The call has all grants. Walnut
  prints the turn and the call ID, then the output.
- In chat, `/wasm effects [TURN]` shows the turn and the call ID of each
  effect.
- `walnut wasm load NAME FILE [ABI]` saves a module.
  `walnut wasm run NAME FUNC [INPUT]` calls a saved module, or a module
  file, without effects.
- In SQL, `wasm_wat(TEXT)`, `wasm_eval(MODULE, FUNC, INPUT)`, and
  `wasm_call(NAME, FUNC, INPUT)` run a module without effects inside a
  query.

```sql
SELECT wasm_eval(wasm_wat('(module (func (export "sq") (param i64) (result i64)
  local.get 0 local.get 0 i64.mul))'), 'sq', '42');
```

### Permissions

The runtime enforces permissions. The model can read its
own tables and some harness tables, such as `_log`, `_usage`,
`_decisions`, `_wasm_artifacts`, and `_wasm_branches`. It cannot read
`_wasm_effects` or `_secrets`. It cannot attach databases, open
transactions, or create temporary objects. It can only add rows to
`outbox`. SQL changes that have no undo and webhook delivery need the
flags in [Give extra permissions](#give-extra-permissions).

### Recovery

Walnut commits each SQLite effect and its journal result together. Network
calls happen outside write transactions. If a turn stops,
`walnut resume`, `/resume`, or `walnut run --resume` continues from the
last committed step.

### Luna decisions

Ask Walnut to “Use Luna to check whether the evidence supports this
answer and decide what to do next.” The main model can send up to 400
named questions about one input in one Python request. Each question
returns a probability, a choice, a score, or a refusal. See `/skill luna`.

```python
request("luna", {
  "text": "The invoice lists 4 EUR and 6 EUR. The draft says 10 EUR.",
  "questions": {
    "supported": "Does the evidence support the draft?",
    "action": {"question": "What remains?", "options": ["finish","correct","gather evidence"]},
    "quality": {"question": "How accurate is the draft?", "levels": [
      {"label": "incorrect", "description": "The total is wrong."},
      {"label": "correct", "description": "The total matches the invoice."}
    ]}
  }
})
```

Give 2 to 10 levels in ascending order. The score is the weighted mean
of the level indices, starting at zero. Choices and scores include
`confidence` and `probabilities`. A refused question returns
`{"type":"refusal"}`. Walnut still uses the other answers. If the result
exceeds `max_chars`, use the returned turn and call ID to read `_decisions`.

These single-question and batch forms also work.

```python
request("decide", {"text": "Due today", "question": "Is this urgent?"})
request("choose", {"text": "Train", "options": ["air","land"]})
request("decide_batch", {"query": "SELECT id, body FROM mail LIMIT 50", "question": "Is this urgent?"})
```

Read the answers with SQL:

```sql
SELECT item, answer FROM _decisions WHERE turn = 2 AND call_id = 'example';
```

- A batch accepts up to 100 unique integer or text IDs. Each row has one
  text value of up to 50,000 characters. Give `options` for choices.
- Walnut runs up to 12 Luna calls at the same time. Change this with
  `walnut config luna_workers 4` (1 to 32).
- Identical inputs share one request. A matching model, question, options,
  and text reuse the latest saved answer across sessions. Use `fresh=true`
  for a new judgment. The order of named questions does not affect reuse.
- Keep shared input identical across requests with different questions.
  [Decisions prompt caching](https://developers.openai.com/api/docs/guides/decisions#reuse-shared-input-with-prompt-caching)
  starts at 1,024 shared tokens. Check `_usage.cached` for reads and
  `cache_write_tokens` in the decision journal entry for writes.
  For model calls, check `_usage.cache_write_tokens`. A null value means
  that Walnut has no write count for that call.
- Walnut saves the inputs before it calls Luna. It commits each answer with
  its journal entry. Recovery skips completed rows. An interrupted group
  can repeat requests that it did not commit.
- Inputs and answers stay in the database as readable data. Send only data
  that is suitable for the model provider.

Walnut combines effort selection and applicable questions about memory,
skills, spreadsheet schemas and compaction in one routing request.
With routing off, Walnut uses fixed effort and unfiltered candidates.
A routing failure also uses this fallback.

Luna reviews drafts after team results, after at least two tool results,
or at medium or high effort. It receives an excerpt of the request and
the results of the turn. Each result is cut at 4,000 characters. Walnut
adds the newest results first and stops at 19,000 characters in all.
For drafts longer than 6,000 characters, Luna sees the first and last
3,000 characters. The cache uses a digest of the entire draft so a
change in the omitted text also triggers a separate review. Luna answers
two questions. A choice of `contradicted` with a probability of at least
0.7 shows a conflict with the evidence. A probability of at least 0.8 on
the second question shows that a requested deliverable is absent. Either
result asks the main model for a JSON array of changes. Each item has the
keys `find` and `replace`. `find` is an exact copy of one passage of the
draft. Walnut applies the list when each passage occurs one time in the
draft. Then Luna checks the new draft. A second flag asks the model for a
complete second draft. Walnut also asks for a complete second draft when
it cannot apply the list, for example when a passage occurs zero times or
more than one time. This advice cannot grant permissions or prove an
answer correct. An unavailable review leaves the draft unchanged.

Use `walnut config luna_review 0` to disable automatic draft review.
Use `1` to enable it. Direct Luna requests remain available independently.
Run the `luna_report` skill to count saved routing and review decisions.
Use `walnut usage` to inspect calls by type. Look for `luna:route`,
`luna:review`, and `luna:questions` for direct multi-question requests.

To try fixed effort, set `route` to `0` and `effort` to `low`. Restore
`route` to `1` to use Luna routing again. These settings persist in the
workspace. Disabling routing still allows draft review and direct Luna calls.

### Context and caching

Walnut reads new journal rows as a turn progresses. It rebuilds the
conversation from SQLite after a restart. Each request starts with the
instructions, then the time and the permissions of the turn, then the
steps of the turn. The live clock is the last message. The provider can
reuse the start of each request. Walnut sends the instructions as the
first message of the request, not in the `instructions` field. In our
measurements the provider did not read that field from the cache.
`walnut usage` shows cached and uncached input tokens and the cache
percentage. Times add up across calls, including concurrent calls.

By default Walnut uses the available context for each model request.
If the provider reports a context overflow, Walnut summarizes history and
retries. If the summary request also overflows, Walnut uses progressively
shorter excerpts from the start and end. The middle can be omitted from
the summary. A request that still cannot fit returns an error.

Set `context_window` to a known model capacity to compact at 90% of it.
A positive `compact_at` overrides that threshold. At 80% of a configured
threshold, Luna can recommend an early summary at a turn
boundary and select details to retain. The full threshold still applies
during long tasks. When Walnut compacts, it summarizes completed steps and
keeps the current request. A long turn can compact more than one time. The
full journal stays in `_log`. A new summary changes the prompt prefix.

## Reference

### Commands

| Command | Action |
| --- | --- |
| `walnut [prompt]` | Open a chat or ask once |
| `walnut --new [prompt]` | Start a new conversation |
| `walnut -c [prompt]` | Continue the latest conversation |
| `walnut run [prompt]` | Run one task for a person, a script, or another agent |
| `walnut sessions` | Browse recent conversations |
| `walnut log [session]` | Read a transcript |
| `walnut import PATH` | Save a file and load spreadsheet tables |
| `walnut artifacts [ID]` | List outputs or inspect their sources |
| `walnut export ID PATH` | Write a saved output |
| `walnut sql STATEMENT` | Run SQL as the owner outside the sandbox |
| `walnut [--db PATH] info` | Inspect a workspace without upgrading it |
| `walnut --version` | Print the version of Walnut |
| `walnut --fresh` | Back up and start from defaults |
| `walnut backup [PATH]` | Save a consistent SQLite snapshot |
| `walnut backups` | List managed snapshots |
| `walnut restore ID_OR_PATH` | Back up and restore a snapshot |
| `walnut undo [turn]` | Reverse the tracked changes of a turn in tables, in `/workspace`, and in edited local files |
| `walnut fs ls`, `cat`, `write`, `rm`, `import`, `export` | Manage the files of `/workspace` |
| `walnut wasm SUBCOMMAND` | Install CPython, run modules, replay effects, and compare candidates |
| `walnut usage [session]` | Inspect tokens, cache hits, and time |
| `walnut config [key [value]]` | Read or change settings |
| `walnut mcp --help` | Register Model Context Protocol (MCP) servers and call their tools |
| `walnut provider --help` | Register model providers with the OpenAI Responses API |
| `walnut schedule WHEN PROMPT` | Schedule work |
| `walnut schedule list` | List upcoming work |
| `walnut schedule cancel ID` | Cancel a schedule and its unstarted jobs |
| `walnut team --help` | Show agent, task, messaging and peer commands |
| `walnut worker` | Check peers, scheduled jobs, delegated work and due wakeups |
| `walnut worker --once` | Run due jobs and send queued webhooks |
| `walnut resume` | Recover open turns and send queued webhooks |
| `walnut secret NAME HOSTS` | Read a secret from standard input for comma-separated hosts |
| `walnut deliver` | Send queued webhooks |

Existing scripts can still use `schedules`, `cancel-schedule ID`, and `tick`.

### Settings

Run `walnut config` to see the current values. Run
`walnut config KEY VALUE` to change one. An unknown key stops the command
with the list of settings.

| Key | Default | Meaning |
| --- | --- | --- |
| `model` | `gpt-6.2-sol` | Main model |
| `luna` | `gpt-6-luna` | Decision model |
| `search_model` | empty | Model for web search, or `mcp:SERVER` for an MCP server with a search tool. Empty uses the main model |
| `route` | `1` | Ask Luna to select effort and relevant context |
| `direct` | `1` | Verified skill without the main model: `0` off, `1` record only, `2` answer |
| `luna_review` | `1` | Check substantive drafts and ask for changes up to two times |
| `effort_mode` | `auto` | Use routing settings or select `fixed` to override Luna for main replies |
| `effort` | `medium` | Reasoning effort when `route` is `0` or `effort_mode` is `fixed` |
| `recall` | `1` | Include relevant prior chats and preferences |
| `skill_discovery` | `1` | Include the names of skills that match the request |
| `auto_skills` | `1` | Use `0` to stop learning, `1` for both learners, or `2` for model proposals only |
| `luna_workers` | `12` | Concurrent Luna calls (1 to 32) |
| `context_window` | `0` | Model capacity in tokens. Zero uses provider overflow signals |
| `compact_at` | `0` | Optional explicit threshold in tokens |
| `max_rows` | `50` | Rows returned to the model for each result |
| `max_chars` | `8000` | Characters returned to the model for each result. A longer result is cut and ends with a note |
| `sql_timeout` | `10` | Seconds for each SQL batch |
| `lease` | `120` | Seconds that a worker holds a session |
| `team_workers` | `4` | Concurrent tasks per process |
| `team_max_agents` | `5` | Assignments per budget, including verifiers |
| `team_max_depth` | `2` | Maximum delegation depth |
| `team_max_tokens` | `0` | Shared child token limit. Zero disables it |
| `team_cents_per_million` | `0` | Estimated price per million child tokens. Zero disables estimates |
| `team_max_cents` | `0` | Optional estimated cost limit. Requires a price |
| `team_deadline_seconds` | `0` | Seconds from queue creation. Zero disables the deadline |
| `team_isolate` | `0` | Set to `1` to run each worker in a copy of the workspace |
| `webhook_private` | `0` | Set to `1` to send webhooks to private addresses |
| `cpython_fuel` | `5000000000` | Fuel units for each Python script. Minimum is 100000 |
| `cpython_memory` | `134217728` | Memory for each Python script in bytes, from 16 MiB to 256 MiB |
| `query_max_bytes` | `33554432` | Memory for the result of one `walnut.query` call in a Python script, from 64 KiB to 1 GiB. The same value is the limit for all such results of one script in the journal. Raise it together with `cpython_memory` |
| `cpython_auto_install` | `1` | Download CPython when a script runs for the first time |
| `cpython_daemon` | `0` | Set to `1` to keep Python workers warm in a daemon |
| `cpython_wasm_dir` | empty | Folder that holds `python.wasm` and `lib/` |
| `wasm_rustc` | `0` | Set to `1` to also compile Rust skills to WebAssembly |
| `command_timeout` | `120` | Seconds for each local command without its own limit, from 1 to 1800 |
| `mcp_timeout` | `60` | Seconds for each MCP server connection and call |
| `mcp_spill_bytes` | `16777216` | Largest MCP result that `request("mcp_call")` saves under `/workspace/mcp/` |
| `mcp_pool` | `0` | Set to `1` to reuse stdio MCP server processes within a session (60 s idle TTL) |

### Model providers

Walnut can use each provider that has the OpenAI Responses API. Walnut does
not support the Chat Completions API.

Type `/providers` in a chat to do the setup in a menu:

1. Select **Add a provider…**, then a provider.
2. Paste the API key two times. The terminal does not show it. Walnut
   checks the key with the list of models before it saves the key.
3. Select a role, a provider, and a model. The roles are the main model,
   decisions, web search, and workers.

A chat opens this menu when the main model has no key. Walnut tests a
decision model with one small request. The workspace keeps each setting.
It also keeps each key as plain text, and so do its backups. Only your
user can read a new workspace file, or a file in which you save a key.

You can also use commands. This example adds Z.ai:

```sh
printf '%s\n' "$ZAI_API_KEY" | walnut secret zai_key api.z.ai
walnut provider add zai --url https://api.z.ai/api/v1 --secret zai_key
walnut config model zai/glm-5.4
```

Omit `--secret` for a local server without a key. The prefix `zai/` selects
the provider. It also works in `luna`, `search_model`, `team_model`,
`team_models` and the model of a delegated task. A model without a registered prefix uses
`OPENAI_API_KEY` and `OPENAI_BASE_URL`.

You can use a different provider for each setting. This example keeps the
decisions and the web search on OpenAI, with `OPENAI_API_KEY`:

```sh
walnut config model zai/glm-5.4
walnut config luna gpt-6-luna
walnut config search_model gpt-6.2-sol
```

Luna needs a `/decisions` endpoint. If no provider has one, set `route`,
`direct` and `luna_review` to `0`. Web search needs a provider with the
`web_search` tool, or an MCP server with a search tool. In `/providers`,
select **Web search**, then **Z.ai Coding Plan search**, to use the search
of that plan with the saved key. For a different server, add it with
`walnut mcp add`, then select the server in the same menu. You can also run
`walnut config search_model mcp:SERVER`. The selection attaches the server
to this chat and to each new chat. The model then calls the search tool of
the server in Lua. The Z.ai option saves a skill with the name `zai-search`
that shows the call. Its example sets the region `us`, which is each region
outside China. Your selection permits
Walnut to send each search query to that server. Check that the terms of your plan
permit Walnut.

A server that needs a key reads the key from a secret. The scope `mcp:NAME`
binds the secret to the server `NAME`. This example adds the Parallel Search
server:

```sh
printf '%s\n' "$PARALLEL_API_KEY" | walnut secret parallel_key mcp:parallel
walnut mcp add parallel --url https://mcp.parallel.ai/mcp \
  --header 'Authorization=Bearer {{secret:parallel_key}}' --policy reads --auto
```

Omit `--header` for a server that needs no key. The tools of a server can
depend on the key, so run `walnut mcp tools SERVER` to see the list. The
policy `reads` permits each tool that the server marks as read-only. A tool
that costs money can be read-only.

### Environment variables

| Variable | Meaning |
| --- | --- |
| `OPENAI_API_KEY` | Key for each model without a provider prefix |
| `OPENAI_BASE_URL` | Optional. Base address of the model API. Default is `https://api.openai.com/v1` |
| `WALNUT_DB` | Database path. Default is `~/.walnut.db` |
| `NO_COLOR` | Set to `1` to disable color |
| `SSL_CERT_FILE` | Optional path to trusted certificates in PEM format. This replaces the built-in roots for model calls, webhooks, and source downloads. |
| `WALNUT_CPYTHON_WASM` | Optional. A `python.wasm` file or a folder with `python.wasm` and `lib/`. It replaces the setting `cpython_wasm_dir` |
| `WALNUT_CPYTHON_DAEMON` | `1` starts the daemon on first use. `0` disables it. Both replace the setting `cpython_daemon` |
| `WALNUT_CPYTHON_DAEMON_IDLE` | Seconds without work before the daemon stops. Default is 120. Range is 5 to 86400 |
| `WALNUT_CPYTHON_SOCK` | Optional path of the socket of the daemon |

### Exit codes for `walnut run`

| Code | Meaning |
| --- | --- |
| 0 | Turn finished |
| 1 | Runtime error |
| 2 | Invalid input, or no open turn to resume |
| 3 | Turn paused until its scheduled wake time |
| 4 | Session busy or unfinished |
| 130 | Interrupted. The reply names the session for `--resume`. The turn stays open |

## Learn more

- [Walnut in two pictures](../knowledge/architecture.md)
- [HTML spec](../walnut-spec.html): the database and the run loop
- [Knowledge index](../knowledge/index.md): decisions, intent, and records
- [WebAssembly runtime](../notes/wasm-runtime.md): the Python sandbox, effects, branches, and measurements
- [Implementation learnings](../learnings.md)
- [Systemd adapter](../adapters/systemd/README.md)

## License

Walnut uses the [MIT License](../LICENSE).
