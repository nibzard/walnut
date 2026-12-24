# Guide checks for 0.3.0

Research date: 2026-12-15. The checks support the statements that changed
in the [HTML guide](../docs/index.html) for 0.3.0. They first ran on the
build of `b925434` that was installed at the time. It writes schema
version 14. The release steps repeated them on the binary from the
archive before the tag. See [Checks on the archive](#checks-on-the-archive).
The checks ran again on the candidate `4a54e41` on 2026-12-16. See
[Release checks on 4a54e41](#release-checks-on-4a54e41).

## Method

Seven temporary scripts held 230 checks on 2026-12-15. They are now in
`benchmark/guide/` as `s1.py` to `s7.py` and hold 240 checks. Run
`python3 benchmark/guide/all.py BINARY` from the repository root to run
all seven. Each script takes the path of the binary as its first
argument, so one script runs on each build. Each script has these parts:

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

| Script | Checks on 2026-12-15 | Checks on 2026-12-16 | Chapters of the guide |
| --- | ---: | ---: | --- |
| `s1.py` | 64 | 64 | Where your data lives, spreadsheets, saved files, files for scripts, undo and backup, model and effort, schedules, webhooks, teams, sessions |
| `s2.py` | 43 | 43 | `walnut run`, its options and exit codes, permissions, webhooks |
| `s3.py` | 37 | 38 | Connect tool servers with MCP |
| `s4.py` | 22 | 22 | A conversation: start, commands, an answer, the first read of a local file |
| `s5.py` | 14 | 14 | A conversation: attach an MCP server and approve a call |
| `s6.py` | 25 | 34 | An interrupt, a crash, the lease, `/resume`, and local files in a resumed turn |
| `s7.py` | 25 | 25 | The question for a command and for a file edit, `r`, Enter, and `--review` |

## Verified findings

- Local access. The banner shows `Local access · ask first ·
  /permissions read for read-only access`. The first read of a local file
  shows `Read files in "PATH"?` with the choices `r` and `y`. `yes` also
  does. The choice `g` appears when the folder has a Git repository and
  the computer has Bubblewrap and Git. Each command and each file edit
  shows its own question with `y  Approve once` and `r  Skip · allow
  folder reads only for this chat`. Enter, `y`, or `yes` approves it
  once. `n` declines it. `r` skips it and makes the conversation read
  only. `yolo` approves it and stops the questions in the conversation.
  With `--review`, the question ends with `Approve? [Y/n/yolo] >`. After `r` at the question for a folder,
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

## Release checks on 4a54e41

Research date: 2026-12-16. The candidate is commit `4a54e41`. It adds
the repairs of `fd730fa` and the check scripts of `c933579` to
`8d1992f`. I built it from a clean tree with the steps of
`benchmark/package.sh` in the fixed folder
`/tmp/wal-release/candidate-4a54e41`. The build took 8 minutes and 20
seconds. The archive
`walnut-4a54e41-x86_64-unknown-linux-gnu.tar.gz` has the SHA-256
`a8956b4ac285d8c6fa6b929a660bd57bc6759017bb39923e9bb5bd7a8212f6e3`.
The executable in it has the SHA-256
`c69d8708fd92a30f89aec2ecd8638cc88d92998882696c9ca773115a6bde73f6`.
The host has Linux `6.8.0-151-generic` on x86_64 with GLIBC 2.39.
A copy of the archive and of its list of digests is in
`/home/agent/.cache/walnut/release-4a54e41/`, because a reboot clears
`/tmp`.

I ran each row of the
[checklist](../benchmark/README.md#checks-before-a-release) on that
executable. Each run had a private home folder, a new workspace, and a
loopback server for the model. No command opened the local workspace.
`benchmark/upgrade.py` used a copy of it. The logs are in a scratch
folder and are not in the repository.

| Row | Result on `c69d8708…` |
| --- | --- |
| Source and archive | Pass. The tree is clean and `sha256sum -c` passes. A rebuild in another folder has another digest. See below. |
| Upgrade | Pass: 229 of 229 checks. The old builds are `v0.1.0`, `v0.2.0`, `v0.3.0`, the build of version 16, the installed program, and `6534ab2`. Each workspace upgraded twice. The copy of a real workspace kept its user rows. |
| Invalid old data | Pass. The upgrade gives one notice for each table with a bad row and changes no bad row. |
| Backup and recovery | Pass: 84 of 84 checks. |
| Folder, permission, and lease recovery | Pass in the modes `folder`, `same`, `other`, `none`, and `old`. |
| Parent and child completion | Pass: 32 of 32 checks. Two restarts with the live model also pass. See [Item 10](implementation.md#item-10-a-restart-between-the-children-and-the-parent). |
| Team lease and retries | Pass: `lease-one-owner`, `lease-result`, `retry-owner`, `retry-result`, `crash-retry`, and `crash-child`. |
| Merge cancellation | Pass: the five `merge-cancel` checks. The scenario `merge_conflict` passes its two checks. The task fails, the branch is `discarded`, and no file stays. |
| Model errors | Pass: 16 of 16 checks. |
| Messages to the model | Pass: 31 of 31 cases. |
| Request layout | Pass: 54 of 54 checks. |
| Compaction | Pass: 10 of 10 checks. |
| WebAssembly | Pass: four suites. `replay_match` and `race_winner` are true, the parity is 6 of 6, and the CPython turn reverts cleanly. |
| Merge by primary key | Pass: 6 of 6 races. |
| Tool servers | Pass: 33 of 33 checks. |
| Authorization | No result. The row needs a person with a dedicated account. |
| Skills | Pass: 34 of 34 checks. |
| SQL limits | Pass: 5 of 5 checks. |
| Search and imports | 45 checks pass and one is skipped offline, because Walnut refuses a private address. The live web search passes. |
| Permissions | Pass: 49 of 49 checks. |
| Schedules | Pass: 91 of 91 checks. |
| Redirects and artifacts | Pass: five byte comparisons. The live redirect ends at `releases/tag/1.100.1`. |
| Command input | Pass: 56 of 56 checks. |
| Formal models | Pass: eight TLC models find no error, and the two expected counterexamples reproduce. Four Lean models pass. See the Anneal receipts below. |
| Live comparison | Pass: 33 trials, each `ok`, and each answer is correct on both arms. |
| Review | Ten defects repaired in `fd730fa`. Each repair has a check. |

The smoke suite passes 35 of 35 cases and the seven guide scripts pass
240 of 240 checks on the same executable.

### A rebuild has another digest

The tested executable holds the path of its build folder in seven
strings. Each string names a generated file of `cranelift-codegen`
under the `build` folder of that build. So the SHA-256 identifies one
build. A rebuild in another folder has another digest, even for the
same source:

| Build | Folder of the build | Build time | SHA-256 of the executable |
| --- | --- | ---: | --- |
| `4a54e41`, the tested archive | `/tmp/wal-release/candidate-4a54e41` | 8 min 20 s | `c69d8708…` |
| `451fbcb` | a temporary folder | 6 min 22 s | `11a64d03…` |
| `92c3c41` | a temporary folder | 5 min 53 s | `c27ed95c…` |

The three revisions have the same `src/`, `sql/`, `Cargo.toml` and
`Cargo.lock`. The kept executable of `92c3c41` passes the smoke suite
with 35 of 35 cases. A release must publish the archive that the checks
used.

Update of 2026-12-16. A remap of the build folder removes the seven
strings. I built `1968971` two times with `cargo build --release
--locked` and with `RUSTFLAGS="--remap-path-prefix=BUILD/src=/walnut"`.
Each build had its own folder under `/tmp/wal-release/repro/`. The two
builds ran at the same time and took 650 and 651 seconds. Each
executable has the SHA-256
`5b91c72698802f17c51fb83e812429612a32a0973c0cf247dbe14858cac30f99`.
No string holds the path of the build folder. The seven strings now
start with `/walnut/target/release/build/`. `benchmark/package.sh` sets
the remap from the release `0.4.0` on. The digest still depends on the
toolchain and on the folder of the Cargo home, which appears in 703
paths of dependency sources, and on the source of the standard library,
which appears in 40 paths.

The first version of `package.sh` removed its work folder at exit, so
it deleted its own archive. The tested archive came from a copy of the
steps of the script in a fixed folder. `92c3c41` adds a second
argument. `bash benchmark/package.sh 92c3c41 /tmp/wal-release/package-92c3c41`
kept the archive `46bd989d…`, the digests of the files in it, and the
unpacked files.

Anneal did not run again. Its toolchain is not installed, and a new
setup needs 4.7 GB. The four receipts of 2026-12-13 in the `target`
folder hold the SHA-256 of each source file. The candidate has the same
bytes in `src/approval.rs` (`1a90cd62…`), `src/permission.rs`
(`2f1a1746…`), `src/recovery.rs` (`ca5cd21b…`), and `src/retry.rs`
(`02e6aeed…`). Each receipt has the status `crate_verified` and no
taint reason. The models in `formal/anneal` did not change after that
run.

### Defects that the checks found

Commit `fd730fa` repairs ten defects. Each repair has a check that
fails on `8d1992f`:

1. `walnut restore` with a file that does not exist reported an error
   of the operating system. It names the file. Check: the smoke case
   `restore-missing`.
2. A resumed turn with `--allow-local` got no local grant and wrote no
   row for the permission. Check: `run-resume-flag` and one check of
   `benchmark/guide/s6.py`.
3. A reply with whitespace only, a refusal, or an incomplete response
   ended the turn as an answer with exit code 0, and the turn stayed
   open. The turn now ends with an `error` row, and the reply names
   `--resume`. Check: `model-blank-reply`.
4. A query that reached its time limit reported `interrupted`. It
   reports `SQL timeout`. Check: `sql-timeout-text`.
5. A compaction inside a turn removed the mail after the last row of
   the model. Check: `compact-mid-turn-mail`.
6. Ctrl+C during a tool call did not stop a named run. It stops the run
   with exit code 130. Check: `run-interrupt-tool` and two checks of
   `benchmark/mcp.py`.
7. The approval question of `walnut` for a call by an agent with a
   grant said that the model reads the result. It names the agent.
   Check: `agent approval` in `benchmark/mcp.py`. The question needs a
   terminal, so the smoke runner cannot hold this case.
8. A cancelled isolated task kept its branch and its files. The branch
   is `discarded` and the files are gone. Check: `team-cancel-branch`.
9. The usage of a cancelled or replaced worker was not recorded. Check:
   `merge-cancel-usage` in `benchmark/team.py`.
10. `walnut export` left a temporary file when the target existed.
    Check: `export-no-clobber`.

`benchmark/input.py` then found a defect in the third repair. The
resume hint came after each error of `walnut run`, also after an error
in the arguments. The hint now comes only after a turn that ran and
stays open. Check: `run-argument-errors`. `benchmark/input.py` passed
41 of 56 checks before the correction and 56 of 56 after it.

On the build `e3944111…` of `8d1992f`, eight of the nine smoke cases
fail. `benchmark/team.py` passes 30 of 32 checks, `benchmark/mcp.py`
passes 30 of 33, and `benchmark/guide/s6.py` passes 33 of 34. The same
scripts pass on the candidate.

### Live checks

The live checks used `gpt-6.2-sol` for the model and `gpt-6-luna` for
Luna. Each run had a private home folder and a new workspace.

- **Web search.** I asked for the current stable version of Rust. The
  report names `1.100.1` and cites
  `https://blog.rust-lang.org/2026/11/27/Rust-1.100.1/`. The API of
  GitHub names the same version, published on 2026-11-27. The run made
  7 calls in 8.3 seconds.
- **Redirect.** I asked for the final address of the page
  `https://github.com/rust-lang/rust/releases/latest` and for the
  version in the title of that page. The answer names
  `https://github.com/rust-lang/rust/releases/tag/1.100.1` and
  `1.100.1`. The run made 3 calls in 6.0 seconds.
- **Everyday comparison.** `bash benchmark/everyday.sh` compared the
  executable of `v0.3.0` with the candidate. Each value is the median
  of three trials.

| Task | Baseline: seconds, calls, tokens | Candidate: seconds, calls, tokens |
| --- | --- | --- |
| research | 9.48, 7, 12,943 | 7.39, 6, 14,992 |
| expenses | 9.33, 6, 6,677 | 8.00, 6, 6,856 |
| review | 12.50, 6, 11,023 | 11.44, 8, 20,723 |
| files | 14.51, 11, 29,418 | 11.30, 8, 26,727 |
| files with two agents | not run | 28.92, 25, 101,695 |
| recall | 1.58, 3, 2,007 | 2.72, 4, 3,226 |

The `files` task had 1, 1, and 3 tool results with `error:` on the
baseline and none on the candidate. The `review` task has a median of
20,723 tokens on the candidate and 11,023 on the baseline. One trial of
the baseline used 40,958 tokens, so three trials do not separate the
two builds. The `recall` task took one more call on the candidate. I
changed nothing for these two differences.

The estimated cost of all live calls is about 4.03 dollars at the prices
in `benchmark/agents.py`: 826 calls and 2,642,325 tokens. The
comparison used 0.98 dollars, the runs of item 13 used 2.88 dollars, the
runs of item 10 used 0.13 dollars, and the two web checks used 0.03
dollars. The candidate of the comparison used more cached input tokens
than the baseline. Its cost is 0.24 dollars against 0.34 dollars.

### The sign-in check

`benchmark/authorization.py` checks the sign-in without a real
provider. A mock provider on the loopback interface serves the
metadata, the registration, the authorization, the token, and one
tool `whoami`. On the build `7e520e42…` of `375f85d` it passes 20 of
20 checks on 2026-12-16.

- `walnut mcp add provider --oauth --url URL` registers a public
  client for one callback on the loopback interface. The sign-in
  request sends `code`, S256, a state, the resource, and the scope.
  The token request sends the verifier. The workspace holds the token,
  the refresh token, and the end time. The output shows no token.
- A call with an ended token gets a new token through the refresh
  token. A call with an ended token and no refresh token names the
  repair: `walnut mcp auth provider`.
- A denied sign-in gives `OAuth authorization denied: access_denied`.
  A callback with another state gives `OAuth state mismatch`. Each
  ends with exit code 1 and stores no token.
- In a chat, the first call of an agent shows the question with three
  answers. The server gets no call before the answer. The answer `1`
  saves a grant for that agent, and the agent reads the result.

The same script holds the procedure for a person. With `--url URL` it
uses a private folder and a private workspace. It does not open the
workspace of the user. Step 1 signs in. Step 2 opens a chat, sends
`/mcp provider` and a request, and the person types `1` at the
question. Step 3 ends the token, calls the tool again through the
refresh token, and signs out. The record
`~/.cache/walnut/authorization/result.txt` holds each check, the
digest of the executable, and no token. A robot drives this procedure
against the mock provider in the same run. Separate runs confirmed the
answer `3`, Ctrl-C at the question, and Ctrl-C in step 1. Each gives a
record with the failure, and no token stays in the folder.

The public metadata of three providers fits the flow of Walnut, read
on 2026-12-16: Notion `https://mcp.notion.com/mcp`, Linear
`https://mcp.linear.app/mcp`, and Sentry `https://mcp.sentry.dev/mcp`.
Each publishes a registration endpoint and the method `none`. GitHub
`https://api.githubcopilot.com/mcp/` publishes no registration
endpoint, so it needs `--client-id`.

A limit of the procedure on that day: the callback used a random port
on the computer of Walnut, and Walnut waited 180 seconds. A browser on
another computer could not reach that port. The first run with a real
provider found this limit on 2026-12-19. Walnut reads the pasted
address of the last page now. See [the check with a real
provider](#the-check-with-a-real-provider).

### Remaining limitations

These behaviors are verified and not repaired:

- After an interrupt, a call of a tool server that is not read-only can
  run again with a new call ID. This is the known counterexample of
  `McpCallRetry`. A repair needs a durable record of each call with an
  unknown outcome.
- A stopped isolated worker continues in its copy while the lease of its
  copy is valid. The copy is never merged, and its usage is recorded.
- The read-only question of a resumed turn accepts `yes` only.
- A failed child attempt pauses the parent. Each `--resume` starts the
  next attempt, up to three.

The review of a draft asks for a complete second draft no longer. After
the first flag of a turn, the model returns a list of changes and
Walnut applies the list. See [variant two of Item
13](implementation.md#item-13-variant-two-a-list-of-changes-in-the-runtime).

### Open questions

- Authorization needs a person. Sign in at a real provider with a
  dedicated account, and approve a call that an agent makes.
- No tag was made. The owner decided on 2026-12-16 to make a release
  with the list of changes. The commits after `4a54e41` change `src/`
  and `sql/`, so the release needs a new archive and a new set of
  checks. The tag waits for the result of Authorization.

## Release checks on d9221c7

Research date: 2026-12-16. The candidate is commit `d9221c7`, "Release
Walnut 0.4.0". It adds to `4a54e41` the list of changes after a review
in `465c59c` and the remap of the build folder in `d06f466`. I built it
with `bash benchmark/package.sh d9221c7
/tmp/wal-release/candidate-d9221c7` from a clean tree. The build took 8
minutes and 53 seconds. The archive
`walnut-d9221c7-x86_64-unknown-linux-gnu.tar.gz` has the SHA-256
`14b05ad658b6bfb044747f7d1b897c4a92eed2b9b0c13d59f49ab558bcea1d33`.
The executable in it has the SHA-256
`c06bcaa82ca0a6442c83648bf3c6269bc17d376b2efb49724f9b9686b351616b`.
The host is the same as for `4a54e41`. A copy of the archive was in
`/home/agent/.cache/walnut/release-d9221c7/`, because a reboot clears
`/tmp`. I removed it on 2026-12-19, when `a7effa8` replaced this
candidate.

A second build of `d9221c7` in `/tmp/wal-release/repro/c` with the
same remap gave the same executable, `c06bcaa8…`. It ran at the same
time as the first build and took 8 minutes and 50 seconds. No string
in the executable holds the path of a build folder. The name of the
archive holds the short revision. A release needs the two assets
`walnut-v0.4.0-x86_64-unknown-linux-gnu.tar.gz` and
`walnut-v0.4.0-x86_64-unknown-linux-gnu.tar.gz.sha256`, with the bytes
of the checked archive. The assets of `a7effa8` are in
`/home/agent/.cache/walnut/release-a7effa8/`.

I ran each row of the checklist on that executable. Each run had a
private home folder, a new workspace, and a loopback server for the
model. `benchmark/upgrade.py` used a copy of the real workspace. The
logs are in a scratch folder and are not in the repository.

| Row | Result on `c06bcaa8…` |
| --- | --- |
| Source and archive | Pass. The tree is clean, `sha256sum -c` passes, and a rebuild in another folder has the same digest. |
| Upgrade | Pass: 229 of 229 checks. The old builds are `v0.1.0`, `v0.2.0`, `v0.3.0`, the build of version 16, the installed program `a628fd2…` of `375f85d`, and `6534ab2`. Each workspace upgraded twice. The copy of a real workspace kept its user rows. |
| Invalid old data | Pass. The upgrade gives one notice for each table with a bad row and changes no bad row. |
| Backup and recovery | Pass: 84 of 84 checks. |
| Folder, permission, and lease recovery | Pass in the modes `folder`, `same`, `other`, `none`, and `old`. |
| Parent and child completion | Pass: 32 of 32 checks. The two live restarts passed on the executable of `4a54e41`. I did not repeat them. |
| Team lease and retries | Pass: `lease-one-owner`, `lease-result`, `retry-owner`, `retry-result`, `crash-retry`, and `crash-child`. |
| Merge cancellation | Pass: the five `merge-cancel` checks `branch`, `delivery`, `records`, `usage`, and `write`. |
| Model errors | Pass: 16 of 16 checks. |
| Messages to the model | Pass: 31 of 31 cases. |
| Request layout | Pass: 54 of 54 checks. |
| Compaction | Pass: 10 of 10 checks. |
| WebAssembly | Pass: four suites. `replay_match` and `race_winner` are true, the parity is 6 of 6, and the CPython turn reverts cleanly. |
| Merge by primary key | Pass: 6 of 6 checks. |
| Tool servers | Pass: 33 of 33 checks. |
| Authorization | Mock provider: 20 of 20 checks in five runs. Real provider: needs a person. See below. |
| Skills | Pass: 34 of 34 checks. The first revision of each turn returns a list. |
| SQL limits | Pass: 5 of 5 checks. |
| Search and imports | 45 checks pass and one is skipped offline, because Walnut refuses a private address. The live web search passes: the report names Rust `1.100.1`, and the GitHub API agrees. |
| Permissions | Pass: 49 of 49 checks. |
| Schedules | Pass: 91 of 91 checks. |
| Redirects and artifacts | Pass: five byte comparisons. The live redirect ends at `releases/tag/1.100.1`. |
| Command input | Pass: 56 of 56 checks. |
| Formal models | Pass. `formal/` and the four modules of Anneal have the same bytes as on `4a54e41`. See the result there. |
| Live comparison | Pass: 33 trials on `c06bcaa8…` and on the baseline `e3d9b7ca…` of `v0.3.0`. Each answer is correct on both builds. The candidate used more cached input tokens and cost less. See below. |
| Review | Done. The review of `4a54e41` repaired ten defects in `fd730fa`. Each repair has a check. The checks on `c06bcaa8…` found no defect in the runtime and two defects in check scripts. See below. |

The smoke suite passes 40 of 40 cases and the seven guide scripts pass
240 of 240 checks on the same executable. The guide shows 0.4.0.

### Two defects in check scripts

- `benchmark/skills.py` expected the journal of the old flow after a
  flag. It failed 3 of 34 checks on the new flow. Its scripted reply
  after the flag was the text `done`. Walnut refused that text as a
  list and asked for a complete second draft. The script gives a list
  for each first revision now. It reads the `edits` row and the text of
  the recheck. It passes 34 of 34 on `c06bcaa8…`. It passes 31 of 34 on
  the installed program `a628fd2…`, which has the old flow.
- `benchmark/authorization.py` read the screen when the first answer of
  the question appeared. The chat draws the other two answers after
  that. The check failed in one run of four on a correct build. It
  waits for the third answer now. The repair is in `be3c926`.

### Live checks on d9221c7

The live checks used `gpt-6.2-sol` for the model and `gpt-6-luna` for
Luna. Each run had a private home folder and a new workspace.

- **Web search.** I asked for the current stable version of Rust. The
  report names `1.100.1` and cites
  `https://blog.rust-lang.org/releases/`. The API of GitHub names the
  same version, published on 2026-11-27. The run made 8 calls in 24.4
  seconds.
- **Redirect.** I asked for the final address of the page
  `https://github.com/rust-lang/rust/releases/latest` and for the
  version in the title of that page. The answer names
  `https://github.com/rust-lang/rust/releases/tag/1.100.1` and
  `1.100.1`. The run made 3 calls in 3.1 seconds.

**The list of changes with the live model.** The script
`item13.py` ran the task of Item 13 six times on each of two
executables, in the order old, new, old, new, and so on. The old
executable is the installed program `a628fd2…` of `375f85d`, which
asks for a complete second draft after a flag. The new executable is
the candidate `c06bcaa8…`. The arm is `current`, so the proxy changed
no request. Each value is the median of six runs.

| Executable | Seconds | Calls | Tokens | Cost USD | Turns with a flag | Outcome |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `a628fd2…`, second full draft | 90.9 | 17 | 47,236 | 0.1108 | 5 of 6 | Each wrote a second full draft. |
| `c06bcaa8…`, list of changes | 55.1 | 17 | 43,988 | 0.0806 | 5 of 6 | Four applied a list and passed the check of Luna. One applied a list, got a second flag, and wrote a second full draft. |

- The time falls by 39 percent and the cost by 27 percent. The calls
  are equal.
- After a flag, the old flow made one request of 33.8 to 39.5 seconds
  with 2,980 to 3,492 output tokens. The new flow made one request of
  2.3 to 4.9 seconds with 156 to 355 output tokens. The lists had 2,
  2, 2, 3, and 4 items.
- I read each `edits` row and each number that `facts.py` could not
  source. Each one is a correct calculation, a date, or an adjusted
  rate in a table with its formula. The reports of twelve turns have
  no wrong fact. The check names `IS: source 4, report 3` in two
  reports. That is the billing rule of the policy for Iceland, and each
  report states both zones.
- Two more runs on the build `24f60655…` of the same source before the
  release commit gave the same flow. One applied a list of one item and
  got a second flag. One applied a list of three items and ended.

**The everyday comparison.** `bash benchmark/everyday.sh` compared the
executable `e3d9b7ca…` of `v0.3.0` with the candidate `c06bcaa8…`. The
run had three rounds and took 352 seconds. Each value is the median of
three trials.

| Task | Baseline: seconds, calls, tokens | Candidate: seconds, calls, tokens |
| --- | --- | --- |
| research | 7.71, 7, 14,493 | 7.42, 6, 15,412 |
| expenses | 9.44, 6, 6,893 | 8.39, 6, 7,129 |
| review | 9.74, 6, 10,939 | 10.91, 7, 16,747 |
| files | 12.58, 10, 31,260 | 9.11, 7, 22,181 |
| files with two agents | not run | 28.67, 26, 97,461 |
| recall | 1.47, 3, 2,003 | 2.33, 4, 3,222 |

- I read the 33 answers. Each has the status `ok`, and each fact is
  correct. I compared the numbers and each line of the source with the
  tree of `v0.3.0`: 47 rows and 1,019,515 cents in `expenses`, a cap of
  5 agents, 8,000 characters of SQL output, 20,000 rows and 100 columns
  in a sheet, 5 attempts of a webhook, and `opened` at `src/local.rs:291`.
- The `files` task is faster on the candidate: 9.11 against 12.58
  seconds. The other tasks differ by less than 1.3 seconds.
- The baseline had 5 tool results with an error: 4 in one trial of
  `files` and 1 in one trial of `review`. The candidate with one agent
  had 1, in one trial of `expenses`. Each error is a wrong argument, a
  wrong name, or a wrong query. The model recovered in each trial.
- Two differences repeat the record of `4a54e41`. The candidate makes
  one more call in `recall` and in `review`. In `recall`, the model
  computes 16,400 − 725 in one SQL call in each of the three trials.
  In `review`, the model makes two or three searches against one, and
  the review of Luna reads about 3,800 tokens against 1,450, because
  Luna reads the complete results of a turn in 0.4.0. Each trial of the
  candidate used more tokens than each trial of the baseline, from
  16,276 to 20,017 against 10,592 to 10,955. The cost of a trial is
  equal, because more of the input comes from the cache. I changed
  nothing.
- In `files` with two agents, one trial took 46.4 seconds and 43 calls.
  The other two took 26.8 and 28.7 seconds. The three answers are
  correct. The agents made 4 calls with an error: two messages to an
  unknown recipient, one query with an ambiguous column, and one result
  that was too large.

The estimated cost of the live calls for these checks is about 2.39
dollars at the prices in `benchmark/agents.py`: 543 calls and 1,939,821
tokens. The everyday comparison used 1.00 dollars, the twelve runs of
item 13 used 1.13 dollars, the two runs on the build `24f60655…` used
0.21 dollars, and the two web checks used 0.05 dollars. In the everyday
comparison, the candidate with one agent used more cached input tokens
than the baseline. Its cost is 0.22 dollars for 15 trials against 0.35
dollars.

### The first attempt with a real provider

The row Authorization has no result from a real provider. The checklist
does not permit a tag with a missing required result. The tag `v0.4.0`
and the release wait for that result. Only a person can do the check,
because a person must sign in and must approve a call.

**The attempt of 2026-12-19.** A person ran the kit on `c06bcaa8…` with
`https://mcp.notion.com/mcp.`. Notion opened the page of the consent,
and the person signed in and approved. The browser then opened the
address of the callback, `http://127.0.0.1:PORT/callback?…`. It
reported `ERR_CONNECTION_REFUSED`, because the browser was on another
computer. That address names a port on the computer of Walnut. Walnut
waited 180 seconds, and the person stopped the check with Ctrl-C. The
record shows `0/1 checks passed`. The private workspace holds no token.
The period at the end of the address made no difference. The mock
provider could not find this defect, because the mock opened the link
on the computer of Walnut.

**The repair.** Walnut reads the address of the last page from the
terminal now.

- With a terminal on its standard input, Walnut prints the way for a
  browser on another computer. Then it has no time limit. Ctrl-C stops
  the wait.
- Without a terminal, Walnut keeps the limit of 180 seconds.
- The address must start with the address of the callback of that
  sign-in. Walnut checks the state, the denial, and the code as before.
  Another address gives a message, and the wait continues.
- `benchmark/authorization.py` passes 25 of 25 checks with the mock
  provider. Four new checks cover a pasted address: another address and
  then the correct one, a denial, another state, and no token in the
  output. One new check reads the hint at a terminal.
- I ran the procedure in a pseudo-terminal, and no browser reached
  Walnut. A typed address completed the sign-in after 5 seconds and
  after 190 seconds. Each record shows `9/9 checks passed`. Ctrl-C in
  the wait gave a record with `stopped with Ctrl-C`.

The repair is in `a7effa8`. [The check with a real
provider](#the-check-with-a-real-provider) in the record of
`a7effa8` holds the kit with that executable and the steps for a
person.

## Release checks on a7effa8

Research date: 2026-12-19. The candidate is commit `a7effa8`, "Accept a
pasted address at sign-in". It adds to `d9221c7` the pasted address of
the last page of a sign-in, five new checks of the sign-in script, and
one sentence of the guide. The version is 0.4.0. I built it with `bash
benchmark/package.sh a7effa8 /tmp/wal-release/candidate-a7effa8` from a
clean tree. The build took 9 minutes and 40 seconds. The archive
`walnut-a7effa8-x86_64-unknown-linux-gnu.tar.gz` has the SHA-256
`87a9d8acecfa51098bc15d898c43d5dad5d68a45aec44ccd534502f1a88fcb26`.
The executable in it has the SHA-256
`7e0528abbfc21dc7415b82a5237e51992b9126e5e799d75e740c7ed4e1393e8f`.
It prints `walnut 0.4.0`.

A second build in `/tmp/wal-release/repro-a7effa8` gave the same archive
and the same executable. It ran at the same time as the first build and
took 9 minutes and 39 seconds.

`c06bcaa8…` of `d9221c7` is not the candidate now. Its results are in
[its record](#release-checks-on-d9221c7). Only `src/mcp.rs` changed
between the two candidates.

A copy of the archive, its list of digests, the two assets of the
release, and the draft of the release notes are in
`/home/agent/.cache/walnut/release-a7effa8/`.

I ran each row of the checklist on `7e0528ab…`. Each run had a private
home folder, a new workspace, and a loopback server for the model.

| Row | Result on `7e0528ab…` |
| --- | --- |
| Source and archive | Pass. The tree is clean, `sha256sum -c` passes, and a build in another folder gave the same archive. |
| Upgrade | Pass: 229 of 229 checks with the history of `main`. The old builds are the same six builds as on `d9221c7`, and a copy of the real workspace. The default run reads each branch and reports 229 of 231. See below. |
| Invalid old data | Pass. The upgrade gives one notice for each table with a bad row and changes no bad row. |
| Backup and recovery | Pass: 84 of 84 checks. |
| Folder, permission, and lease recovery | Pass in the modes `folder`, `same`, `other`, `none`, and `old`. |
| Parent and child completion | Pass: 32 of 32 checks. The two live restarts passed on the executable of `4a54e41`. I did not repeat them. |
| Team lease and retries | Pass: `lease-one-owner`, `lease-result`, `retry-owner`, `retry-result`, `crash-retry`, and `crash-child`. |
| Merge cancellation | Pass: the five `merge-cancel` checks `branch`, `delivery`, `records`, `usage`, and `write`. |
| Model errors | Pass: 16 of 16 checks. |
| Messages to the model | Pass: 31 of 31 cases. |
| Request layout | Pass: 54 of 54 checks. |
| Compaction | Pass: 10 of 10 checks. |
| WebAssembly | Pass: four suites. `replay_match` and `race_winner` are true, and the parity is 6 of 6. |
| Merge by primary key | Pass: 6 of 6 checks. |
| Tool servers | Pass: 33 of 33 checks. |
| Authorization | Mock provider: 25 of 25 checks in five runs. The kit passes 9 of 9 in a pseudo-terminal with a typed address. Real provider: needs a person. |
| Skills | Pass: 34 of 34 checks. |
| SQL limits | Pass: 5 of 5 checks. |
| Search and imports | Pass: 45 checks pass and one is skipped offline, because Walnut refuses a private address. The live web search passes: the report names Rust `1.100.1` and cites `https://blog.rust-lang.org/2026/11/27/Rust-1.100.1/`. The GitHub API names the same version. |
| Permissions | Pass: 49 of 49 checks. |
| Schedules | Pass: 91 of 91 checks. |
| Redirects and artifacts | Pass: five byte comparisons. The live redirect ends at `releases/tag/1.100.1`. |
| Command input | Pass: 56 of 56 checks. |
| Formal models | Pass. `formal/` and the four modules of Anneal have the same bytes as on `4a54e41`. |
| Live comparison | Pass: 33 trials on `7e0528ab…` and on the baseline `e3d9b7ca…` of `v0.3.0`. Each answer is correct on both builds. The candidate cost less: 0.21 dollars against 0.45 for 15 trials with one agent. See below. |
| Review | Done. The first check with a real provider found one defect: the sign-in from another computer. Commit `a7effa8` repairs it. The other checks found no defect. |

The smoke suite passes 40 of 40 cases and the seven guide scripts pass
240 of 240 checks on the same executable. The guide shows 0.4.0 and the
new sentence of the sign-in.

### A commit of another branch in the upgrade check

`benchmark/upgrade.py` reads `git log --all -- sql/seeds.json`. The
repository holds the branch `context-recovery` of another session. Its
commits `4932c2d` of 2026-12-17 and `9a33f49` of 2026-12-19 change
`sql/seeds.json` and are not on `main`. On that account the default run
of the check reports 229 of 231. Two checks fail, and both name
`9a33f49`. The body of its `team` skill has no hash in
`sql/previous-defaults.json` of `main`, and an upgrade from that body
keeps the skill. That commit adds the hash on its branch, and it moves
the schema to 21. A workspace of that branch is newer than the
candidate, and the candidate refuses it.

I ran the check again with a clone of `main` alone, with
`git clone --single-branch --branch main`. It passes 229 of 229. The two
commits are not in the candidate. A merge of that branch into `main`
changes the source, and the release check must run again on the result.

### Live checks on a7effa8

The live checks ran on 2026-12-19 with `gpt-6.2-sol` for the model and
`gpt-6-luna` for Luna. Each run had a private home folder and a new
workspace.

- **Web search.** I asked for the current stable version of Rust. The
  report names `1.100.1` and cites
  `https://blog.rust-lang.org/2026/11/27/Rust-1.100.1/`. The API of
  GitHub names the same version, published on 2026-11-27. The run made
  7 calls in 18.2 seconds.
- **Redirect.** The answer names
  `https://github.com/rust-lang/rust/releases/tag/1.100.1` and
  `1.100.1`. The run made 3 calls in 3.6 seconds.

**The list of changes with the live model.** I repeated the twelve
runs of Item 13 with the method of 2026-12-16. The old executable is
the installed program `a628fd2…` of `375f85d`, which asks for a
complete second draft after a flag. The new executable is the
candidate `7e0528ab…`. Each value is the median of six runs.

| Executable | Seconds | Calls | Tokens | Cost USD | Turns with a flag | Outcome |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `a628fd2…`, second full draft | 85.7 | 19 | 53,827 | 0.1157 | 5 of 6 | Each wrote a second full draft. One turn wrote two. |
| `7e0528ab…`, list of changes | 53.8 | 17 | 43,289 | 0.0787 | 5 of 6 | Four applied a list and passed the check of Luna. One applied a list, got a second flag, and wrote a second full draft. |

- The time falls by 37 percent and the cost by 32 percent. The
  measurement of 2026-12-16 on `c06bcaa8…` gave 39 and 27 percent. The
  two candidates differ only in the wait of the sign-in.
- After a flag, the old flow made one request of 31.7 to 43.3 seconds
  with 2,827 to 3,863 output tokens. The new flow made one request of
  2.6 to 21.1 seconds with 153 to 1,858 output tokens. The lists had 5,
  4, 4, 2, and 2 items. The list of 5 items took 21.1 seconds.
- I read each `edits` row and each number that `facts.py` could not
  source. Each one is a correct calculation, a date, or a count of the
  sources: 23 destination entries and the revision `2026-03` of the
  policy. The reports of twelve turns have no wrong fact. The check
  names `IS: source 4, report 3` in four reports, three on the old flow
  and one on the candidate. That is the billing rule of the policy for
  Iceland, and each report states both zones.
- The workspaces hold two results of a tool with an error. A child
  agent sent a message to an unknown recipient on the old flow. The
  model called the `team` skill without one executable section on the
  candidate. The message of Walnut names the repair, and the model
  recovered in each run.

**The everyday comparison.** `bash benchmark/everyday.sh` compared the
executable `e3d9b7ca…` of `v0.3.0` with the candidate `7e0528ab…`. The
run had three rounds and took 326 seconds. Each value is the median of
three trials.

| Task | Baseline: seconds, calls, tokens | Candidate: seconds, calls, tokens |
| --- | --- | --- |
| research | 8.00, 7, 12,017 | 6.71, 6, 13,131 |
| expenses | 7.30, 6, 6,941 | 8.10, 6, 6,951 |
| review | 9.98, 8, 16,545 | 9.40, 7, 16,292 |
| files | 16.79, 12, 44,916 | 7.91, 6, 19,086 |
| files with two agents | not run | 23.37, 23, 99,470 |
| recall | 1.23, 3, 2,007 | 2.20, 4, 3,234 |

- I read the 33 answers. Each has the status `ok`, and each fact is
  correct: 47 rows and 1,019,515 cents in `expenses`, a cap of 5
  agents, 8,000 characters of SQL output, 20,000 rows and 100 columns
  in a sheet, 5 attempts of a webhook, 15,675 cents in `recall`, and
  `opened` at `src/local.rs:291`.
- The `files` task is faster on the candidate and uses less than half
  of the tokens: 7.91 against 16.79 seconds, and 19,086 against 44,916
  tokens. The baseline took 14.43 to 21.73 seconds in its three trials
  and the candidate took 7.41 to 8.96 seconds. The baseline read
  143,890 input tokens in three trials and the candidate read 56,970.
- The difference in `review` of 2026-12-16 did not repeat. That day the
  baseline used 10,939 tokens and the candidate 16,747 tokens. Today
  the baseline used 15,346 to 18,560 tokens and the candidate 15,534 to
  16,629 tokens. The baseline made 8 calls in the median against 7. Its
  model called the `local_files` skill in a wrong form in two trials.
  Three trials per task do not separate two builds when the model
  changes from one day to the next.
- One difference repeats the two earlier records. The candidate makes
  one more call in `recall`, 4 against 3. I changed nothing.
- In `research`, `expenses`, and `review`, the candidate read more
  input tokens from the cache than the baseline. Its cost for 15 trials
  is 0.21 dollars against 0.45 dollars.
- The metrics hold 15 results of a tool with an error: 10 on the
  baseline, 1 on the candidate with one agent, and 4 in the trials with
  two agents. Each error is a Python script that failed, a call of a
  skill in a wrong form, a message to an unknown recipient, or a read
  of a file that does not exist. The model recovered in each trial.
- In `files` with two agents, one trial took 32.3 seconds and 30 calls,
  with 150,480 tokens. The other two took 21.5 and 23.4 seconds. The
  three answers are correct.

The estimated cost of the live calls on 2026-12-19 is 2.23 dollars at
the prices in `benchmark/agents.py`: 513 rows of usage and 1,374,072
tokens. The everyday comparison used 0.96 dollars, the twelve runs of
item 13 used 1.22 dollars, and the two web checks used 0.05 dollars.

### The check with a real provider

The row Authorization has no passing result from a real provider yet.
The tag `v0.4.0` and the release wait for that result. Only a person can
do the check, because a person must sign in and must approve a call.

The kit for the person is in `~/.cache/walnut/authorization-kit/`. It
holds `7e0528ab…` and the copies of `benchmark/authorization.py`,
`benchmark/mcp.py`, and `smoke/fake_provider.py`. The three copies are
identical to the files of `927e86f`. The script `check.sh` runs
`authorization.py` with `--url` and that executable. The runtime of
CPython is at `~/.cache/walnut/cpython-wasi`. I run the kit against the
mock provider in a pseudo-terminal. No browser reaches Walnut. A typed
address completes the sign-in. The record shows `9/9 checks passed`.

1. Create a dedicated account at Notion `https://mcp.notion.com/mcp`,
   Linear `https://mcp.linear.app/mcp`, or Sentry
   `https://mcp.sentry.dev/mcp`. The account must hold no data of value.
2. Open a terminal on this computer. Run
   `~/.cache/walnut/authorization-kit/check.sh URL` with the address of
   that provider. Put no period at the end. The shell must hold
   `OPENAI_API_KEY`, because step 2 of the script needs the model.
3. Open the link in a browser on any computer. Sign in with the
   dedicated account and approve the access. The last page of the
   sign-in does not open in the browser. Copy its full address from the
   address bar.
4. Paste the address into the terminal and press Enter. The script
   then calls one read-only tool and opens a chat. When the chat asks
   about the agent, type `1` and press Enter. The answer `2` fails the
   check. When the script says that the turn ended, type `/exit` and
   press Enter. Send no other message in that chat. If no read-only tool
   takes no arguments, the script lists the tools and asks for one name
   and its arguments.
5. Tell the agent when the script ends. The last line of the record
   `~/.cache/walnut/authorization/result.txt` must be
   `9/9 checks passed`.

The result of the tool call goes to the model provider. That is the
behavior that the check approves. Use a dedicated account for that
reason. The record holds the digest of the executable and no token. Step
3 of the script signs out. At the start, the script moves the old folder
beside it and adds the time to its name.

### The second attempt with a real provider

On 2026-12-20 at about 10:26 UTC, a person ran the kit with Notion
`https://mcp.notion.com/mcp`. The terminal was on this computer. The
browser was on another computer. The executable was `7e0528ab…`. The
record ended with `8/9 checks passed`. A copy of the record is in
`~/.cache/walnut/authorization-20261220-103006/result.txt`.

| Check | Result | Cause |
| --- | --- | --- |
| Sign-in: `walnut mcp add --oauth` ends with exit code 0 | Pass | The pasted address completed the sign-in at a real provider. |
| Sign-in: the workspace holds a token | Pass | |
| Sign-in: the output of Walnut shows no token | Pass | |
| Tools: `walnut mcp refresh` reads the tools | Pass | The server offered 64 tools, 16 resources, and 2 prompts. |
| Call: `walnut mcp call` reaches the server with the token | Pass | The tool was `notion-calendar-list-calendars`. |
| Approval: the answer at the question saves a grant for one agent | Pass, but wrong | The person typed `2`. The grant row held `*` in the column of the agent. |
| Approval: the agent reads the result of the call | Fail | A grant for `*` lets the agent of the chat call the tool with no question. The script found no child session. |
| Refresh: a call with an ended token gets a new token | Pass | The refresh works at Notion. |
| Logout: `walnut mcp logout` clears the token | Pass | |

After the question, the person sent three more messages in that chat.
Each message led to approved calls to the account. The procedure now
says: send no other message in that chat.

The first attempt found one defect in Walnut. This attempt found two
defects in the script `benchmark/authorization.py`:

1. The check of the answer read only the count of the grants. A grant
   for `*` passed. The next check then failed, and its detail named
   neither the answer nor the repair.
2. The check of the result required an output that does not start with
   `error`. Notion answered an error to the first read-only tool with no
   arguments, because the account has no calendar. The call reached the
   server, and the token allowed it. The check would fail after the
   answer `1` too.

Commit `927e86f` repairs the script:

- The function `granted()` reads the grant rows of the chat. One row
  with a named agent passes. A row for `*` fails, and the record names
  the answer and the repair. A denial fails in the same way.
- The check of the result is skipped when the grant names no agent.
- A result is allowed unless it holds a failure of the token: `run
  walnut mcp auth`, `HTTP 401`, or `HTTP 403`.
- Two new checks with the mock cover an error of the server and an
  expired token.
- A new check runs the procedure with the answer `2`. The record names
  the answer and the repair, and the script exits with code 1.

The repaired script passes 28 of 28 checks in three runs with
`7e0528ab…` against the mock. The kit passes 9 of 9 in a pseudo-terminal
with a typed address, with a result from the tool and with an error from
the tool. The executable did not change. The person must run the kit
again for the row Authorization.

### The move of `main` after the candidate

The merge `4e0f028` of 2026-12-19 brought the branch
`context-recovery` into `main`, after the checks on `a7effa8`. The tip
`979ee7a` is 15 commits after `a7effa8`. It changes 501 files, with
26,337 insertions and 5,439 deletions.

| Property | `a7effa8` | `979ee7a` |
| --- | --- | --- |
| Schema version | 18 | 25 |
| Smoke cases | 40 | 133 |
| Result of the checklist | 25 of 26 rows pass | Format, lint, build, and 133 of 133 smoke cases pass in the zone of this machine on 2026-12-20, with the case `paste-file` of commit `2192534`. The other rows have no result. |
| `wasmtime` in `Cargo.lock` | 51.0.1 | 51.0.1 |

The build of `979ee7a` opens a workspace that `7e0528ab…` made. It
reports `Upgraded … from schema 18 to 25`, writes a managed backup, and
the integrity check passes. I checked this in a private folder on
2026-12-20.

The case `paste-file` failed on `979ee7a` on 2026-12-20, a Sunday. The
query measured the length of a request, and each request holds the local
time in its developer messages. Commit `2192534` measures the request
without those messages. The case passes under ten time zones.

`cargo deny check advisories` reports four items for the lockfile of
`979ee7a`, and the lockfile of `a7effa8` holds the same versions of
these crates:

- Three advisories for `wasmtime` 51.0.1, published on 2026-12-17:
  RUSTSEC-2026-0691, RUSTSEC-2026-0692, and RUSTSEC-2026-0693. Each
  concerns code behind the feature `async`, the feature `winch`, or the
  feature `gc`. Walnut builds `wasmtime` with the features `cranelift`,
  `runtime`, and `std` only. The repair is the version 51.0.2.
- `bincode` 1.3.3 is unmaintained, RUSTSEC-2025-0141. It comes through
  `syntect` 5.3.0, and no release of `syntect` removes it.

The branch `context-recovery` received three more commits at 11:52 CET
on 2026-12-20, and its schema version is 26. The other session prepares
the upgrade to `wasmtime` 51.0.2 on that branch. None of this is in
`main` at the time of this record.

The [published guide](https://nibzard.github.io/walnut/) says "Checked
against Walnut 0.4.0 on 2026-12-19". The site builds from `main`.
Between `a7effa8` and `979ee7a`, 109 lines of `docs/index.html` changed.
So the guide describes the tip of `main` more than the candidate. Its
commands to download the release fail with 404 until the release exists.

### A sandbox defect in the candidate

The other session found a defect in the runtime on 2026-12-20 and
repaired it in `9bab467` on `context-recovery`. The defect is in
`a7effa8` and in `main`.

- The table `_wasm_artifacts` holds compiled native code for each module
  of a workspace. Walnut loads that code with `Module::deserialize`. That
  function does not validate its input, and nothing binds the code to the
  WASM source of the row.
- A workspace file from another person can therefore hold native code
  that runs outside the sandbox when Walnut opens the file.
- I repeated the test with `7e0528ab…` in a private workspace. The module
  `r42` returns 42, and the module `r7` returns 7. After I copied the
  compiled bytes of `r42` into the row of `r7`, `walnut wasm run r7 run`
  printed `42`.
- The repair compiles each module from its WASM. Walnut writes no
  compiled bytes and ignores old bytes. The case
  `wasm-precompiled-ignored` holds the test.

The branch also holds the repair `f481aa0` of the installer of CPython.
In `a7effa8`, the installer computes a hash of `python.wasm` and compares
it with nothing. A changed archive installs without a notice.

For these two reasons, `a7effa8` is not a commit for a release. The run
of the kit on `7e0528ab…` still gives a result for the row Authorization,
and a new executable needs its own run.

### Two ways to `v0.4.0`

The table shows the state of each way on 2026-12-20 at 12:35 CET.

| Way | State |
| --- | --- |
| Tag `a7effa8` as `v0.4.0` | Withdrawn. The executable has the two defects above. |
| Tag the tip of `main` as `v0.4.0` | The branch `context-recovery` must be in `main` first. The other session merges only on the word of the user. A merge conflicts in `learnings.md` only. Then: a new candidate, the 26 rows again with live checks near 2.23 dollars, new release notes, and one run of the kit by the person on the new executable. |

I built a preview candidate of `9bab467` on 2026-12-20 and ran the checks
that cost no money. The section below holds the results.

### The checks on the tip of the branch

I built `9bab467` with
`bash benchmark/package.sh 9bab467 /tmp/wal-release/candidate-9bab467`, from
11:32:01 to 11:37:34 UTC. The executable is `831fff3cc6510e7f` and the
archive is `29f8bcf081357c73`. The executable writes schema 26. In a
private workspace, `walnut wasm run r7 run` printed `7` with the compiled
bytes of another module in the row of `r7`. The column `precompiled` stays
NULL.

Each script uses the scripted provider. The commands are in
`/tmp/wal-rel/final-run-tip.sh`, a copy of `/tmp/wal-release/final-run.sh`.

| Row of the checklist | Result on `831fff3c…` |
| --- | --- |
| Source and archive | Pass. The archive agrees with its unpacked files. |
| Upgrade, invalid old data | 242 of 242 checks with the script of commit `9ccc3ee`. The script of `main` reported 241 of 242. |
| Backup and recovery | 84 of 84 checks with the script of commit `9ccc3ee`. The script of `main` reported 82 of 84. |
| Folder, permission, and lease recovery | Pass in each mode. |
| Parent and child completion, team lease and retries, merge cancellation | 32 of 32 checks. |
| Model errors, compaction, SQL limits | 31 of 31 checks. |
| Messages to the model | 34 of 34 cases. |
| Request layout | 67 of 67 checks. |
| WebAssembly | Pass. |
| Merge by primary key | 6 of 6 checks. |
| Tool servers | 33 of 33 checks. |
| Authorization | 28 of 28 checks against the mock provider, with the script of commit `927e86f`. |
| Skills | 34 of 34 checks. |
| Search and imports, redirects and artifacts | 45 of 45 checks offline. |
| Permissions | 50 of 50 checks. |
| Schedules | 91 of 91 checks. |
| Command input | 56 of 56 checks. |
| Guide | 240 of 240 checks. |
| Smoke cases | 139 of 139 cases. |
| Formal models | Pass. The eight models of `formal/README.md` complete with no error: Outbox, Runtime, RuntimeStall, Scheduler, WasmReplay, WasmReplayStall, WasmBranchMerge, and McpCall. The two expected counterexamples reproduce: `RuntimeWaste` violates `NoWaste`, and `McpCallRetry` violates `AtMostOnce`. Lean passes for the five files. |
| Authorization at a real provider, live search, live comparison, Review | No result. These need the live checks and one run of the kit by the person. |

In sum, 21 of the 26 rows pass offline on `831fff3c…`. Three rows have a
result offline only: Authorization, Search and imports, and Redirects and
artifacts. Two rows have no result: Live comparison and Review.

The checks of TLA+ need `tla2tools.jar` of the release 1.7.4 with the hash
`936a2620…` from `formal/README.md`. My first run failed, because the script
looks for `/tmp/wal-tlc.jar` and that file was gone. A copy with the same
hash was in `/tmp/tmp.nJUb1pFUM7`. I compared the hash and used that copy.
No download was necessary.

Three checks failed, and one stale expectation caused each. Since
`4932c2d`, `seed()` adds the skills `context_index` and `recover_result`
in code. A fresh workspace holds 34 skills. The two scripts compared it with
the 32 skills of `sql/seeds.json`. Commit `9ccc3ee` repairs the two scripts.
On the build of `main`, `backup.py` passes 84 of 84 and `upgrade.py` passes
241 of 241 with a clone of `main` alone. A build before `4932c2d`, such as
`7e0528ab…`, fails the two checks of the shipped skills with the repaired
script, because it ships 32 skills.

`main` changed no file of `src`, `sql`, or `Cargo` since the merge base
`2e15a94`. A merge of the branch into `main` gives the executable of
`9bab467` again, if the merge keeps the files of the branch. The merge
conflicts in `learnings.md` only.

The script of the sign-in check has two limits that I did not change:

- `granted()` needs exactly one grant row for a root. A second delegated
  agent in the same chat gives a false failure.
- `allowed()` accepts `HTTP 500` and a timeout, because each failure of a
  call starts with `HTTP ` or `MCP `.

Three statements of the branch need a correction:

- `README.md` says "schema version 25". The source says 26.
- `README.md` and `docs/index.html` say "Rust 1.98 or later".
  `Cargo.toml` declares `rust-version = "1.97"`, and the highest
  `rust-version` among the packages of the lockfile is 1.97.0. I did not
  build with 1.97, so I cannot say which statement is right.

I sent these items to the other session, because they concern the branch.

### The draft of the release notes

A draft for `v0.4.0` is in
`~/.cache/walnut/release-draft-v0.4.0/release-notes.md`. I checked its
statements against the source of `9bab467`, the guide, and the notes on
2026-12-20.

- The limits agree with the guide and the source: 100,000 rows and 8 MiB
  for a statement, 4,096 statements and 32 MiB of SQL data for a script,
  three backticks for a file block, a table of 10 lines or more, 8 file
  blocks with 8 MB in one message, and 64 MiB and 256 MiB for the
  extraction of CPython.
- The commands agree with the source: `backup`, `backups`, `--fresh`,
  `restore`, `show`, `--sha256`, `delegate` with `wait: false`, and the
  exit codes 3 and 130. The tag `v0.3.0` has `walnut backup PATH`, and
  its schema version is 14.
- The numbers agree with the notes: 30.4 percent, 92 of 120 and 86 of 120
  in 384 cases, 85.7 and 53.8 seconds, 6 requests in place of 16, 18 to
  0, and 360 ms for 119 KB.
- Each number comes from a run on a build before the merge, from
  2026-12-16 to 2026-12-20. The draft names the date of each run.
- Three items are open. The live checks of the release measure the task
  of the list of changes again. The sign-in check must pass 9 of 9 with
  the kit on the new executable. The upgrade check must pass on the
  packaged commit of the release.


### The merge and the candidate `20d4460`

On the word of the user, the other session merged `context-recovery`
into `main` on 2026-12-20 at 12:16 UTC. The merge `20d4460` has the
parents `085f047` and `ae40bcc`. The commit `ae40bcc` changes
`README.md` and `docs/index.html` only. It corrects the three statements
above. The other session built the tree with Rust 1.97.0 and ran 139 of
139 smoke cases. CI passed on `20d4460`, and the pages built.

I built the package of `20d4460` with
`bash benchmark/package.sh 20d4460 /tmp/wal-release/candidate-20d4460`,
from 12:17:29 to 12:23:09 UTC. A copy of the assets is in
`~/.cache/walnut/release-20d4460/`.

| File | SHA-256 |
| --- | --- |
| `walnut-20d4460-x86_64-unknown-linux-gnu.tar.gz` | `dbc93d39e3009ba4` |
| `walnut` | `831fff3cc6510e7f` |
| `LICENSE` | `e7445800c6a2f47f` |
| `README.md` | `34f0da4a10cc0d82` |

Three builds gave the same executable: the preview of `9bab467`, a dry
run of the merge in my clone, and the package of `20d4460`. The archive
differs in each build, because it holds the time of the commit.

I ran the checklist with the scripted provider on the packaged
executable, with the scripts of `20d4460`. Each script passes.

| Row of the checklist | Result on the packaged executable of `20d4460` |
| --- | --- |
| Source and archive | Pass. The unpacked files agree with `inside.sha256`. |
| Upgrade, invalid old data | 242 of 242 checks with six old builds and a copy of a real workspace. The history has 28 commits of `sql/seeds.json`. |
| Backup and recovery | 84 of 84 checks. |
| Folder, permission, and lease recovery | Pass in the modes `folder`, `same`, `other`, `none`, and `old`. |
| Parent and child completion, team lease and retries, merge cancellation | 32 of 32 checks. |
| Model errors, compaction, SQL limits | 31 of 31 checks: 16, 10, and 5. |
| Messages to the model | 34 of 34 cases. |
| Request layout | 67 of 67 checks. |
| WebAssembly | Pass. The replay and the race match, parity is 6 of 6, and the turn of CPython reverts cleanly. |
| Merge by primary key | 6 of 6 checks. |
| Tool servers | 33 of 33 checks. |
| Authorization against the mock provider | 28 of 28 checks on the executable of the preview, which has the same digest, with the script of `927e86f`. |
| Skills | 34 of 34 checks. |
| Search and imports | 45 checks pass offline, and one is skipped. The check of a redirect needs a public host. |
| Permissions | 50 of 50 checks. |
| Schedules | 91 of 91 checks. |
| Command input | 56 of 56 checks. |
| Guide | 240 of 240 checks. |
| Smoke cases | 139 of 139 cases. |
| Formal models | Pass on `9bab467`. The folder `formal/` did not change up to `20d4460`. |

The kit in `~/.cache/walnut/authorization-kit/` now holds `831fff3c…`
and the same three scripts as before. The old kit is in
`~/.cache/walnut/authorization-kit-7e0528ab/`. The new kit passes 9 of
9 against the mock provider in a pseudo-terminal with a typed address,
with a result from the tool and with an error from the tool. The test is
`/tmp/wal-rel/kit-test.py`.

Three results are missing on `831fff3c…`, and the tag waits for them:

1. Authorization at a real provider. The person must run the kit once.
   The record must end with `9/9 checks passed`.
2. The live parts of Search and imports and of Redirects and artifacts.
3. Live comparison: the everyday comparison, and the task of the list of
   changes with the live model. The cost is near 2.23 dollars.

I found no defect in Walnut on this executable. One defect of earlier
builds stays open, and it does not block the release. See row 20 of the
plan.

## The release v0.5.0

Date: 2026-12-23. The tag `v0.5.0` is commit `a59c21a`. The version 0.4.0
has no tag and no release. The archive is `287be5e2ab23be2b` and the executable
is `eb5ab724308ffed8`. The
[release](https://github.com/nibzard/walnut/releases/tag/v0.5.0) has the
archive and its checksum. A copy is in `~/.cache/walnut/release-v0.5.0/`.

The checks ran on the package of `3226880`. That commit differs from
`a59c21a` only in three expected files of smoke cases, which had the old
version number. The two packages have the same executable.

| Check | Result |
| --- | --- |
| Upgrade | 243 of 243 checks, once with an old copy and once with a current copy of the real workspace. |
| Guide | 240 of 240 checks. |
| Smoke cases | 151 of 151 cases. Three MCP cases passed after the change of the expected files. |
| Backup, team, faults | 84 of 84, 32 of 32, and 31 of 31 checks. |
| Permissions, schedules, input | 50 of 50, 91 of 91, and 56 of 56 checks. |
| Tool servers, skills | 33 of 33 and 34 of 34 checks. |
| Messages, request layout, merge by key | 34 of 34, 67 of 67, and 6 of 6. |
| Search and imports | 45 of 45 checks offline. |
| Authorization | 28 of 28 checks against the mock provider. |
| Recovery, WebAssembly, `cargo deny check advisories` | Pass. |
| Formal models | Not run again. The folder `formal/` did not change after `20d4460`. |

The user asked for the release on 2026-12-23. These required results are
missing, so the release is an exception to the rule of the checklist:

1. Authorization at a real provider.
2. The live parts of Search and imports and of Redirects and artifacts.
3. The live comparison.

## The release v0.5.5

Date: 2026-12-24. The tag `v0.5.5` is commit `5395f57`. The archive is
`01a9be0aa47809e9` and the executable is `b536cb6c066b344e`. The
[release](https://github.com/nibzard/walnut/releases/tag/v0.5.5) has the
archive and its checksum. The archive downloaded from the release page
has the same digest as the archive that passed the checks. A copy is in
`~/.cache/walnut/release-v0.5.5/`.
The host has Linux 6.8.0, an Intel i9-12900HK, Rust 1.98.1, and bash
5.2.21. A file that git checks out has mode `664` here and `644` on the
runner of GitHub.

The releases `v0.5.1` to `v0.5.4` have no record here. The tags `v0.5.3`
and `v0.5.4` have no release page. This is the first record for the
changes of `main` from 2026-12-17 to 2026-12-24.

`main` received two merges for this release: `feat/mcp-search-skill` in
`2aa2cbb` and `exp/swarm-harness` in `b1469ff`. The session of
`exp/swarm-harness` stopped at a usage limit of the model provider and
left no report. The branch `feat/make-it-personal` is not merged. That
session brought a curated part to `main` in `080a134`. Of the 70 changed
files of the branch, 30 are on `main` with the same content, 25 are not
on `main`, and 15 differ.

The checks of the merged tree found two defects of the release process.
Two commits repair them before the tag:

- `81a5287` registers the old bodies of the skills `lua`, `local_files`,
  and `research` in `sql/previous-defaults.json`. The commits `9134429`,
  `0d32771`, and `1cc76ae` replaced each body without a registration and
  without a new workspace version. The upgrade check gave 148 of 153
  checks. The smoke case `upgrade-previous-body` holds the repair. A
  workspace at version 33 with the `research` body of `164e32b` gets the
  current body at the next version only.
- `b35a0f7` updates seven scripts in `benchmark/`. They expected the
  messages and the behavior from before the changes of `main`: the form
  of an HTTP error, the text of a chat with an open turn, the third
  question of the route, and the bytes of an export.

The checks ran on the packaged executable.

| Check | Result |
| --- | --- |
| Upgrade | 205 of 205 checks, with four old builds (`v0.5.0`, `v0.5.1`, `v0.5.4`, and `3ec64af`), each plain and edited, and with a copy of the real workspace at version 31. The history of `sql/seeds.json` has 43 commits. |
| Guide | 240 of 240 checks. |
| Smoke cases | 186 of 186 cases. |
| Backup, team, faults | 84 of 84, 32 of 32, and 31 of 31 checks. |
| Permissions, schedules, input | 50 of 50, 91 of 91, and 56 of 56 checks. |
| Tool servers, skills | 33 of 33 and 34 of 34 checks. |
| Messages, request layout, merge by key | 34 of 34, 67 of 67, and 6 of 6. |
| Search and imports | 45 of 45 checks offline. One check is skipped, because Walnut refuses a private address. |
| Authorization | 28 of 28 checks against the mock provider. |
| Recovery, WebAssembly, `cargo deny check advisories` | Pass. |
| Formal models | Not run again. The folder `formal/` did not change after `a59c21a`. |
| Continuous integration | Pass on `f05320a` in the run `51660803848`: format, lint, build, the smoke cases, and the audit of the dependencies. 134 cases ran and passed there. The runner skips 52 cases, because it has no CPython runtime. |

The smoke step of CI was red on `0d32771`. Two cases depend on the host.
`edit-syntax` keeps the full message of bash, and a newer bash adds the
name of the construct. `edit-undo` printed the mode of a file that git
checks out. The commit `f05320a` repairs both after the tag, with no
change of Walnut. The suite then passed here twice: in the repository and
in a tree laid out as on the runner, with each file at `644`, umask `022`,
and a stand-in for the newer bash.

### Live checks

The live checks used `zai/glm-5.4` for the model. Each turn had a private
home folder and a new workspace.

- **Web search.** I asked for the current stable version of Rust. The
  search went through the tool server of Z.ai. The answer names `1.101.0`
  and cites `https://blog.rust-lang.org/2026/12/24/Rust-1.101.0`. The API
  of GitHub gives the tag `1.101.0` with the same date. The turn made 6
  calls in 46.1 seconds and used 19,328 tokens. The server rejected two
  calls that sent the argument `query`. The model did not read the schema
  of the tool first.
- **Redirect.** I asked for the final address of the page
  `https://github.com/rust-lang/rust/releases/latest` through
  `fetch_source`. The answer names
  `https://github.com/rust-lang/rust/releases/tag/1.101.0`. Walnut saved
  the page as `Source artifact 1`. `curl -L` gave the same address, and
  the exported page has the digest of the saved file. The turn made 5
  calls in 25.3 seconds and used 12,005 tokens. The model lost three calls
  on programs around `request()`, although the first result had the note.
- **Redirect without a named operation.** The model used `curl` through
  `command` and gave the same answer. The turn made 8 calls in 31.0
  seconds and used 19,348 tokens.

The kit for the person holds the packaged executable. It passes 9 of 9
checks against a mock provider in a pseudo-terminal with a typed address,
also when the tool returns an error. No token stays in the workspace.

The checks found one defect in Walnut on this executable. A help request
for some commands creates and opens the default workspace:
`mcp add --help`, `config --help`, `sql --help`, `skill --help`, and
`chat --help` do so. The last two also ask the model provider for the
Luna route. `walnut --help` and `provider --help` create no workspace.
The defect does not block the release. See row 22 of the plan. One defect
of earlier builds also stays open. See row 20 of the plan.

The user asked for the release on 2026-12-24. These required results are
missing, so the release is an exception to the rule of the checklist:

1. Authorization at a real provider.
2. The live comparison.
