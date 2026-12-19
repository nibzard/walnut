# Bug fixes from the workspace review

Research date: 2026-12-19. Sources: the
[workspace review](2026-12-18-walnut-db-review.md) and the
[recommendations](2026-12-18-walnut-recommendations.md). The review found
two defects in the runtime. Each fix has a smoke case. I ran each case on
the build of the audit round of 2026-12-18 (`final4`, sha256 `6285f7c7`)
and on the build with the fix (sha256 `2c022442`).

## Bug 1: keyword check in Python SQL writes

**Defect.** `is_destructive_sql` in `src/wasm/runtime.rs` changed the SQL
text to capital letters. Then it looked for the substrings `DELETE`,
`DROP`, `ALTER`, `TRUNCATE`, and `REPLACE`. Data with these letters was
denied. At turn 483 of the workspace, an import with "2 drops agave" got
"SQL write denied by capability policy". The agent then asked for
`--allow-destructive`, which was not necessary. The direct `sql` path uses
the SQLite authorizer in `src/sandbox.rs` and permitted the same
statement.

**Change.** `is_destructive_sql` is gone. `sandbox::destructive` in
`src/sandbox.rs` prepares each statement of the batch with an authorizer.
It flags only what the parser finds:

| The authorizer reports | Flagged |
| --- | --- |
| `Delete` on a data table | yes |
| `DropTable`, `DropVtable`, or `AlterTable` on a public table | yes |
| `DropView`, `DropIndex`, or `DropTrigger` on a public object | yes |
| `Delete` on a `sqlite_` table, on a `_` table, or on `outbox` | no |
| `Update` | no |
| A keyword in a string, a comment, an identifier, or a function name | no, because the authorizer does not see text |

A data table is public and its name does not start with `sqlite_`. A
public name does not start with `_` and is not `outbox`. The function
`public` moved from a closure in `allowed()` to the module, so that both
functions use it.

A statement that the classifier does not flag still goes through the
sandbox. The sandbox gives its own message for each one. A prepare error
ends the scan at the same statement where the sandbox stops.
`src/wasm_policy.rs` and `formal/lean/WasmPolicy.lean` do not change. The
policy function is still in the call path.

**Results in a turn without the grant.** Each statement ran through
`host('sql', …)` in Python.

| Statement | Result |
| --- | --- |
| `INSERT … VALUES ('2 drops agave')` | ok |
| `INSERT … VALUES (4, replace('alpha-beta', '-', ' '))` | ok |
| A column named `altered` or `truncate_count`, an index named `drop_idx` | ok |
| A line comment or a block comment with `delete` or `drop table` | ok |
| `DELETE FROM diary WHERE id = 2` | policy denial, fatal |
| `DROP TABLE diary`, `ALTER TABLE diary ADD COLUMN x` | policy denial, fatal |
| `DROP INDEX`, `DROP VIEW` | policy denial, fatal |
| `REPLACE INTO diary VALUES (1, 2)` with a key conflict | `cannot delete rows from diary. Start a new turn with --allow-destructive`, and the row stays |
| `REPLACE INTO diary VALUES (9, …)` without a conflict | ok |
| `UPDATE diary SET note = 'y' WHERE id = 1` | `this turn needs --allow-destructive permission` |
| `UPDATE … WHERE id = 9`, no row | ok, 0 rows changed |
| An upsert with `DO UPDATE` | `this turn needs --allow-destructive permission` |
| An `INSERT` that fires a trigger with a `DELETE` | `this turn needs --allow-destructive permission` |
| `ANALYZE`, `ANALYZE diary`, `REINDEX` | `cannot run ANALYZE or REINDEX in workspace SQL` |
| `DELETE FROM sqlite_stat1` | `this turn needs --allow-destructive permission` |
| `DELETE FROM outbox` | `cannot change outbox in SQL` |
| `UPDATE _log …` | `cannot write protected table _log` |
| `CREATE VIRTUAL TABLE … fts5` | `operation unavailable in workspace SQL` |

"Fatal" means that the kernel records the error with `"fatal":true` in
`_wasm_effects`. The guest gets a `RuntimeError`. The guest can catch that
error and continue with the next statement.

The authorizer does not report the delete of a `REPLACE` conflict when it
prepares the statement. The guard trigger of `src/undo.rs` refuses that
delete in a turn without the grant. For this reason the classifier has no
rule for `REPLACE`. The direct `sql` path gives the same refusal.

**Case.** `smoke/cases/sql-write-keyword-data` runs one Python loop in a
turn without the grant. A second loop runs in a turn with
`--allow-destructive`.

- Build `final4`: both plain inserts got the policy denial.
- Build with the fix: both inserts pass. `DELETE`, `DROP TABLE`, and
  `ALTER TABLE` get the policy denial. `REPLACE` with a conflict gets the
  message of the guard trigger. In the second turn each statement passes.

The cases `sql-write-denied-next-step`, `wasm-effects`,
`wasm-effect-refused`, `delete-needs-grant`, and `delete-with-grant` pin the
old denial text. They do not change.

## Bug 2: `spawn` ignores `local: true`

**Replaced later on the same day.** The operation `spawn` is removed.
`delegate` takes `wait: false`, and a helper inherits the local reads of
its parent at any depth. The table and the case below describe the build
of `9a33f49`. See [one fork primitive](2026-12-19-one-fork-primitive.md).

**Defect.** Only `delegate` wrote a row in `_team_roots`. A helper gets
the `local` grant only through such a row. At row 190 of `_log` in the
workspace, the model called `request('spawn', {…, 'local': True})`. The
helper did not get the grant. It reported "local file access is disabled".

**Change.**

- `src/tools.rs`: the access request for `local: true` applies to
  `delegate` and to `spawn`. A call from a helper gets the refusal
  "local reads cannot be delegated beyond direct researchers". When the
  session has no local grant, the call returns "directory reads
  unavailable or declined; no researchers started". It starts no task.
- `src/team.rs`: `root_grant` writes the path, the device, and the inode
  of the current folder for a list of tasks. A direct `spawn` calls it
  when its arguments set `local` to `True` and the turn has the `local`
  grant. `delegate` calls the same helper.

| Call from the chat session | Local reads for the helper |
| --- | --- |
| `delegate` without `local` | the grant of the turn |
| `delegate` with `local: True` | a request for access, then the grant |
| `delegate` with `local: False` | none |
| `spawn` with `local: True` | a request for access, then the grant |
| `spawn` without `local`, or with `local: False` | none |
| `spawn` or `delegate` from a helper | none |

A worker must run in the same folder, also after a restart. A `spawn`
without `local` gives no grant, as before. Thus no existing caller gets a
grant that it did not have.

**Case.** `smoke/cases/spawn-local-read` puts `notes.txt` beside the
workspace.

- Session `parent` with `--allow-local`: `spawn` with `local: True` writes
  the `_team_roots` row for task 1. The helper calls `spawn` with `local:
  True` for a reader of its own. It gets "local reads cannot be delegated
  beyond direct researchers", and no task starts. Then the helper reads
  the file and gets `"alpha\nbeta\n"`.
- Session `second` without the flag: the call returns the refusal. It
  starts no task.
- Session `third` with the flag and without `local`: the helper gets no
  grant. Its read is denied.
- Build `final4`: task 1 has no row in `_team_roots` and its read is
  denied. The nested call starts task 2. Session `second` also starts a
  task.

## Documentation, skill text, and schema 21

`knowledge/teams.md`, `README.md`, and `docs/index.html` now state the rule
for `spawn`. The `team` skill in `sql/seeds.json` says "Pass local=True for
a helper that reads local files."

`seed()` in `src/store.rs` runs only when the workspace version differs
from `SCHEMA_VERSION`. For this reason a new skill text reaches an existing
workspace only with a new version. The version is now 21.
`sql/previous-defaults.json` holds the hash of the old `team` body
(`1ffb3b24`).

| Workspace before one open with the new build | After the open |
| --- | --- |
| new | schema 21, new `team` body (`e815b311`) |
| schema 20 with the old body | schema 21, new body, one backup |
| schema 20 with a `team` body that the user changed | schema 21, the body of the user stays, one backup |
| schema 21 | no change, no backup |
| fixture `schema-9.db` (body `4b7a8d79`) and `schema-17.db` | schema 21, new body |
| build `final4` on a workspace at schema 21 | "workspace version 21 requires a newer Walnut (supported version 20)" |

The five `upgrade-from-*` cases now expect `21`. Their other rows do not
change.

## Observations of the review that are not code defects

- **"You can also send photos".** No text in `sql/seeds.json` and no file
  in `src/` promises image input. The model made the claim. The soul does
  not tell the model to name only the tools that it has. That instruction
  is a candidate for the next round.
- **Long input lines wrap at column 0.** The line editor (`rustyline` in
  `src/chat.rs`) and the terminal echo a paste. Walnut does not print that
  echo.
- **`/permissions` accepts only `read` and `ask`.** This is the documented
  behavior. The grant for destructive SQL comes from the flag of the
  process. A chat cannot add it. The user must leave the chat and run
  `walnut --allow-destructive`. That process continues the chat of the
  folder, and each new turn has the grant. I checked this on a scratch
  workspace: the second turn has the row `["destructive"]` in `_log`.
  Recommendation 1 of the recommendations removes the need for the grant
  when each change can be undone.
- **`UPDATE` needs `--allow-destructive`.** This is the documented
  contract: "`--allow-destructive` permits `UPDATE`, `DELETE`, `DROP`, and
  `ALTER` by the model". Undo has an inverse for each update, so a change
  of this rule is possible. It is a design decision.
- **The count of changed rows after a `CREATE` statement.** Through
  Python, `CREATE TABLE`, `CREATE INDEX`, and `CREATE VIEW` print "ok, 1
  rows changed". SQLite 3.45.1 of this machine counts no change for the
  same statements. I did not examine SQLite 3.55.0 of Walnut on this
  point. The count has no effect on a permission check.

## Verification

The four commands of CI passed two times on the final source. The first
run was at 10:16 UTC on 2026-12-19 (binary sha256 `2c022442`). The last
run was at 10:41 UTC on the tree that is committed.

| Check | Result of the last run |
| --- | --- |
| `cargo fmt --check` | 0 diffs |
| `cargo clippy --profile ci --locked --all-features -- -D warnings` | pass |
| The same command with `--features benchmark` | pass |
| `cargo build --profile ci --locked` | pass |
| `python3 smoke/run.py --bin target/ci/walnut` | 95 of 95 cases pass, 0 skipped |
| The 10 scratch cases of the two fixes, on the binary of the first run | 10 of 10 give the output of the first run |

The binary of the last run has the sha256 `c2d09b3b`. It is a build from
scratch. The `ci` profile is incremental, so a rebuild after a change of
the source gave different bytes. Two builds from scratch gave the same
sha256 `c2d09b3b`. The case `spawn-local-read` has its nested spawn
attempt in the last run.

One run at 10:39 UTC is not a result. The suite ran on the binary of
the audit commit, because a build in a worktree had replaced the binary.
That binary failed the 7 cases of the fixes: the two new cases and the
five `upgrade-from-*` cases.

Clippy found one `needless_return` in the new `spawn` arm. The arm now
returns the value of its last expression.

## Open questions

- Should `/permissions` grant destructive SQL for the rest of a chat, or
  should reversibility gating remove the need for the grant? See
  recommendation 1 of the recommendations.
- Why does Python report one changed row for a `CREATE` statement?
- Does a real model pass `local: True` to `spawn` now that the skill text
  names it? Measure it on a task with a local file.

## Update of 2026-12-19

The [gate on reversibility](2026-12-19-reversibility-gate.md) replaces
the classifier of Bug 1. `sandbox::destructive` is gone. The sandbox now
checks each statement for an inverse. A turn without the grant runs an
`UPDATE`, a `DELETE`, a `DROP`, and an `ALTER` that have an inverse. The
cases `sql-write-denied-next-step` and `delete-needs-grant` have the new
names `python-row-writes` and `row-writes-without-grant`.

The change also answers the two open questions of this note. The count
after a `CREATE` came from the journal row, because the old code read the
count after it wrote that row. The grant is now necessary only for a
change that has no inverse.
