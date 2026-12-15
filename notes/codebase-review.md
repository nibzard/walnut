# Walnut codebase review

Research date 2026-12-15. The baseline was the working tree on `498e50f`
with uncommitted changes. Comparisons used `HEAD` and the tags `v0.1.0`
and `v0.2.0`. No product code changed.

## Status after remediation

Another session fixed the items below later on 2026-12-15 and recorded
its checks in [remediation.md](remediation.md). An
[independent run](remediation.md#independent-check-on-2026-12-15) on the
same day confirms each of the eight fixed items with the executable. It
found two defects in the fixes, and both are now corrected:

- Item 1: `SCHEMA_VERSION` is 14. Version 12 restored the upgrade, and
  version 13 added the constraint checks. [store.rs:186](../src/store.rs#L186)
  upgrades an older database in one transaction and rejects a newer
  version with a clear message.
- Item 2: the upgrade drops the two views before `schema.sql` creates
  them again.
- Item 3: `seed()` reads the hashes in `sql/previous-defaults.json`. The
  list held 8 entries and missed 16 old bodies from six development
  commits. It now holds 24 entries, and version 14 applies it.
- Item 4: [lifecycle.rs:125](../src/team/lifecycle.rs#L125) replaces the
  boolean with a `Phase`. A finished answer survives above the limit and
  records a `budget.overrun` event. A missing review stops the task with
  a pointer to the draft in the journal. An isolated task discarded the
  branch with the draft. The [task worker](../src/team.rs) now keeps the
  draft in the main journal.
- Item 5: `compile_rustc` waits 30 seconds through `runtime::wait_child`.
  `wasm_compile` is no longer in the plain `apply()` list.
- Item 6: a cleanup command in [wasm/cli.rs:30](../src/wasm/cli.rs#L30)
  removes unreferenced blobs. The cleanup is manual.
- Item 7: the token equivalent uses `i128` arithmetic and rejects a value
  that is too large.
- Item 8: `ranking.py` reads the term rules from `sql/terms.txt`.
- Item 9: unchanged, by design.

## How the review ran

- A `/code-review` run at the `max` level started six finder agents. Four
  finished: a line-by-line scan, a removed-behavior audit, a language
  check, and a wrapper and adapter check.
- Two finders stopped early on API rate-limit errors (HTTP 429): the
  cross-file tracer and the conventions check for `AGENTS.md`. The
  coordinator stopped on the same error, so the verify pass did not run.
- A later pass read each claim in the code and compared it with `HEAD`
  and the tags. That pass did not run the executable. The finders ran
  the release executable on assembled databases and on a copy of
  `~/.walnut.db`.
- Each item has one status. *Confirmed* means that the code shows the
  mechanism. *Refuted* means that the code contradicts the claim.
  *Reported* means a finder claim without a second check.

## Defects in the working tree

### 1. A database from a release gets no new schema, views, or seeds

Location: [store.rs:59](../src/store.rs#L59) and
[store.rs:151](../src/store.rs#L151).

`SCHEMA_VERSION` is 1. It was 1 in `v0.1.0`, 9 in `v0.2.0`, and 11 at
`HEAD`. `open_path` runs `schema.sql`, `workspace.sql`, and `seed()` only
when `user_version` is below 1. The upgrade block that `HEAD` had is gone
(`HEAD:src/store.rs:237-267`). It created `_recall`, added six columns
through `pragma_table_info` checks, and refreshed two views. The code
still reads and writes those columns
([outbox.rs:112](../src/outbox.rs#L112),
[replay.rs:541](../src/replay.rs#L541),
[wasm/cli.rs:139](../src/wasm/cli.rs#L139)).

Consequences:

- One finder ran the new build on a copy of `~/.walnut.db`. A read of
  that copy shows version 10. `_replay_examples` still lists `'cpython'`,
  and `_verified_programs` still lists `'lua'` and `'cpython'`.
- Reported: the same copy keeps the old skill text for `python`.
  `exec({language:"skill",code:"python"})` then fails with "needs exactly
  one executable section".
- Reported: a `v0.2.0` database does not get the `local_files` and
  `database_inventory` skills.
- Reported: on a `v0.2.0` database, the replay of a logged CPython call
  gives an opaque WAT parse error. A verified `cpython` proposal gives
  "unknown language" and not "stale verified skill".
- Reported: a database last opened by an early build can lack columns
  that `wasm::sync_registry` selects, so `store::open()` fails for each
  command.
- Any later column or seed also does not reach an existing database,
  because versions 2 to 11 all pass the check.

Status: confirmed in code. Four finders report it.

Suggested fix: set the version above 11. Keep the `CREATE ... IF NOT
EXISTS` statements, the column guards, and the view refresh. If older
databases are no longer supported, reject them with a clear message.

Open question: is the end of upgrade support intentional? `AGENTS.md`
says "Preserve existing data". The `ohya` memory holds no decision on
this (searched on 2026-12-15).

### 2. Existing databases keep old view definitions

Location: [schema.sql:178](../sql/schema.sql#L178).

`HEAD` ran `DROP VIEW IF EXISTS` and then `CREATE VIEW` for
`_replay_examples` and `_verified_programs` (`HEAD:sql/schema.sql:183-189`).
The working tree uses `CREATE VIEW IF NOT EXISTS`, which cannot replace a
view. Status: confirmed in code. This item shows after item 1 is fixed.
Suggested fix: restore the `DROP VIEW` before each `CREATE VIEW`.

### 3. Shipped skill text and the default soul no longer update

Location: [store.rs:86](../src/store.rs#L86).

`HEAD` updated a skill body only when its digest matched the previously
shipped body, so user edits survived (`HEAD:src/store.rs:154`). It also
replaced the previous default soul with a guard (`HEAD:src/store.rs:177`).
`seed()` now inserts each skill once per name and inserts the soul only
into an empty table. Status: confirmed in code. This item shows after
item 1 is fixed. Open question: is this a decision or a defect?

### 4. A budget check can discard a finished answer

Location: [runtime.rs:406](../src/runtime.rs#L406),
[runtime.rs:223](../src/runtime.rs#L223), and
[team.rs:848](../src/team.rs#L848).

`finish()` writes the `end` row and then calls `team::check` with
`finishing=true`. The check returns `Stop` when the shared budget is above
`max_tokens`. Each model response adds to the budget
([model.rs:261](../src/model.rs#L261)), so the last response or the
review can cross the limit. On the review path, `step()` calls the check
with `finishing=false`, so a task at exactly `max_tokens` stops there.
`HEAD` had no check at the end of a turn.

The [current runtime checks](current-runtime-checks.md#release-verification-on-2026-12-15)
record the same results: "At 110, the required review could not start. At
119, the reviewed answer exceeded the budget and the task failed." So this
is known behavior. The finders add that the model tokens are spent and
the answer is lost.

Status: the mechanism is confirmed in code up to the `Stop`. Two finders
report that the task is then marked `failed`. That path was not traced.

Open question: keep a finished answer when the total goes over the limit?
Suggested fix from the finders: do not call the check in `finish()`, or
pass `finishing=true` on the review path.

## Older defects, also at `HEAD`

### 5. `rustc` runs with no timeout inside a write transaction

Location: [compile.rs:1084](../src/wasm/compile.rs#L1084), called from
[tools.rs:313](../src/tools.rs#L313).

`wasm_compile` goes directly into `apply()` under `runtime::owned`. It
does not go through the grant path at
[tools.rs:307](../src/tools.rs#L307). `accelerate_skill` then calls
`compile_candidate`, which calls `compile_rustc` for `language: "rust"`.
That function runs `rustc` with `.output()?` and no deadline. Reported: a
model or a saved skill with a `rust` section can supply the source.

Status: confirmed in code. Reported effect: the lease stops renewing, and
a concurrent `walnut worker` gets `SQLITE_BUSY` or steals the session.

Suggested fix: compile before the transaction, add a kill timeout like
`runtime::wait_child`, and gate the operation behind the `local` grant.

### 6. No garbage collection for `fs_blobs`

Location: [owner.rs:183](../src/owner.rs#L183).

Only the undo path deletes blob rows. `fs rm` and `fs_delete` remove the
entry only (reported location: `wasm/vfs.rs:160`). Status: confirmed in
code. Reported: a task that rewrites a 1 MiB file 200 times with new
content leaves 200 blob rows. The 64 MiB limit in `populate_dir` counts
only files that an entry references. Suggested fix: after a delete, remove
each blob that no entry references.

### 7. `max_cents` can overflow `i64`

Location: [team.rs:258](../src/team.rs#L258) (`HEAD:src/team.rs:259`).

`max_cents` has no upper bound when `team_max_cents` is 0. A value near
the `i64` limit makes `cents * 1_000_000` overflow. The result is a
negative `max_tokens`, and each later `spawn` on that budget fails.
Status: confirmed in code. The trigger needs an unusual value, so the
risk is low. Suggested fix: use `checked_mul`, or set a ceiling for
`max_cents`.

### 8. `benchmark/ranking.py` fails on each run

Location: [ranking.py:107](../benchmark/ranking.py#L107).

The regular expression looks for `let stop = "..."` in `src/chat.rs`. That
line is absent at `HEAD` and in the working tree. The stop list is now
`static STOP` at [chat.rs:1298](../src/chat.rs#L1298). `rules()` then
raises `RuntimeError("could not read the term rule from src/chat.rs")`.
Status: confirmed in code, and one finder ran the regular expression. It
is the only benchmark with a confirmed broken run path. Suggested fix:
read the stop list from a shared file instead of the source.

## A recorded decision

### 9. `--attach` files are not in the reply

Location: [run.rs:144](../src/run.rs#L144).

The reply lists only artifacts with a `turn_id`. An attachment has none
([artifact.rs:297](../src/artifact.rs#L297)), so
`walnut run --attach data.csv "..."` returns `artifacts: []`. Status:
confirmed in code, and by design. [learnings.md](../learnings.md) records
"Keep import output out of the structured response", and the
[command review](cli-review.md) says that the output lists artifacts from
the parent and from successful children. Remaining concern from one
finder: a script cannot learn the table name of the attachment from the
reply.

## Refuted claims

- `src/schedule.rs:61` leaves `_schedules.error` and `_jobs.attempts`
  missing. One finder rated this high. `v0.1.0`, `v0.2.0`, and `HEAD` all
  add these columns in `install_in` immediately after `sql/schedule.sql`
  creates the tables. No database from a release has the tables without
  the columns. The reproduction used a database assembled from the schema
  files. The removal of the loop is safe.
- `no such table: _recall` on a `v0.1.0` database. Two finders used this
  as a failure scenario. `v0.1.0` creates `_recall` in its own version
  block (`v0.1.0:src/store.rs:225`), also on a new database. The assembled
  test database did not run that block.

## Checked without a finding

The finders checked these items and found no defect.

- String slices in `main.rs`, `chat.rs`, `run.rs`, `udf.rs`, and
  `sources.rs` end on ASCII boundaries.
- `Stop` implements `Error`, and each caller catches it with
  `e.is::<Stop>()`. `operation()` and `fields()` validate JSON before they
  extract fields.
- Deferred `fs_blobs` deletes in `owner::undo` restore the state before
  the turn. Blob row IDs are reused only after a journaled delete.
- `walnut tick`, `schedules`, and `cancel-schedule` still route in
  `main.rs:123`. The systemd unit keeps working.
- Chat `/help` lists all 47 old commands plus `/attach`.
- The `remember` command, the `sql` tool alias, `'reflect'`,
  `kind='host'`, and `_helpers` have no remaining reader or writer.
  `_monty` and `_legacy_skills` have no readers, and the old tables stay.
- The `consult` team operation is still handled before the `OPERATIONS`
  arm, and the documents agree with the code.
- No `lua` or `cpython` language string remains in `src/` or `sql/`.
  `cpython::run_direct` is still reachable through the `python` branch of
  `run_in_branch` and through `replay_logged`.
- `schedule.rs:291-296`: `worker --once EXTRA` and `schedule list EXTRA`
  give an error, and `schedule --help` prints the usage.
- `decisions.rs:321`: the 6,000 character limit and the last 3,000
  characters count the same units. The cache key and the reviewer payload
  use the same draft. The decision cache uses `(model, question, input)`
  on insert and on lookup.
- Each path that executes a tool passes `team::check` at
  `runtime.rs:213` or `runtime.rs:296`.
- `run.rs`: `--attach` with `--resume` gives an error. File input comes
  before `BEGIN IMMEDIATE`, and `start_in` makes no network call.
- No trigger exists for these: `busy_handler` state, `PRAGMA journal_mode`
  and `foreign_keys` outside transactions, nested `BEGIN IMMEDIATE`, the
  `_recall` row ID, `STRICT` number affinity, `unixepoch(date,'utc')` in
  `recall-period.sql`, and the bound in the `mcp.rs` URL decode.
- Python benchmarks use no `shell=True` and stop child process groups.
- `Query` and `Transaction`: no call site passes a `Transaction` as a
  `&mut Connection` into a new transaction. `replay_logged` leaves no
  `owner="replay"` transaction open.
- The UDF registry attaches once per connection, and `sync_registry` only
  reads.
- `SQLITE_DBCONFIG_ENABLE_TRIGGER=0` does not disable TEMP triggers on
  SQLite 3.45, so undo journaling works.
- The outbox lease is one atomic `UPDATE ... RETURNING`, and HTTP runs in
  autocommit.
- MCP JSON-RPC: `->>` returns integers, IDs are sequential for each
  client, and notifications are skipped.
- Apart from `rustc`, no `std::fs` or `Command` call outside `local.rs`
  touches user paths without owner context.
- The Wasmtime feature changes in `Cargo.toml` match the code. It uses
  the `wat` crate and no component API.

## Simplifications

The finders proposed no new simplification. They checked the removals in
the working tree and report them as clean (see above). The conventions
finder, which examined dead code, did not finish. Its last note says that
no code writes `kind='host'` now. No such filter remains in `src/` or
`sql/`.

## Gaps and open questions

- The cross-file tracer did not finish. It stopped when it started to
  check the cache key of `decisions::review`.
- The conventions check for `AGENTS.md` did not finish.
- The verify pass did not run. Each claim got one read in the code, and
  nobody ran the executable a second time.
- Two reported defects came from databases assembled from schema files.
  Such files never run the upgrade loops of a release. Check the upgrade
  path of each release before you trust that kind of reproduction.
- A `max` review starts many parallel agents. On 2026-12-15, the API rate
  limit stopped three of them.
- The review left three decisions open: upgrade support for older
  databases (item 1), a finished answer above the budget limit (item 4),
  and the seed updates (item 3). The remediation resolved all three.
- The checks in `remediation.md` came from the session that made the
  changes. An [independent run](remediation.md#independent-check-on-2026-12-15)
  then repeated the workspace, budget, compilation, cost limit, blob
  cleanup, formal, and offline checks. It did not repeat the permission,
  Git, job, and export checks.
- Two questions from that run are now decisions. See
  [Decisions](remediation.md#decisions). A deadline still ends the task in
  every phase, and the draft stays in the journal. The upgrade keeps a
  retired skill row.

## Test files

`/tmp/walreview` held assembled test databases and a copy of
`~/.walnut.db`. The directory was deleted on 2026-12-15.

`/tmp/walcheck` held the private builds and the disposable copies of the
independent run. The session deleted each copy after its check and removed
the builds on the same day. Only the check scripts and logs remain there.
