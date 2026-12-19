# SQLite access for Python programs

Research date: 2026-12-19. Sources: proposal 3 of the proposals that the
owner approved on 2026-12-19 ("Give Python full access. One tool with a
real `sqlite3` connection and `/workspace` files. A large paste becomes a
file."), recommendation 2 of the
[recommendations](2026-12-18-walnut-recommendations.md), the code in
`src/wasm/cpython.rs`, `src/wasm/runtime.rs`, `src/sandbox.rs` and
`src/replay.rs`, and the cases `python-sqlite3`, `python-sqlite3-undo`,
`python-sqlite3-limits`, `python-sqlite3-policy`, `python-sqlite3-replay`
and `python-sqlite3-daemon`. All runs used the local stub provider and
scratch workspaces.

## Requirement

A Python program in the sandbox reads and changes the workspace through
the interface that Python programmers know. It binds parameters, gets
complete values with their types, and is not limited to the display text
of `host('reads')` (50 rows and 8,000 characters).

## What changed

- `import sqlite3` works. `sqlite3.connect()` opens the workspace.
- `execute(sql, params)` runs one statement with `?` or named
  parameters. A read returns integers, real numbers, text, bytes and
  `NULL`. `sqlite3.Row` works.
- `executemany(sql, rows)` runs one statement for up to 100,000 rows.
- `executescript(sql)` runs several statements in one transaction.
- A write follows the gate of the turn. It gets an undo, and the owner
  reverts it with `walnut undo`. A write without an inverse needs
  `--allow-destructive`, as a write of the `sql` language does.
- Each statement is an effect `db_query` in `_wasm_effects` with its
  request and its response.
- A verified Python skill can read through `sqlite3` in replay. A write
  in replay fails.

## Design decisions

1. **A package of pure Python over host effects.** The build of
   CPython 3.15.2 for the WebAssembly System Interface (WASI) has no
   `_sqlite3` module. The package in `/walnut_prelude/sqlite3`
   implements the database interface DB-API 2.0 of Python over one new
   effect, `db_query`. The kernel runs the statement in Rust with the
   authorizer, the journal and the undo of the sandbox. A direct open of
   the workspace file from the guest would bypass all three.
2. **`rollback()` raises.** Walnut commits each statement when it runs,
   together with its journal row. The error names `executescript(sql)`
   for statements that must succeed together.
3. **`executescript` maps to `sql_exec`.** The statements run in one
   transaction, and an error rolls back the whole script. The package
   drops the statements `BEGIN`, `COMMIT` and `END`, and refuses
   `ROLLBACK`.
4. **Ceilings replace the caps.** A statement returns at most 100,000
   rows and 8 MiB. A script moves at most 32 MiB of SQL data and runs at
   most 4,096 statements. The limits `max_rows` and `max_chars` stay for
   the display text of `host('reads')`.
5. **Only the workspace.** `connect()` refuses `:memory:` and each other
   database name. `detect_types` is not available, because the values
   come back in the class that SQLite holds.

## Differences from CPython

- `lastrowid` is `None` unless the statement inserted a row.
  `executemany` reports the rowid of the last insert.
- `fetchmany(0)` returns an empty list. NaN and infinity bind as `NULL`.
- `total_changes` sums the rowcounts of the cursors of the connection.
- `execute("")` does nothing. A statement with a comment only is an
  error ("cannot execute an empty statement").
- `register_adapter` is strict, and `adapters` is keyed by type. An
  integer key of a named parameter raises `TypeError`.
- Error texts end with a hint, or keep the suffix of SQLite
  (` in <sql> at offset N`).
- A cursor supports the context manager.
- The `BEGIN`, `COMMIT` and `END` statements of `executescript` do
  nothing. `ROLLBACK` raises.
- A change without undo prints
  `UserWarning: the change of <table> has no undo`.
- A script that ends with an error loses its printed text. Print inside
  a `try` block to see a value before an error.

## Verification

| Case | It checks |
| --- | --- |
| `python-sqlite3` | A named parameter, `description`, 60 rows, `sqlite3.Row`, `executemany`, the classes and texts of errors, `INSERT … RETURNING`, a blob, the refusal of `:memory:`, and the rows of `_wasm_effects` |
| `python-sqlite3-undo` | `undo 2` reverts the `executemany`, the `UPDATE`, the `DELETE` and a script |
| `python-sqlite3-limits` | The ceiling of rows, of bytes, of the budget and of effects, and that the failed effects are logged |
| `python-sqlite3-policy` | `DROP TABLE` of an `fts5` table fails without the grant and succeeds with `--allow-destructive`, with the warning |
| `python-sqlite3-replay` | A proposal with `sqlite3` reads, a write refused in replay, the verification, and two skill calls |
| `python-sqlite3-daemon` | The same statements through the warm daemon |

Other checks:

- **Differential test.** The package ran against the module `sqlite3` of
  Python 3.12.3 on the host, with a fake host. The results differ only
  in the items of the list above. The fake host tolerated `BEGIN` and
  `COMMIT`. That hid a defect, which the next run in the real guest
  showed. The package now splits statements with the state machine of
  `sqlite3_complete`.
- **Replay.** Code with `print` and without a final expression gave
  `null` for the original and for each candidate. The verification then
  matched without a reason. Replay now returns the printed text when
  there is no final expression.
- **Import cost.** `import sqlite3` costs 11 to 14 ms in one job (two
  runs, one in a local worker and one in the daemon, with
  `time.perf_counter`). The same clock reads about 134 ms at the first
  line of a job, which is the cost of the start of the interpreter.
- **The daemon.** One script read 4 rows of 6,000,000 characters and
  changed one row through the daemon. It took 0.32 seconds. The daemon
  stopped with `walnut wasm daemon stop`.

## Known limits

- A daemon that an older build started keeps its old prelude until it
  stops. It stops after 120 seconds without work.
- After a ceiling or the budget stops a script, each further statement
  of that script fails with the same error.
- `_wasm_effects` grows with the logged data. The budget of 32 MiB bounds
  the growth for one script.
- Replay refuses pragmas and writes of `sqlite3` calls.
- `INSERT … RETURNING` returns its rows for `execute`. `executemany`
  discards them.
- A failed `executemany` rolls back its whole effect.

## Addendum after the merge of `main` (2026-12-19)

A second session added two features on `main` while this work ran on
the branch `context-recovery`. The commit `aacc240` adds
`walnut.query(sql, params)` in the `walnut` module. The commit `e042887`
adds file blocks for pasted files. The merge of `b6507fc` brings both
into this branch. The [note of that
session](2026-12-19-complete-inputs.md) holds their design.

The two typed paths overlap. Both stay in the merge. Each path has cases
that a session verified, and no evaluation with a real model shows which
one a model selects. The `python` skill names both: `sqlite3.connect()`
for the workspace and `walnut.query` for one typed read.

| | `sqlite3` | `walnut.query` |
| --- | --- | --- |
| Reads | Yes | Yes, one statement |
| Changes | Yes, with the gate of the turn and an undo for each change | No. The policy for reads refuses the statement (`cannot write <table> in read mode`) |
| Result | Cursors with tuples, or `sqlite3.Row` | A list of dictionaries |
| Limit of one statement | 100,000 rows and 8 MiB | `query_max_bytes` bytes in Python memory (32 MiB by default) |
| Limit of one script | 32 MiB of SQL data and 4,096 statements | `query_max_bytes` bytes in the journal for the calls of `walnut.query` |
| A float that is NaN or infinite | Binds as `NULL` | `ValueError` at the bind |
| An infinite real in a row | `inf`, `-inf` or `nan` | An error that names `CAST(… AS TEXT)` |
| Text that is not UTF-8 | The replacement character for each bad byte | An error that names `hex()` |
| Two columns with one name | Both columns come back | An error that asks for `AS` |
| Replay of a proposal | Reads run. A write fails. | Not available |
| Replay of a saved call | Each effect comes from its log | Each effect comes from its log |

Other results of the merge:

- The schema version is 25. A workspace of either lineage gets the
  merged text of the `python` skill, because `sql/previous-defaults.json`
  holds the hash of each older body. The case `upgrade-from-23` opens a
  workspace that the build of `main` made. After the upgrade it reads
  through `sqlite3` and through `walnut.query`, and it changes a row.
  The cases `upgrade-from-21` and `upgrade-from-22` now check the
  merged text too.
- In the replay of a proposal, the kernel refuses `sql_query` as before
  the merge. The kernel serves it in the replay of a saved call.
- The hint of `walnut.query` for a statement that passes the policy for
  reads and is not a read, such as `VACUUM`, names `sqlite3.connect()`
  and `host('sql', …)`. A write on a table fails before that hint.
- Two private functions of `src/sandbox.rs` have new names, `bind_row`
  and `typed_statement`, because `main` added functions with their old
  names.

## Open questions

- Does a live model select `sqlite3` in the place of `host('reads')`?
  The cases select the method. The answer needs a real model.
- Do the languages `sql` and `reads` of `exec`, the descriptors of
  `request()` and the list rules stay? The recommendation replaces them
  with Python. That change needs an evaluation with a real model and a
  rewrite of many cases.
- Does a script need a read in batches above 8 MiB?
- Can a program of the guest open a second database in `/workspace`
  with the same authorizer? That needs a virtual file system with locks.
- Which typed path stays, `sqlite3` or `walnut.query`? `walnut.query` is
  shorter for one read. `sqlite3` does all the rest. The owner decides
  after an evaluation with a real model.
