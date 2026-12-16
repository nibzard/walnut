# Guide checks for 0.3.0

Research date: 2026-12-15. The checks support the statements that changed
in the [HTML guide](../docs/index.html) for 0.3.0. They first ran on the
build of `b925434` that was installed at the time. It writes schema
version 14. The release steps repeated them on the binary from the
archive before the tag. See [Checks on the archive](#checks-on-the-archive).

## Method

Seven temporary scripts held 230 checks. They are not in the repository.
Each script takes the path of the binary as its first argument, so one
script runs on each build. To repeat them, write a script with these
parts:

- A loopback HTTP server for the model. It answers the decisions route
  and the responses route of the provider. A plan gives each reply: a
  final text, or one `exec` call with a language and code. For a slow
  reply, the server takes the reply from the plan, then waits.
- A private home folder, a private temporary folder, and a new workspace
  file for each script. The scripts copy the example files of the
  repository into each working folder.
- A server for the Model Context Protocol (MCP) in pure Python on
  loopback, for the calls of the model.
- A pseudo-terminal with 40 lines and 100 columns for the four scripts
  that drive a conversation. Read the output until a pattern appears and
  the output is quiet. Answer a pending question before you type a
  command.
- A real signal for Ctrl+C and for a crash. The child runs in a new
  session, so byte `0x03` on the terminal sends it no signal. Send
  `SIGINT` and `SIGKILL` to the child process. Else the turn runs to its
  end, and the test shows nothing.

No Walnut executable opened the local workspace. The scripts used
invented inputs. The provider reported scripted usage, so the checks
show no cost, latency, or quality of a live model.

| Script | Checks | Chapters of the guide |
| --- | ---: | --- |
| 1 | 64 | Where your data lives, spreadsheets, saved files, files for scripts, undo and backup, model and effort, schedules, webhooks, teams, sessions |
| 2 | 43 | `walnut run`, its options and exit codes, permissions, webhooks |
| 3 | 37 | Connect tool servers with MCP |
| 4 | 22 | A conversation: start, commands, an answer, the first read of a local file |
| 5 | 14 | A conversation: attach an MCP server and approve a call |
| 6 | 25 | An interrupt, a crash, the lease, `/resume`, and local files in a resumed turn |
| 7 | 25 | The question for a command and for a file edit, `r`, Enter, and `--review` |

## Verified findings

- Local access. The banner shows `Local access · ask first ·
  /permissions read for read-only access`. The first read of a local file
  shows `Read files in "PATH"?` with the choices `r` and `y`. `yes` also
  does. The choice `g` appears when the folder has a Git repository and
  the computer has Bubblewrap and Git. Each command and each file edit
  shows its own question with `y  Approve once` and `r  Skip · allow
  folder reads only for this chat`. `y` or `yes` approves it once. `r`
  skips it and makes the conversation read only. Enter declines it. With
  `--review`, the question ends with `Type yes to approve this action
  >`, and only `yes` approves. After `r` at the question for a folder,
  the model gets `Local files are read only. Use read_local and
  search_local.`
  `/permissions read` and `/permissions ask` change the level. A new
  conversation clears the grants of the old one.
- Interrupt. Ctrl+C stops a turn. Walnut prints `Interrupted · press
  Ctrl+C again within 2 seconds to exit · /resume for unfinished work`.
  A second Ctrl+C within two seconds leaves the chat with exit code 0.
  The turn stays open.
- Banner at the next start. After a finished turn, it shows
  `Continuing chat · you asked …` and `Last reply …`. With an open turn,
  it shows `Unfinished turn · /resume to continue` above the line of the
  keys and `Unfinished work · /resume to continue` below it.
- Resume. A new message in a conversation with an open turn gives `Use
  /resume for unfinished work or /new for a fresh chat`. In the same
  chat, `/resume` asks before the first read when the conversation has no
  grant. It needs no question when the conversation has a grant.
- Resume after a restart. In the original folder, `/resume` asks before
  the first read, command, or edit. A restart with `--allow-local` gives
  the resumed turn local access without a question. If the original
  folder is unknown or has changed, each local access fails, and the
  model gets `error: start chat with walnut --allow-local`. The turn
  ends when the model gives an answer. A new turn then asks before the
  first read. Corrected on 2026-12-16. The build of `b925434` asked
  nothing in each case.
- Lease. After a crash, `/resume` answers `session busy` until the lease
  of the stopped process ends. The default lease is 120 seconds. With
  `lease` at 10 seconds, `/resume` failed at 4 seconds and continued the
  turn at 16 seconds. `walnut resume` during the lease prints nothing and
  exits with code 0.
- Footer of an answer. It has five fields: agents, calls, tokens,
  cached, and uncached. When the turn waited for an answer, the status
  line shows the time in two parts: `0.0s active · 3.4s waiting for
  input`.
- Workspace file. `WALNUT_DB` with a folder that does not exist gives
  `unable to open database file`. Walnut creates a file, but not a
  folder. See [Setup of a workspace](#setup-of-a-workspace).
- Owner commands. `walnut import` prints the ID and the names of the
  tables. The column `headings` of `_inputs` holds JSON. `walnut sql`
  prints each row on one line, without the column names.
- Files for scripts. `walnut fs usage` prints the bytes of each state:
  the live files, the undo records, and content that is not used.
  `walnut fs gc` prints the same table after the collection. An undo
  record keeps an old content of a file.
- Undo. `walnut fs write`, `walnut fs rm`, and `walnut fs import` write
  a journal row with the session `owner`. `walnut undo` without a number
  reverses the next turn that has changes. The statements of
  `walnut sql` have no journal row, so an undo does not reverse them.
- Export and backup. Each one does not replace a file that exists. The
  export gives `failed to persist temporary file: File exists (os error
  17)`. The backup gives `Walnut · File exists (os error 17)`.
- MCP results. The answer of a server keeps the key `isError` with a
  capital E. The Boolean values are `false` and `true` in lowercase.
  The function `mcp()` in Python returns the full answer. A final
  `request("mcp_call", …)` gives the model the field `result` of the
  tool, here `{"result":5}`. Only this final form saves a result of more
  than 8,000 characters under `/workspace/mcp/`. `walnut undo` removes
  the file.
- MCP in a conversation. `/mcp` opens a list of the servers. A number
  marks a server, and Enter closes the list. `/mcp NAME` attaches a
  server and detaches it. With the policy `ask`, Walnut asks before each
  call and needs `yes`.
- Schedules. `walnut schedule list` prints nine columns: id, state, next
  UTC, interval seconds, cadence, zone, prompt, last error, and retry
  UTC. The schedule with the earliest time comes first. A cancelled
  schedule stays in the list with the state `cancelled`.
- Teams. `team schedule` sets the due time to now, so the first run
  starts at the next pass of the worker. `walnut cancel-schedule ID`
  stops it. `team subscribe`, `team unsubscribe`, `team publish`,
  `team events`, and `team subscriptions` work as the guide describes.
- Peers. `KINDS` is a list with commas. The receiver needs a link to the
  workspace of the sender for each kind of an item.
- No change. The policy table, the rows for `--review` and `--yolo`, the
  limits table, the recall limits, the languages of `exec`, the journal
  kinds, and the exit codes of `walnut run` agree with the binary.

## Defects in the guide, now fixed

- The guide said that a resumed turn asks again before it reads a local
  file or runs a command after a restart. The turn asks nothing, and
  each access fails. The paragraph and three rows of the troubleshooting
  table now state the behavior and the way forward: wait for the end of
  the turn, then send a new message.
- The guide did not show the banner of a later start, the line of an
  interrupt, the answer `session busy` after a crash, the status line
  with the waiting time, or the question for a command and for a file
  edit.
- The guide told the reader to type `yes` at the first question for a
  local read. Walnut offers the choices `r`, `y`, and `g`. The banner and
  the question in the guide were the text of an older build.
- The guide said that the help page lists the commands in three groups.
  Only `walnut --help-all` does. `walnut --help` shows the commands for a
  conversation and for `walnut run`.
- `/permissions`, `/attach`, `walnut fs usage`, `walnut fs gc`, and six
  `team` commands were absent from the tables of the commands.
- The output of `walnut sql` in the guide had column names. The command
  prints none, and `_inputs.headings` is JSON.
- The output of an MCP call showed `isError` with a capital letter. The
  guide did not say that `mcp()` returns the full answer and that only a
  final request saves a file.
- The table of `walnut schedule list` had six columns and another order.
  The command prints nine columns, and a cancelled schedule stays in the
  list.
- The example for peers shared the skill `planning`, which does not
  exist. The guide did not describe `KINDS` or the link that the receiver
  needs.
- The troubleshooting table lacked the message for a missing folder, the
  message for a command after `r`, and the second message of an export
  to a file that exists.
- The guide did not say that `walnut backup` with a newer Walnut
  upgrades the workspace before it saves the copy. See
  [Checks on the archive](#checks-on-the-archive).

## Open questions

- Should a resumed turn get the local access of the chat again? The
  resume paths do not call `local::begin`, as the
  [state machine review](state-machines.md) records. A person who types
  `/resume` after a crash gets a turn that cannot read a file, although
  the banner asks for the resume. A change touches permissions. Check it
  on `/resume` in a conversation, `walnut resume`, `walnut run
  --resume`, the worker, and a child.
- `walnut resume` during an active lease prints nothing and exits with
  code 0. A reader cannot see that the turn is still open.

These messages can stop a reader. Each one is correct, so the release
changes no code for them:

- `WALNUT_DB` with a folder that does not exist gives `unable to open
  database file`. The message does not name the folder.
- `walnut --text "prompt"` at the top level gives `Walnut · unknown
  option` without the name of the option.
- A Python script that reaches the time limit ends in a backtrace of
  Wasmtime.
- A denied table has two messages: `not authorized` and `access to
  TABLE.COLUMN is prohibited`.
- `walnut schedule retry` is for team schedules only. For another
  schedule, it gives `Walnut · no failed team schedule with that ID`.
- A webhook row without `url` gives `Invalid column type Null at index:
  0, name: ?->>'url'`.
- `walnut "prompt"` prints a line that starts with `effort:` on standard
  error. The guide does not describe it.
- Update of 2026-12-16. Six of the seven messages changed, and each one
  has a reproduction and a recovery. `walnut schedule retry ID` keeps
  its message. See
  [Item 17](implementation.md#item-17-the-messages-that-stop-a-reader).
- Update of 2026-12-16 at 08:22 UTC. `walnut fs`, `walnut wasm`,
  `walnut mcp` and `walnut team` print their help without a workspace
  now. Three errors of a Python script name the next step:
  `host_call denied by capability policy`, `SQL write denied by
  capability policy` and `No module named '_sqlite3'`. The guide lists
  each one. See [help and the daemon](implementation.md#help-and-the-daemon-before-the-workspace-opens)
  and [three Python errors](implementation.md#three-python-errors-name-the-next-step).

Not repeated for 0.3.0: a sign-in at a real provider of OAuth 2.1, the
approval of an MCP call that an agent makes, the recovery after a stop
during an MCP call, a learned skill that calls a tool, the thresholds of
a Luna review, compaction, the SQL timeout, the web search, the message
`invalid Zip archive`, and the rule that `--yolo` excludes delivery. The
guide keeps its text for them. The
[checks of 0.2.0](mcp-client.md#guide-checks-on-the-release-binary)
cover the first four.

How many of these messages does a reader meet in practice? Measure them
on fresh tasks before you change a message.

## Checks on the archive

The archive `walnut-v0.3.0-x86_64-unknown-linux-gnu.tar.gz` has the
SHA-256
`183c173fd4c5b489c98bf089709117283715c45fb85534a82df1cb81d7b54a8e`.
The binary in it has the SHA-256
`9973b33074a1575c0353ba521fd84171e5c0d80595ed5ed2c1c4a05035d393a0`.
It needs symbols up to `GLIBC_2.39`. The tag `v0.3.0` is on `f8e26ce`.
The build came from an export of that commit with
`cargo build --release --locked`. A build of `d441838`, which differs
only in the guide, gave the same bytes.

The checks ran on the binary that `tar -xzf` took from the archive,
after `sha256sum -c` passed:

- The seven scripts pass: 64, 43, 37, 22, 14, 25, and 25 checks.
- The three offline suites exit with code 0.
- The upgrade check passes in three cases. A fresh workspace is at
  version 14. A workspace at version 99 is rejected. A private copy of
  the local workspace moved from version 10 to version 14. Only the
  tables `skills` and `soul` changed. The upgrade replaced four shipped
  skill bodies and the default soul, and it kept 30 skills. A second run
  changed nothing. The copy is gone.

A later check compared the command `walnut backup` in the two release
binaries on one new workspace:

- The binary of v0.2.0 saved a copy at version 9. The workspace stayed
  at version 9.
- The binary of v0.3.0 moved that workspace to version 14. The copy has
  version 14. The command opens the workspace with `store::open()` in
  `src/owner.rs`, and that function does the upgrade.
- The binary of v0.2.0 then read the upgraded workspace with `backup`,
  `sessions`, and `usage`. A dump of the workspace was the same before
  and after.

The description of the release told a reader to run `walnut backup`
"before you start the new version". That text was true only for the old
binary. The guide did not mention the order. Both now say to run the
command with the old Walnut.

After the publication, the four commands of the guide passed in a new
folder. The downloaded archive has the same digest. The same binary is
now the installed program on this machine. The local workspace is still
at version 10. Its next open starts the upgrade.

## Setup of a workspace

Research date: 2026-12-15, on the binary of v0.3.0. The code is in
`src/store.rs` (`connect`, `open_path`) and in `src/main.rs`. Walnut has
no command that creates, resets, or upgrades a workspace file on
request.

- New file. The first command that opens the workspace creates the
  file. `walnut sql "select 1"` took 85 ms on a new file and 3 ms on the
  next run. The file has 598,016 bytes, 67 tables, 6 views, 31 skills,
  and one row in `soul`. The tables `_log` and `_runs` are empty. Walnut
  prints the result of the statement and nothing about the new file.
- Old file. A file at version 10 moved to version 14 at the first
  command. Walnut printed nothing, wrote no row in `_log`, and saved no
  copy. One transaction creates a new file and upgrades an old one:
  `open_path` runs the schema and the seeds when `PRAGMA user_version`
  is below 14, and a new file is at version 0.
- The commands that create the file are each command that opens the
  workspace, and `walnut run --db PATH` at the path of `--db`.
  `walnut --help` creates no file.
- An empty file is a new workspace. A file with other content gives
  `file is not a database`. A path that is a folder, and a folder
  without write permission, give `unable to open database file: PATH`.
- `walnut --new` and `-c` start a new conversation in the same file.
- After a Walnut command, only one file is at the path. The commands
  created no file in the home folder. A read-only open with `sqlite3`
  left the files `NAME-shm` and `NAME-wal` next to it.

Open question: should Walnut have a command for the setup? A wrong path
in `WALNUT_DB` gives a new empty workspace and exit code 0. Only the
banner of a conversation shows the path. No command shows the schema
version, because each command upgrades the file before it runs. Three
changes keep the automatic setup: one line when Walnut creates or
upgrades a workspace, a copy of the old file before an upgrade, and a
read-only command that shows the path and the version. An explicit
`walnut init` prevents the empty workspace from a wrong path. It adds a
step to the first run, and it breaks the scripts, the worker service,
and the guide that rely on the automatic setup. No change is made.

### Boundaries of a clean slate

On 2026-12-15, I checked [chat](../src/chat.rs), the
[store](../src/store.rs), and the [model client](../src/model.rs).
A new chat uses the current database connection. A new workspace still
uses the key and endpoint from the environment. The usual connection
can create a file, reject a newer schema, and change the journal mode.
A command that reports the version before an upgrade needs a separate
read-only connection.

### Workspace changes after v0.3.0

On 2026-12-15, I checked the [workspace commands](../src/workspace.rs),
[database setup](../src/store.rs), and [chat](../src/chat.rs) against
the [guide](../docs/index.html#where-data-lives). The setup notes above
describe the released binary. The current source keeps automatic setup.
The global `--db` option applies to one invocation. A reset keeps the
selected path. An explicit path requires confirmation before creation
in an interactive terminal. Declining left the file absent.

- The read-only connection reported schema 9 on a copy of the v0.2.0
  fixture and schema 15 on a file with a changed version number. SQLite
  can leave `-shm` and `-wal` files after a read.
- Four concurrent opens of the schema 9 fixture produced one snapshot
  and one upgrade notice. All four commands reported schema 14.
  The automatic snapshot matched the manual snapshot byte for byte.
  Restoring by identifier returned the database to schema 9. Restoring
  by path also worked with a missing destination.
- A file at the backup directory path blocked the upgrade. The database
  kept its old version. An open SQLite reader blocked replacement.
  The old workspace stayed available.
- In a terminal, `--fresh` removed a saved memory from the active
  workspace. Restore brought it back. Declining `/fresh` kept the
  memory. Confirming it opened a chat with zero saved memories.
  A noninteractive reset failed before replacing the workspace.

Open question: Should Walnut eventually offer a retention period for
managed snapshots? For now it keeps each snapshot until the owner
removes it.
