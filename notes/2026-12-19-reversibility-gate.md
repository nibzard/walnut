# Gate on reversibility

Research date: 2026-12-19. Sources: recommendation 1 of the
[recommendations](2026-12-18-walnut-recommendations.md) as commit
`d2f1c44` holds it, and the [bug fixes](2026-12-19-review-bug-fixes.md)
of the same day. I ran each statement on the build of `9a33f49`
(sha256 `f8fda7ba`) and on the build with this change (sha256
`a6591809`).

## Rule

**Before.** A turn without `--allow-destructive` permitted an `INSERT`
and a `CREATE`. The sandbox refused an `UPDATE`, a `DELETE`, a `DROP`,
and an `ALTER` by the name of the statement. Python refused the same
statements before the sandbox, with "SQL write denied by capability
policy". The model then asked for the flag. Only a new process with the
flag continues the chat with the grant.

**After.** A change needs the grant only when it has no inverse. After
each statement of the model, the sandbox compares the tables that
changed with the tables that have an inverse in `_undo`.

| Result of the statement | Without the grant | With the grant |
| --- | --- | --- |
| Each change has an inverse | the change stays | the change stays |
| A table changed and has no inverse | the batch rolls back with `cannot change rows of TABLE: the change has no undo. Start a new turn with --allow-destructive` | the change stays, and the result ends with `(not undoable: TABLE)` |

The `sql` tool prints an error of a batch as `error: batch rolled back:
MESSAGE`. Webhook requests, the outbox, and local files do not change.
They keep their prompts and their flags.

## Results in a turn without the grant

**The `sql` tool.** The workspace has `p(id INTEGER PRIMARY KEY, v
TEXT)` with the rows `(1,'one')` and `(2,'two')`, the view `pv`, and
the index `p_v`. The last column lists the journal rows of
turn 2. `walnut undo` runs them in reverse order. After the undo, `_undo`
is empty.

| Statement | Build `9a33f49` | This change |
| --- | --- | --- |
| `UPDATE p SET v = 'ONE' WHERE id = 1` | `this turn needs --allow-destructive permission` | ok; `UPDATE "p" SET "id" = 1, "v" = 'one', rowid = 1 WHERE rowid = 1` |
| `DELETE FROM p WHERE id = 1` | `cannot delete rows from p. Start a new turn with --allow-destructive` | ok; `INSERT INTO "p" (rowid, "id", "v") VALUES (1,1,'one')` |
| `DROP TABLE p` | `cannot drop table p. Start a new turn with --allow-destructive` | ok, 0 rows changed; the two rows, `CREATE INDEX p_v ON p(v)`, then `CREATE TABLE p(…)` |
| `DROP VIEW pv` | `cannot drop view pv. Start a new turn with --allow-destructive` | ok; `CREATE VIEW pv AS SELECT id, v FROM p WHERE id = 1` |
| `DROP INDEX p_v` | `cannot drop index p_v. Start a new turn with --allow-destructive` | ok; `CREATE INDEX p_v ON p(v)` |
| `ALTER TABLE p ADD COLUMN n TEXT` | `cannot alter table p. Start a new turn with --allow-destructive` | ok; `ALTER TABLE "p" DROP COLUMN "n"` |
| `ALTER TABLE p RENAME TO q` | `cannot alter table p. Start a new turn with --allow-destructive` | ok; `ALTER TABLE "q" RENAME TO "p"` |

**Python, through `host('sql', …)`.**

| Statement | Build `9a33f49` | This change |
| --- | --- | --- |
| `DELETE`, `DROP TABLE`, `ALTER TABLE` | policy denial, fatal | ok, with an inverse |
| `UPDATE` | `this turn needs --allow-destructive permission` | ok, with an inverse |
| `REPLACE` with a conflict on the key | `cannot delete rows from diary. Start a new turn with --allow-destructive` | ok, with an inverse |
| `INSERT OR REPLACE`, `REPLACE INTO`, an upsert, an insert that fires a trigger or a foreign key action | one message for each form | ok, with an inverse for each changed row |
| `CREATE TABLE` | `ok, 1 rows changed` | `ok, 0 rows changed` |

SQLite counts no changed rows for a `CREATE` statement. The old build
wrote the journal row of the statement before it read the count. Thus
it reported the journal insert as one changed row. The new code reads
the count first. This answers the open question of the bug fixes about
the count after a `CREATE`.

**The other effects do not change.** `ANALYZE`, `REINDEX`, a
transaction, a trigger, and a write to a table with a name that starts
with `_` get the same refusals. A row change of a table without a key
fails with `undo cannot track this table; add a primary key`, also with
the grant.

## What still needs the grant

| Change | Message without the grant |
| --- | --- |
| `ALTER TABLE … DROP COLUMN` | `cannot drop a column from TABLE. The column data has no undo. Copy the other columns into a new table, or start a new turn with --allow-destructive` |
| A change of `sqlite_sequence` or of a shadow table | `cannot change rows of TABLE: the change has no undo. Start a new turn with --allow-destructive` |
| `DROP TABLE` on a virtual table | `sql` tool: `cannot drop the virtual table NAME. The drop has no undo. Start a new turn with --allow-destructive`. Python and a guest: `SQL write denied by capability policy. Start a new turn with --allow-destructive` |
| A row of an external-content or of a contentless full-text search table | `cannot change rows of TABLE: the change has no undo. Start a new turn with --allow-destructive` |
| A merge of a branch that changes or removes data of a virtual table unit | `branch merge changes or removes data in NAME; this turn needs --allow-destructive permission` |

A unit is a virtual table with its shadow tables. An insert into a
contentless table with `contentless_delete=1` has an inverse. It needs
no grant.

With the grant, a dropped virtual table removes the journal rows of the
same turn that target it. Thus `walnut undo` does not fail on a table
that no longer exists.

## How the sandbox finds the inverse

1. The authorizer reads the statement when SQLite prepares it. It
   records a plan: the tables the statement changes, the tables it
   drops, the views, indexes, and triggers it drops, the tables it
   alters, and the virtual tables it drops.
2. Before the statement runs, the sandbox writes to a temporary stage.
   It writes the rows and the definition of each dropped table, the
   `CREATE` statement of each dropped view, index, and trigger, and the
   column list of each altered table. It copies each full-text search
   table that needs the snapshot path.
3. It installs a temporary trigger for `INSERT`, `UPDATE`, and `DELETE`
   on each ordinary table that the statement changes. A trigger writes
   one inverse row into `_undo` for each changed row.
4. The statement runs.
5. After the statement, the sandbox records the inverse of each change
   of a full-text search table. Then it copies the stage into `_undo`.
6. The sandbox compares the plan with `_undo`. A changed table without
   an inverse stops the batch, unless the turn has the grant.
7. If a statement fails, the batch rolls back with its journal rows.
   A later effect of the same turn gets its own inverse.

The triggers of step 3 are removed before a statement that alters a
table. An `ALTER TABLE` gets its inverse from the column list instead.

## Full-text search tables

The full-text search extension fts5 has no trigger support and no
primary key that SQLite reports. The sandbox uses two paths for a
regular fts5 table.

| Statement | Path | Inverse |
| --- | --- | --- |
| An `INSERT` as the first table of the statement, with no update or delete of the same table | direct: the sandbox reads the largest rowid before the statement | one statement, `DELETE FROM TABLE WHERE rowid>N` |
| An `UPDATE`, a `DELETE`, or an insert with other changes of the table | snapshot: the sandbox copies the table before the statement | one statement for each row that differs |

The direct path is fast, but it needs a count. If the number of new rows
is not the number of changed rows, the sandbox rolls back to a
savepoint and uses the snapshot path. An external-content table has no
cheap inverse, because the rows are in another table. A contentless
table keeps no content, so the snapshot is empty. Both need the grant
for each row change.

**Time of one `host('sql', …)` call in Python.** The table is a regular
fts5 table with two columns and 20,000 rows. The guest measures the
call with `time.perf_counter()`.

| Statement | Milliseconds |
| --- | --- |
| An insert of one row, direct path | 2 |
| An insert of 200 rows, direct path | 1 |
| An update of one row, snapshot path | 21 |
| A delete of one row, snapshot path | 20 |
| A match query | 1 |

## Branch merges

A branch runs its SQL on a copy of the workspace. A merge then applies
the changes to the main workspace.

| The branch | Merge without the grant |
| --- | --- |
| Changes rows of a table | passes, and `_undo` gets an inverse for each row, with the rows of a cascade |
| Drops a table | passes, and `_undo` gets the rows and the definitions. `walnut undo` brings the table back |
| Changes the definition of a table | passes, and `_undo` gets the trigger, the rows, and the old definition |
| Changes or removes data of a unit | refused |

## `walnut undo` with a blocked inverse

Some changes of a turn with the grant have no inverse. A later undo of
that turn then meets a journal statement that cannot run. For example,
the statement sets a column that the turn dropped.

- The other statements of the turn run.
- The command exits with status 1 and prints `N changes of turn T cannot
  run. They stay in the journal. Restore what they need, or delete their
  rows from _undo. Then run undo again. First error: MESSAGE`.
- When the owner restores what the statements need, `walnut undo` runs
  them.

The chat command `/undo` prints the same note.

## Other changes

- `undo::track` in `src/undo.rs` lost its argument for the grant. Each
  caller gets the temporary triggers. The callers are the file system,
  the outbox, the model, and a merge.
- `sandbox::destructive` became `sandbox::irreversible`. It flags only
  the drop of a virtual table.
- `src/wasm_policy.rs` and `formal/lean/WasmPolicy.lean` use the name
  `irreversible`. The new theorem `reversible_sql_needs_no_grant` shows
  that a reversible write needs no grant.
- `README.md`, `docs/index.html`, `walnut-spec.html`, and
  `knowledge/teams.md` state the new rule. A child can run a change
  without an inverse only when the process that starts its turn has
  `--allow-destructive` or `--yolo` and the parent turn has the grant.

## Schema 22

The `sql` skill in `sql/seeds.json` now says "Each change gets an undo.
The owner reverts a turn with walnut undo. A change that has no undo
needs --allow-destructive". The old text said that updates and deletes
need the grant.

`seed()` in `src/store.rs` runs only when the workspace version differs
from `SCHEMA_VERSION`. The version is now 22.
`sql/previous-defaults.json` holds the hash of the old `sql` body
(`f696a18b`). An existing workspace with that body gets the new text.
A body that the user changed stays.

The five `upgrade-from-*` cases now expect `22`. The case
`upgrade-from-17` also checks that the `sql` skill contains "walnut
undo".

## Cases

The suite has 118 cases. Each case below runs on the build with this
change.

| Case | It proves |
| --- | --- |
| `row-writes-without-grant` | An `UPDATE` and a `DELETE` pass, and `walnut undo` reverses both. It was `delete-needs-grant`. |
| `python-row-writes` | A delete, an insert, and an update pass through Python. It was `sql-write-denied-next-step`. |
| `python-replace-forms` | Each form of `REPLACE` and an upsert get an inverse. |
| `sql-write-keyword-data` | A turn without the grant runs each write of the loop. |
| `alter-inverses` | An added column, a renamed column, and a renamed table are reversed. |
| `drop-table-undo` | A dropped table returns with its rows, its counter of `AUTOINCREMENT`, its index, and its view. |
| `drop-table-view-undo`, `drop-view-index` | A dropped view and a dropped index return. |
| `drop-trigger-table` | A trigger on a dropped table returns, and it fires again. |
| `drop-keyless-table` | The sandbox restores a table that hides each alias of the rowid. |
| `rebuild-batch-undo` | One batch drops and recreates two tables. The undo restores the index, the trigger, and the view. |
| `drop-failed-then-undo` | A failed drop leaves no inverse. A later drop in the same turn gets one. |
| `undo-blocked-changes` | An inverse that cannot run stays in the journal. |
| `not-undoable-refused` | Each change without an inverse is refused. |
| `not-undoable-grant` | With the grant, the same changes pass and print `(not undoable: TABLE)`. |
| `virtual-row-undo` | Each form of a row change of a regular fts5 table is reversed. |
| `virtual-sync-trigger` | Triggers of the owner that sync a table with its fts5 index are reversed. |
| `virtual-create-undo`, `virtual-rename-undo` | A created and a renamed virtual table are reversed. |
| `virtual-content-refused`, `virtual-content-grant` | The three content modes of fts5 without and with the grant. |
| `virtual-content-undo` | An insert into a contentless table with `contentless_delete=1` is reversed. |
| `branch-merge-rows`, `branch-merge-drop`, `branch-merge-redefine` | A merge of row changes, of a dropped table, and of a changed definition passes and gets inverses. |
| `skill-section-undo` | A change of a skill body is reversed. |
| `guest-sql-ddl`, `wasm-effects`, `wasm-effect-refused` | The effects of a guest: a rename has an inverse, a delete passes, and the drop of a virtual table without the grant is fatal. |

## Known limits

- A branch that drops or rebuilds a table with its own trigger is
  refused.
- A merge that makes a unit grow passes, but `_undo` gets no inverse.
- The drop of a virtual table and a change of a shadow table need the
  grant. They get no inverse.
- A trigger of the owner that writes to an external-content table makes
  the write of its base table need the grant.
- A regular fts5 table whose rows all read as NULL, or one with a column
  named `rowid`, needs the grant for a row change.
- The commands of fts5 for maintenance, for example `rebuild`, pass with
  no inverse on a regular table. On the other content modes they need
  the grant.
- The snapshot path copies the whole table. Its cost grows with the
  number of rows.
- A `CREATE TABLE … AS SELECT` reports `ok, 0 rows changed`, because
  SQLite counts no rows for it. Its inverse is `DROP TABLE`.
- `_undo` holds one row for each row of a dropped table, until the turn
  is undone.
- A journal statement of an earlier turn can target a table that a
  later turn dropped. The statement stays in the journal as a blocked
  inverse.

## Table-valued pragmas in a turn

**Defect.** The first `pragma_table_list` in a process failed in a turn
with `cannot read _learning_policy.pattern in this SQL scope`. The same
statement failed in a read skill in a new process. A later call in the
same process passed. The plain form `PRAGMA table_list` passed. This
defect is older than the gate.

**Cause.** SQLite 3.55.0 reports the `Pragma` action of
`pragma_table_list` and the column names of each view at the first step
of the statement, not at the prepare. The reads of the views came under
the policy authorizer. The authorizer refused a view with a protected
name, or a protected table under a view. SQLite ignored the denial and
ended the statement without an error. The sandbox reported the denial
after the statement. A connection keeps the column names of a view, so
only the first call in a process asked for them.

**Fix.** The authorizer permits a read only while a statement with
`pragma_table_list` steps. The sandbox sets the flag for the step after
the last prepare of the statement. The read returns column names, and
no row of a protected table. A direct read of a protected table beside
the pragma fails at the prepare of the statement, in each order. A
replay refuses each pragma, as before.

The workspace has the table `p`, the view `pv`, the view `_secret` with
a protected name, and the read skill `tl`. The first row abbreviates
the `WHERE` clause of the case.

| Statement | Build `9a33f49` | The fix |
| --- | --- | --- |
| `SELECT name, type FROM pragma_table_list …` in the `sql` tool | error `cannot read _learning_policy.pattern` | `_undo`, `p`, `pv` |
| `SELECT name FROM pragma_table_info('_secret')` | `key_name` | `key_name` |
| `SELECT count(*) FROM pragma_table_list, _undo` | refused | refused |
| `SELECT count(*) FROM _undo, pragma_table_list` | refused | refused |
| The read skill `tl` with `pragma_table_list`, in a new process | error | `_undo`, `p`, `pv` |
| `host('reads', …)` and `host('sql', …)` in Python | not measured | the rows, and the join refused |

I checked the callbacks of the authorizer with a C program that links
`libsqlite3.a` of the build. The program is not in the repository. The
SQLite of the host (3.45.1) reports the reads of the table-valued form
at the prepare. Check a question about the authorizer on the bundled
version.

The case is `pragma-table-list`. The suite has 119 cases with the fix.

## Verification

The four commands of CI passed on the final source at 15:30 UTC on
2026-12-19, on the binary with sha256 `a6591809`. The `ci` profile is
incremental, so a build from scratch can give different bytes. This
record is for the gate before the fix of the pragmas.

| Check | Result |
| --- | --- |
| `cargo fmt --check` | 0 diffs |
| `cargo clippy --profile ci --locked --all-features -- -D warnings` | pass |
| The same command with `--features benchmark` | pass |
| `cargo build --profile ci --locked` | pass |
| `python3 smoke/run.py --bin target/ci/walnut` | 118 of 118 cases pass |
| `benchmark/messages.py` with its stub provider | 31 of 31 cases pass |
| `benchmark/guide/s2.py` with its stub provider | 43 of 43 checks pass |
| `lean formal/lean/WasmPolicy.lean` | exit 0 |

The two benchmark scripts held the old messages. They now hold the new
contract.

The fix of the pragmas passed the same four commands at 15:56 UTC on
2026-12-19, on the binary with sha256 `3145fe1b`. The suite passed 119
of 119 cases, with the case `pragma-table-list`.

## Open work

- An inverse for a merge that makes a unit grow, and for the drop of a
  virtual table.
- An inverse for a command of fts5 that changes its configuration, and
  for an external-content table.
- An inverse for a dropped column, with a copy of its values.
- Does a real model use the new freedom without damage to the data?
  Measure it on tasks of the journal.
