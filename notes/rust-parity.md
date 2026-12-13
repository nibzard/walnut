# Walnut RS implementation checklist

As of 2026-12-13, Rust is the only product runtime. The checklist below
records the migration. The retired Python runtime has no support for
bound read inputs or [verified filter learning](futamura.md).

Baseline on 2026-12-12 at c677280. The [Python command dispatcher](https://github.com/nibzard/walnut/blob/c677280/walnut/cli.py)
and its help output define the command list. The [runtime rules](../knowledge/topics/sqlite-runtime.md)
define the transaction and permission requirements.

- [x] Check [one recoverable operation](rust-recovery.md) on a disposable Python workspace.
- [x] Open new and existing workspaces. Preserve schema, settings, skills and history.
- [x] Implement owner SQL, backup, undo, usage, config, sessions and log.
- [x] Enforce agent permissions. Commit results with effects and recover interrupted turns under leases.
- [x] Support prompts, new and continued conversations, run, model calls, recall and usage accounting.
- [x] Execute saved SQL, reads, Python and legacy Lua programs with versioned results.
- [x] Port Luna questions, batch decisions, routing and draft review.
- [x] Port local tools, owner review and permission prompts.
- [x] Port import, artifact inspection, export and input provenance.
- [x] Fetch and search public sources and record source artifacts.
- [x] Implement secret, deliver, schedule, schedules, cancel-schedule, tick, resume and worker.
- [x] Port team commands, peers, messages, delegation and shared work.
- [x] Check interactive terminal behavior and adapters.
- [x] Compare behavior, latency and usage on isolated workspaces. Record gaps.
- [x] Extend Lean proofs, evaluate Anneal and document trusted dependencies.
- [x] Package the native executable and verify installation without Python.

Which Rust functions can Anneal check directly? See
[Lean, Anneal and trusted dependencies](#lean-anneal-and-trusted-dependencies-on-2026-12-12).

## Workspace checks on 2026-12-12

The [Rust store](../src/store.rs) embeds [schema SQL](../sql/schema.sql)
and [defaults](../sql/seeds.json) from [Python](../walnut/db.py) at c677280.
Keep these files in sync when changing either runtime.

Before the Monty migration, fresh databases agreed on schema object names and types, skill rows, seed
markers and soul. A Python open preserved a Rust config change and an edited
skill. The [owner commands](../src/owner.rs) matched redirected Python output
for config, sessions, usage and log on sample rows. Undo applied a Python
journal entry. SQLite reported a clean snapshot after backup.

The Monty migration now changes the built-in skills and seed markers.
See [native verification](monty.md#native-verification-on-2026-12-12). The owner SQL command assumes trusted input.

## SQL recovery on 2026-12-12

The [runtime](../src/runtime.rs) holds an immediate transaction while it
checks for a live lease, finds a pending SQL call and records the result.
It skips sleeping turns and team sessions. The [authorizer](../src/sandbox.rs)
limits access during preparation and execution. [Temporary triggers](../src/undo.rs)
record inverse statements for ordinary rowid tables.

Three concurrent resumes processed six calls once each. A failed read of
_secrets rolled back a preceding insert. A read-only write, an ungranted
update and an ungranted outbox insert failed. Undo reversed four changes.
A live lease deferred work. Suppressing the journal insert rolled back the
fact and its undo row. After removing the fault, two resumes produced one
fact and one result.

After an outer transaction abort, the runtime acquires an immediate
transaction and rechecks the lease before it records the error.
The [authorizer](../src/sandbox.rs) allows FTS5 creation and removal for
public tables with destructive permission. It denies other modules.
A disposable turn created a full-text index, added a document and found
it with `MATCH`. An independent read-only call reopened and queried it.
Undo recorded one drop for the index and removed all its shadow tables.
The checks denied a private name and an unapproved creation. Changes to
records in existing virtual tables have no row-level undo triggers.

## Model loop on 2026-12-12

The [Rust runtime](../src/runtime.rs) now continues beyond SQL to the
[Responses client](../src/model.rs). It claims a lease, commits before the
request and checks the owner before saving model output and usage.
[Agent mode](../src/run.rs) supports named sessions, standard input, text
or JSON output, separate databases and explicit resume. [Chat](../src/chat.rs)
supports continued and fresh sessions, saved facts and matching past chats.

A loopback service returned an SQL call, failed the next request, then
answered the resumed turn. The two requests after SQL had identical input.
Python saw one fact and one result. The service acquired an immediate write
transaction during each request. When the service changed the lease owner,
the old worker discarded the response and preserved the new lease.
A separate chat sequence checked session reuse, new sessions and recall.

This early check used SQL and reads with a loopback service. Later
checks below cover the other tools and the model loop.

## Automation on 2026-12-12

The [scheduler](../src/schedule.rs) follows the [Python queue](../walnut/schedule_sqlite.py).
Two concurrent ticks completed four jobs with one local model request per
job. One-time, hourly, daily and weekly occurrences agreed with Python.
The calendar anchors included the spring gap and autumn overlap in Zagreb.
An interrupted completion reused the saved answer. The next recurring job
received the preceding result. Legacy schedule migration preserved the prompt.
Cancellation marked an unstarted job done.

The [outbox](../src/outbox.rs) uses the [Python retry rules](../walnut/outbox.py).
Loopback checks confirmed stable keys, blocked redirects, the five-attempt
limit and refusal of credentials on plain HTTP or an unapproved host.
Two workers sent the same key. The later failure left the earlier success
intact. A receiver must deduplicate requests for exactly-once effects.
[Lean](../formal/lean/Outbox.lean) checks four properties of the abstract
status and attempt count. It does not check the SQL or HTTP client.

A persistent worker completed two one-time schedules ten seconds apart.
I queued the second job after the first finished. Both jobs ran Monty
and recorded 55. The loopback provider acquired an immediate write
transaction during each of four model requests. See the [HTTPS checks](#authenticated-https-on-2026-12-12) below.

## Files and Lua on 2026-12-12

The [artifact implementation](../src/artifact.rs) matched [Python](../walnut/workspace.py)
on a CSV with a byte order mark, quoted newline, blank row and short row.
The workbook sample had two sheets, dates, numeric values and Unicode.
Both implementations produced the same headings, sample rows and digests.
Export preserved bytes and refused to replace an existing file.
Oversized files, excess rows and excess columns left no artifacts or tables.
A later comparison used three generated XLSX files. They used the 1900
and 1904 epochs and ISO-formatted dates. Python and Rust produced equal
headings and six rows per file, including positive and negative durations,
fractional seconds, a Boolean heading and an invalid date serial. This
comparison covers parsed headings and SQLite values.

The former Lua child in commit `27eab16` followed the [Python execution limits](../walnut/exec_runtime.py).
It runs outside the SQLite write transaction. The [tool dispatcher](../src/tools.rs)
renews the lease before applying effects. A saved Lua skill wrote an artifact
with one source. A missing input rolled back a second artifact. Saved reads
and Lua programs recorded successful results and a version hash. The child
rejected excess memory and timed out an infinite loop. A sleeping turn
returned the same artifact on resume without repeating the call.

The child limits string sizes in bytes. Python counts characters for some
limits. See [Monty](monty.md) for the current Python limits and list checks.

## Luna and conversation summaries on 2026-12-12

The [decision engine](../src/decisions.rs) follows the [Python behavior](../walnut/decisions.py).
The local service checked predicates, choices, scores, cached answers, batch
inputs, routing, skill selection and a flagged draft. The sample turn made
five Luna calls and three model calls. The usage totals matched the fixture.
A batch query against the secrets table failed before any input was sent.

With two workers, one response committed while the second request waited.
After terminating the Rust process, editing the source table and expiring
the lease, the resumed worker requested only the unfinished item. It used
the saved text. The same check passed with one worker.

The [model loop](../src/model.rs) summarized history at a configured threshold
and after a simulated context overflow. The fixture rejected the first
summary request as too long. The shortened retry succeeded. Both cases
retained the active request. These checks used loopback services. The [live comparison](#live-model-checks-on-2026-12-12) below covers two small tasks.

## Local tools on 2026-12-12

The [local module](../src/local.rs) ports `read_local`, `search_local`,
`edit_local` and `command` from [Python](../walnut/local.py). Each path
component opens with `O_NOFOLLOW` below the working directory. The
[tool dispatcher](../src/tools.rs) runs file access, approval prompts and
commands outside the write transaction. It records each approval and each
result in an owned transaction. Lua lists of up to eight reads share the
output limit, as in Python.

Process state replaces the Python `Agent` fields. `--review`, `--yolo` and
the ask-before-reads prompt in interactive chat apply only to turns that
the current process started. A resumed turn loses local access. `--yolo`
also grants destructive SQL. The model receives the live clock and the
turn permissions in a final developer message.

A loopback service compared outputs with the Python functions on one tree.
The tree had a symbolic link to a file and a link to a parent directory.
It also had hidden names, `node_modules`, binary data and a CRLF line.
Directory listings, recursive and file searches, context lines and skip
counts matched. A 9000-character file with escapes and emoji matched on a
single read and in a three-item list. A trimmed search matched too. Python
re-encodes a trimmed search without ASCII escapes.

A pseudo-terminal checked approved and declined edits under `--review`.
It also checked a declined command and the ask-before-reads prompt in
plain chat, both approved and declined. `--yolo` created a file, kept an
executable mode and refused an ambiguous match and a symbolic link.
A command reported its exit status and combined output. A command stopped
after 20 seconds.

Approval text uses Rust debug quoting in place of Python `ascii()`. Error
messages for system calls and missing arguments differ in wording. Case
folding uses `to_lowercase`. See the later team checks for delegated reads.

## Public sources on 2026-12-12

The [sources module](../src/sources.rs) ports `search_sources` and
`fetch_source` from [Python](../walnut/sources.py). A fetch resolves the
host, keeps the first public address and pins the connection to it with a
custom ureq resolver. Each redirect repeats the URL, port and address
checks, up to five hops. Requests and searches run outside the write
transaction. The artifact, usage row and result commit together.

A loopback model service returned a search with action sources and URL
annotations. The source list and order matched the Python rules. The run
recorded one `search` usage row. Live fetches of `https://example.com/` and
an HTTP page on sqlite.org that redirects to HTTPS saved text identical to
the Python `fetch` output. Loopback and private addresses, a non-default
port, credentials, FTP and an HTTP 404 returned the Python errors.

A scratch binary outside the repository compared HTML text extraction
and redirect joins with Python on crafted inputs. The inputs included
script and style bodies, comments, quoted `>` in attributes, `<br/>`,
uppercase tags, a bare `<` and trailing text. The outputs matched. The
[entity table](../data/entities.tsv) comes from Python `html.entities.html5`.

The address check is stricter than Python `is_global`. It also rejects
multicast and 6to4. Python decodes `latin-1` as ISO-8859-1 and
`encoding_rs` uses windows-1252. Entities without a final semicolon and
the Windows-1252 numeric replacements stay undecoded. ureq requests gzip
and has a 60-second total timeout. Python has a 15-second timeout for
each socket operation.

## Teams on 2026-12-12

The [team module](../src/team.rs) ports the [Python team runtime](../walnut/team.py)
and the [insights](../walnut/insights.py) it uses. It covers `spawn`,
`delegate`, `wait`, `send`, `publish`, `remember_fact`, `verify_fact`,
`cancel_task` and `consult`, plus budgets, rates, dependencies, events,
subscriptions, evidence, query drafts and the `walnut-rs team` reports.
Workers run on scoped threads, each with its own SQLite connection. A
waiting turn returns without a result. `runtime::run` drains the budget
and drives the turn again, as `Agent.run` does in Python.

Access state now holds the chat turn and a set of child turns. A delegate
inherits local reads only when the parent turn had them and the working
directory still matches the recorded root. Children cannot edit or run
commands.

A threaded loopback service answered parent and child sessions from
scripts. The same scripts ran against both runtimes. A Bash script diffed
tasks, budgets, dependencies, agents, messages, events, facts, reviews,
waits, roots, evidence, results, journal kinds, context rows and usage.
Seven scenarios matched with one worker:

- delegation with a verifier
- every operation, with 13 error paths
- delegated local reads and a refused edit
- a token budget that ran out
- six identical rounds that stopped a stalled child
- nested delegation at depth 2
- a scheduled team agent run by `tick`

With four workers, only the order of messages and events differed. Thirty
`walnut-rs team` commands printed the same output as Python.

Two latent defects surfaced. [Route SQL](../sql/route.sql) failed on string
context values. The `team retire` command needed the schedule tables. The
CLI now prints errors as `Walnut · message`, as Python does.

The Luna stall check runs only on the 12-round cadence or after three repeats, and
the loopback answers never flagged a stall.

## Peers on 2026-12-12

The [peer module](../src/peers.rs) ports linking, sync, cross-workspace
sends, requests, shares and accepts from the [Python team runtime](../walnut/team.py).
Sync opens each linked peer read-only with a 2-second busy timeout. It
checks the peer identity and the reciprocal link, then copies undelivered
outbox items for allowed kinds and recipients. `tick` runs sync before
due team work. A sync error marks the tick as failed.

A Bash script linked two workspaces and ran 31 commands: bad links,
requests, shares of every kind, sync, inbox, accept, a delegated task
that replied across the link, and the outbox reports. The script ran
four times: Python to Python, Rust to Rust, Python to Rust and Rust to
Python. Every pair printed the same output, except the wording of one
missing-file error. Python prints `[Errno 2] No such file or directory`
with the path. Rust prints the operating system message without it.

## Terminal on 2026-12-12

The [terminal module](../src/terminal.rs) and the [chat module](../src/chat.rs)
port the [Python terminal](../walnut/terminal.py). They cover the help page,
TTY tables, the 43 chat commands, prefix matching, Tab completion, line
continuation, the progress line, Markdown answers, approval prompts,
`/model` and Ctrl+C handling. A TTY with a prompt now runs one rich turn
and exits with status 3 when the turn pauses, as Python does. Outside a
TTY, the runtime prints the same progress lines on stderr as Python.

A Python driver ran both runtimes in a pseudo-terminal and rendered the
screen with `pyte`. These comparisons matched, apart from the database
path and timing values:

- 16 chat commands with a Markdown answer, tables, lists and an ambiguous
  prefix
- 20 steps with SQL undo, local read approval, `/files`, schedules,
  `/spawn`, `/wait`, `/tree`, `/agents`, line continuation and Ctrl+C
- a one-shot prompt and Ctrl+C during a slow model call, in chat and in
  one-shot mode
- `--help` and seven CLI tables at widths 50, 90 and 120

### Terminal follow-up on 2026-12-12

I used pseudo-terminals and a loopback model service with temporary
databases. The model menu accepts arrow keys and numbers. Enter confirms
the choice. Cancelling at the effort prompt left both settings unchanged.
Slash commands offer an inline suggestion and Tab completion. The Rust
editor shows one suggestion at a time. Python can list several.

At widths of 40 and 100 columns the renderer kept bold and code styles
inside a table with Unicode text. I checked SQL and Python code blocks
with and without color. The Rust renderer uses Syntect. It leaves large
blocks, long lines and unknown languages uncolored. The color palette
differs from Rich. The approval answer stays visible. Worker hints use
the native command name.

I interrupted a SQL batch after a write, a Monty calculation and an
approved sleep command. Each process returned 130 and released the lease.
A new process resumed each turn. The SQL write appeared once. The Python
call returned the expected sum. The command retained an error result.
See the [interruption model](formal-verification.md#native-interruption-model).

### Additional compatibility checks on 2026-12-12

- An update, deletion and insertion in one batch produced three undo
  statements. SQLite's `quote()` truncated text with embedded zero bytes.
  The [undo triggers](../src/undo.rs) now use a blob literal cast to text
  for those values. Rust and Python both restored the original bytes from
  new journal entries. Existing truncated entries cannot recover lost text.
- The [scheduler](../src/schedule.rs) accepted attached values for
  `--calendar`, `--zone` and `--every`. Python and Rust printed identical
  schedules for a weekly job, an interval job and a literal option after
  `--`.
- A prompt starting with `remember` reached the loopback model. The
  [recovery prototype](rust-recovery.md) still recognizes its original
  workspace path and JSON argument pair.

## Behavior, latency and usage on 2026-12-12

Each run used a new workspace and a loopback model service. No provider
received data. Times come from an x86-64 Linux host with the release
build, 15 runs each.

| Command | Python with `uv run` | Python virtual environment | Walnut RS |
|---|---:|---:|---:|
| `--help` | 136 ms, 33 MB | 123 ms, 33 MB | 1.5 ms, 11 MB |
| `sql SELECT 1` | 135 ms, 35 MB | 121 ms, 35 MB | 2.5 ms, 11 MB |
| `config` | 133 ms, 35 MB | 121 ms, 35 MB | 2.6 ms, 11 MB |
| `sessions` | 134 ms, 35 MB | 121 ms, 35 MB | 2.2 ms, 11 MB |
| `team tree` | 133 ms, 35 MB | 120 ms, 35 MB | 2.4 ms, 11 MB |
| Turn with five SQL calls | 278 ms | 263 ms | 121 ms |

The table shows median wall time and peak resident memory. The turn
time includes six loopback responses and every SQLite commit. With a
real provider, model latency dominates the turn, so these savings
matter most for CLI commands, workers and team scheduling.

Before the switch to Monty, I compared behavior and usage through the parsed `/responses` and
`/decisions` bodies, not only the resulting tables. Token usage depends
on these inputs. The comparison covered one turn with compaction, six
team scenarios with and without Luna, and three chat scenarios. Every
scenario sent the same number of requests. The request text matched
except where it names the program: `walnut-rs` replaces `uv run walnut`.
That version sent 0.1% to 0.3% less text. Monty changed the tool schema and instructions.

The comparison found defects that table checks had missed. Commit
37b43f0 fixed them:

- The prompt, tool description and compaction request came from an
  older Python version.
- The session start line used the current UTC time on every call. This
  also changed the cached prompt prefix each minute.
- Context, mail, review drafts and progress evidence used compact JSON
  instead of Python formatting. Review evidence was a string and in the
  wrong order.
- The Luna progress judge never ran for assignments.
- The Lua `schedule` operation was missing.
- Later chat turns lost an approved local read grant in the journal.

The program name in prompts remains an open choice. Change it when the
native executable gets its final name.

## Packaging on 2026-12-12

Install the native executable from the repository root:

```sh
cargo install --locked --path . --root "$HOME/.local"
```

The command installs `walnut-rs`. The release profile strips symbols
and uses link-time optimization, so the x86-64 executable is 11.8 MB
instead of 16.2 MB. A release build takes about 105 seconds. Startup
time did not change.

The executable links only `libc`, `libm` and `libgcc_s`. It embeds the
prompt, SQL files, HTML entities, SQLite and Lua. TLS uses compiled-in
WebPKI roots, so it needs no system certificate store. It reads time zone
data from `/usr/share/zoneinfo` and `/etc/localtime`.

A `bwrap` root without Python or a shell checked the installed file.
The root held only system libraries, time zone data, the executable and
a work folder. These commands passed against a loopback model service:
`--help`, owner SQL, CSV import, a model turn with a Lua child process,
`schedule`, `schedules`, `tick`, `team tree` and `backup`. `strace`
showed no process starts except the executable itself.

The check found one defect. Output to a closed pipe, such as
`walnut-rs --help | head -3`, made Rust panic. The executable now
restores the default `SIGPIPE` action and exits with status 141.

Open questions: Which other targets need release builds, for example
ARM64 Linux and macOS?

On 2026-12-13 the Cargo package and executable became `walnut`. Rust is
the only runtime, so the suffix no longer told two programs apart.
Prompts, hints, docs and the systemd unit now say `walnut`.

## Lean, Anneal and trusted dependencies on 2026-12-12

[Grants.lean](../formal/lean/Grants.lean) models `local::grants` in
[local.rs](../src/local.rs). The `files` permission stands for `local`.
Lean 4.36.0 checks five theorems:

- A turn without an owner loses `local`, `review`, `yolo` and `ask`.
- `yolo` survives only when this process also holds `yolo`.
- `destructive` comes from the log, or from `yolo` in an owned turn.
- Only an interactive chat turn adds `ask`.
- The function adds no permission other than `destructive` and `ask`.

Run `lean formal/lean/Grants.lean`. The command prints nothing on success.
A changed theorem with a false claim failed as expected. The model does
not check the SQL that reads the logged permissions.

The first evaluation used only the documentation. A later run used
[cargo-anneal 0.2.0-alpha.18](https://crates.io/crates/cargo-anneal/0.2.0-alpha.18)
with the [published Linux archive](https://github.com/google/anneal/releases/tag/anneal-toolchain-f0489d845663-6f5c841a7b2cddad).
Its SHA-256 digest matched the package manifest. This path needs no Nix.

Anneal verified [automatic](../src/approval.rs) as a standalone crate.
The program returns true exactly when the turn is owned, the grant was
logged and the process enables automatic approval. All eight combinations
are covered. Kernel replay checked 2,025 declarations with zero unfinished
proofs. The only reported axiom was propositional extensionality.
The receipt reported no taint and Linux bubblewrap containment.
A temporary version that ignored the process flag failed at
`true true false`. See the [reproduction commands](../formal/README.md#verify-the-automatic-approval-decision).

The verifier assumes faithful compiler capture, the experimental
pointer-free semantics, the Lean kernel and an intact build environment.
The larger grant calculation remains a model proof. This result excludes
the rest of Walnut and all dependencies.

Trusted code outside this crate:

- 21 direct crates and 139 crates in total (`cargo tree -e normal`).
- Bundled C: SQLite 3.55.0 (`libsqlite3-sys` 0.41.0), Lua 5.4.9
  (`lua-src` 551.1.1 through `mlua` with `lua54`) and AWS-LC
  (`aws-lc-sys` 0.48.0 through `aws-lc-rs` 1.20.0 for `rustls` in `ureq`).
- `unsafe` in this crate: the `SIGPIPE` reset in [main.rs](../src/main.rs)
  and `sqlite3_complete` in [sandbox.rs](../src/sandbox.rs).
- System: `libc`, `libm`, `libgcc_s` and time zone files.

Open question. Which additional runtime decisions justify separate
implementation proofs?

## Recovery and compatibility review on 2026-12-12

The [runtime](../src/runtime.rs) now checks whether a failing statement
ended the outer transaction. If it did, a new immediate transaction must
renew the lease before writing the error. A duplicate-key rollback left
no fact behind and recorded a failure for the saved SQL program.
The runtime commits the skill snapshot before executing it.

Missing code, malformed arguments and mixed Lua request lists returned
journal errors. The next tool ran in each case. Lua lists of ordinary
strings returned data. SQL trailing comments and empty statements preserved
the preceding result. Read limits counted Unicode characters.

[Calendar recall](../sql/recall-period.sql) matched Python on 15 date windows
around both daylight-saving transitions in Zagreb and a December day.
A named agent session called `team-blue` resumed normally. Numeric team
task IDs remain reserved. A loopback model issued the same SQL update under
four permission settings. The default and a resumed automatic grant denied
the update. Explicit destructive permission and a new automatic grant allowed it.

The [Monty implementation](monty.md) supersedes the earlier Lua default
and the earlier distribution measurements. The model now receives
`python`, `reads`, `sql` and `skill`. The 2026-12-13 build converts a limited subset of older Lua programs.

## Release follow-up on 2026-12-12

I compared the [native run command](../src/run.rs) with the
[Python command](../walnut/run.py) on disposable workspaces. All 13
cases matched on exit code, parsed JSON and standard error. The checks
covered attached option values, invalid and reserved sessions, missing
values, conflicting formats, resume restrictions and the option delimiter.
For generated session IDs I checked the UUID version instead of equality.

I timed ten separate processes per executable with a different missing
database path for each invocation of `sql 'SELECT 1'`. Median wall time
was 149.8 ms for `.venv/bin/walnut` and 22.6 ms for the locked Rust
release. This includes database creation. The earlier 2.5 ms Rust
measurement is closer to the result for an existing workspace. After one
initialization run per executable, ten more runs on the same path took
a median of 125.8 ms in Python and 2.7 ms in Rust.

## Release after terminal changes on 2026-12-12

The locked x86-64 Linux release is 21,761,536 bytes. It links to libc,
libm and libgcc_s. I repeated the isolated Monty turn, the terminal
checks, interruption and recovery, undo, scheduling, the two-cycle worker
and 13 command comparisons with this executable. The interrupted Python
sum returned 4499998500000 after recovery. The SQL batch produced one
memory entry. The approved local command retained its interruption result.

## Authenticated HTTPS on 2026-12-12

The [native TLS configuration](../src/tls.rs) uses built-in roots unless
the process supplies a nonempty `SSL_CERT_FILE`. The override applies
to the model client, public sources and webhooks. It replaces the roots
for this process. Do not select a trust file from a model response.

I started a loopback HTTPS receiver with a temporary authority and a
server certificate for 127.0.0.1. The [webhook client](../src/outbox.rs)
rejected the untrusted certificate and an empty trust list. With the
temporary authority configured, the receiver read the dummy secret in
the header and JSON body, the original Unicode text and the stored
idempotency key. A conflicting key from the payload had no effect.
The receiver acquired an immediate write transaction during delivery.

The successful row had three attempts and no error. A second delivery
pass skipped it. An unapproved host failed before delivery. A separate
run allowed the second host but supplied a mismatched certificate name.
That request failed too. The dummy secret stayed out of diagnostics
and the stored outbox rows. No external webhook received a request.

## Live model checks on 2026-12-12

I used new databases with default routing and no local access. The
[native client](../src/model.rs) sent a synthetic calculation to the
configured provider. The model chose one Python call for the sum of
squares from 1 through 137. The journal and final answer both contained
866525. The debug build took 5.73 seconds and reported 1,755 tokens,
two main model calls and one Luna call.

I also generated 47 workbook rows. Row `i` had `37*i + 11` cents.
Every third row was open and all other rows were paid. After each
runtime imported the workbook I asked for a single SQL query to total
paid cents. Both returned 28768 and recorded one tool result.

| Runtime | Wall time | Tokens | Model calls | Luna calls |
| --- | ---: | ---: | ---: | ---: |
| Python virtual environment | 3.33 s | 1,730 | 2 | 1 |
| Native debug build | 2.33 s | 1,787 | 2 | 1 |

These are single observations. They do not establish a speed or cost
advantage. The workbook contained synthetic data only. This check
excluded the larger finance benchmark and external delivery.

A separate loopback run used Monty to delegate two tasks and request
verification. All three child sessions calculated 55 in Monty. The
parent reported three completed agents and eight total model calls.

## Installation and benchmark follow-up on 2026-12-13

The 2026-12-12 locked release measured 21,777,536 bytes on x86-64 Linux.
A temporary Cargo installation matched the release byte for byte.
With that temporary home, `systemd-analyze --user verify` accepted the
[native service and timer](../adapters/systemd/README.md). The installed
`tick` ran with an empty executable search path. The timer stayed disabled.

I initialized a Python workspace with a custom skill, a fact and a completed
conversation. The installed native command imported five example files
and exported each byte for byte. Python and Rust printed identical config,
sessions, usage, log, artifact list, provenance, team tree and SQL output.
Python reopened the original and the native backup. Both passed SQLite
integrity and foreign key checks and kept the original data.

The [benchmark runner](../benchmark/README.md#compare-the-native-and-python-runtimes)
now accepts a native binary. The [worker](../benchmark/worker.py) keeps
the same read-only source tree, private writable state and network
restrictions for both runtimes. The [broker client](../src/benchmark.rs)
multiplexes calls over one inherited socket. This feature is opt-in.

I ran the [finance case](../benchmark/finance.md) with synthetic model
replies. Each runtime completed all 18 trials across three repetitions.
The same broker supplied token counts and the same files to both
runtimes. Each trial started with a fresh workspace. Timings exclude
process startup, workspace initialization and post-run scoring.

| Mode | Python median | Rust release median | Calls per trial | Synthetic tokens |
| --- | ---: | ---: | ---: | ---: |
| Solo | 253 ms | 60 ms | 3 | 230 |
| Natural | 240 ms | 56 ms | 3 | 230 |
| Team | 989 ms | 292 ms | 13 | 930 |
| Shared | 1,020 ms | 268 ms | 13 | 930 |
| Independent | 990 ms | 292 ms | 13 | 930 |
| Pooled | 1,005 ms | 249 ms | 13 | 930 |

Both manifests recorded the same snapshot digest,
`683bad2f8c56f65ff73a208de8adf55d1c45129de19a85f6fe066bf1f538befb`.
All 18 result pairs agreed on answers, assignments, evidence hashes,
usage, message counts and validity. For the comparison I ignored elapsed
time, sorted concurrent calls and compared read hashes without the
database-specific turn numbers.

The native worker also passed solo, natural and team probes for
coordination, parallel work and the roadmap. A one-call limit stopped
the finance probe with an invalid result and one journaled call.
The synthetic probes check execution. They do not measure financial
reasoning, live latency or provider costs. How does the finance score
change when a live model chooses the tools and delegation strategy?

On 2026-12-13 I repeated the four Lean checks and the
[Anneal check](../formal/README.md#verify-the-automatic-approval-decision).
The verified source digest still matched. The receipt reported no taint
reasons and no unfinished proofs. It covers the approval function alone.

I rebuilt and installed the standard release after the benchmark runs.
It rejected the benchmark entry point. The native scheduler and Monty
calculation ran with no Python on the executable search path. Python
reopened a native backup of the example workbook and counted 47 claims
totaling 10,195.15 euros. SQLite reported a clean integrity check.

## Private workspace trial on 2026-12-13

I made a local SQLite backup and ran the native executable as `walnut`
with a private home directory. I used no model key or live delivery.
Sessions, configuration, usage, owner SQL, log, backup and undo succeeded.
A seeded [Monty](monty.md) script wrote one memory row and paused.
I removed the trial wakeup to simulate its expiry. A fresh process
returned 42 from the earlier query. Undo removed the trial row.
SQLite integrity checks passed on the copy and its backup. All 780 prior
journal entries matched. Only one old skill changed. Its body matched
the old built-in Python instructions. This workspace had no Lua programs.

The [native build](../Cargo.toml) no longer includes Lua. A separate
fixture converted a literal request with nested inputs. The Python
reference CLI keeps its original dependencies. How many custom Lua
programs in other workspaces require manual conversion?
