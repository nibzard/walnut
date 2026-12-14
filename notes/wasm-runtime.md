# WASM Agent OS inside SQLite

Research and implementation date 2026-12-14

Walnut embeds [Wasmtime](https://github.com/bytecodealliance/wasmtime) 51.0.1
alongside SQLite so SQLite acts as the relational state store,
content-addressed virtual filesystem, deterministic effect journal, and
compiled skill cache. Monty has been removed; all `python` turns route to
either a native `request(...)` fast-path parser (`src/wasm/fast_req.rs`) or
CPython 3.15 WASI (`src/wasm/cpython.rs`).

## Architecture

- **Pure SQLite UDFs and virtual tables** ([`src/wasm/udf.rs`](../src/wasm/udf.rs),
  [`src/wasm/mod.rs`](../src/wasm/mod.rs)):
  `wasm_wat(wat_text)`, `wasm_eval(module, fn, input)`,
  `wasm_call(name, fn, input)`, and the read-only eponymous virtual table
  `wasm_vtab(module, fn, input)` execute fuel-metered, memory-capped pure
  WASM inside SQL queries with zero DB or network imports.
- **Deterministic event-sourced effect kernel** ([`src/wasm/runtime.rs`](../src/wasm/runtime.rs)):
  Effectful `wat`, `wasm`, `wasi`, `python`, and `cpython` calls run outside SQLite
  write transactions. Each local effect (`sql_read`, `sql_exec`, `fs_*`,
  `outbox_emit`, `branch_*`) commits atomically with its row in
  `_wasm_effects` and inverse triggers in `_undo`. External calls
  (`luna_judge`, `host_call`) commit a pending row (`response IS NULL`),
  release the SQLite lock under the lease heartbeat, and update the row on
  return. `walnut wasm replay <turn> <call_id>` replays logged effects
  offline and verifies output parity.
- **Native `request(...)` fast-path & unified `python` runtime**
  ([`src/wasm/fast_req.rs`](../src/wasm/fast_req.rs),
  [`src/wasm/cpython.rs`](../src/wasm/cpython.rs),
  [`src/replay.rs`](../src/replay.rs)):
  Zero-dependency tool dispatch expressions (`request(...)` and literal lists
  of `request(...)`) parse directly in Rust in `fast_req::parse_request_expr`
  and dispatch offline without booting WASM or CPython. General `python` scripts
  run inside precompiled CPython 3.15 WASI over a bidirectional live pipe
  with full stdlib, `/workspace`, bare final `ast.Expr` JSON extraction via
  `ast.parse`, and `walnut.*` / `host(...)` / `request(...)` / `read(...)`
  bindings. Skill replay checks run read-only CPython-WASI (`run_replay`)
  against `_input.json` (`value`) with `/workspace` writes and external calls
  disabled, and verified skills promote to Tier-2 WASM via `wasm-encoder`.
- **Transactional SQLite WASI-FS and speculative branches**
  ([`src/wasm/vfs.rs`](../src/wasm/vfs.rs),
  [`src/wasm/branch.rs`](../src/wasm/branch.rs)):
  `fs_blobs` and `fs_entries` store content-addressed files inside SQLite.
  WASI guests execute against an ephemeral `WasiWorkspace` directory whose
  SHA-256 diff commits atomically with `_undo` only on clean exit; fuel or
  runtime traps leave SQLite untouched. `walnut wasm branch race` forks N
  isolated snapshots via `rusqlite::backup::Backup`, runs candidates in
  parallel threads, verifies each via `verify_sql`, commits only the
  winner, and discards all losing branches.
- **CPython-WASI warm worker runtime** ([`src/wasm/cpython.rs`](../src/wasm/cpython.rs)):
  `walnut wasm install-cpython` installs and precompiles `python.wasm` to
  `python.cwasm` (`~/.cache/walnut/cpython-wasi`). Persistent checkout/checkin
  worker pools (`WORKSPACE_POOL` and read-only `REPLAY_POOL`) pre-import the
  CPython 3.15 stdlib once, execute user code compiled with `linecache` entry
  `"<walnut>"` (so tracebacks report exact user lines), isolate stdout/stderr
  and `sys.modules` per job, communicate with `_wasm_effects` over the live
  pipe, and recycle cleanly on traps, fuel exhaustion, or timeout.
- **Futamura Tier-2 WASM skill compiler**
  ([`src/wasm/compile.rs`](../src/wasm/compile.rs),
  [`src/replay.rs`](../src/replay.rs)):
  When a proposal passes holdout verification (with expected case outputs
  cached across both checks), `replay.rs` compiles eligible Python and
  WAT/WASM/Rust skills in-process (`wasm-encoder`), including SQL-backed
  `host('reads', ...)` / `walnut.reads(...)` queries with optional filters,
  `sum`/`len`/`min`/`max`, arithmetic/abs map ops, and pure scalar integer
  AST expressions (`+`, `-`, `*`, `//`, `%`, `**2`, `abs`, `min`, `max`),
  verifies output parity on every case, and runs the compiled `.wasm` from
  `_wasm_artifacts` while `schema_hash` and `source_sha256` match.
- **Model-synthesized WASM acceleration & cross-process daemon**
  ([`src/replay.rs`](../src/replay.rs), [`src/wasm/cpython.rs`](../src/wasm/cpython.rs)):
  `request("wasm_compile", {"skill": name, "language": "wat", "code": "...", "sql": "..."})`
  verifies parity of any synthesized WAT/WASM/Rust accelerator against a
  verified skill's Python reference on every training and holdout case before
  saving `accel-<lang>` into `_wasm_artifacts`, falling back transparently to
  Python on runtime trap. `walnut wasm daemon start|stop|status` keeps warm
  CPython-WASI workers alive across CLI processes over a `0600`/`SO_PEERCRED`
  Unix domain socket (`cpython_daemon=1` or active socket).
- **Branch-per-worker isolated teams & row-level 3-way merge**
  ([`src/team.rs`](../src/team.rs), [`src/wasm/branch.rs`](../src/wasm/branch.rs)):
  Passing `isolate: true` (or `team_isolate=1`) with optional `verify_sql`
  forks an isolated SQLite + `/workspace` snapshot per team worker, forwards
  explicit `--allow-destructive` / `--yolo` grants, checks `verify_sql`,
  syncs token usage back to `_team_budgets`, and performs a row-level 3-way
  conflict check (`merge_isolated`, gated by `wasm_policy::may_merge_branch`)
  so disjoint tables, files, implicit-rowid appends, and disjoint row updates
  merge cleanly together with `_undo` while conflicting writers on the same
  existing row, explicit primary key, DDL, or file fail safely.
- **Pure-Python packages & macOS portability**
  ([`src/wasm/cpython.rs`](../src/wasm/cpython.rs),
  [`src/wasm/cli.rs`](../src/wasm/cli.rs)):
  `walnut wasm install-pkg <wheel_or_zip>...` unpacks pure-Python packages
  into `/workspace/.pylib` atomically under `_undo` (ignoring `*.dist-info`,
  `*.egg-info`, and `__pycache__`) and rejects `.so`/`.pyd`/`.dylib`/`.dll`
  native extensions upfront. Warm workers expose `/workspace/.pylib` on
  `PYTHONPATH` with `importlib.invalidate_caches()`. `os_pipe` and
  `peer_uid_ok` provide `#[cfg]` fallbacks off Linux (`pipe2`/`SO_PEERCRED` ->
  POSIX `pipe` + `fcntl`, `getpeereid`).

## Measured checks (`target/release/walnut`, 2026-12-14)

Results from `uv run python benchmark/wasm_os.py` (timings include CLI
process startup unless noted):

| Benchmark | Measured result |
| --- | --- |
| `wasm_eval(wasm_wat(...))` CLI round-trip | 0.0345 s |
| `wasm_vtab` 1,000-row stream + SQL `sum`/`count` | 0.0050 s (`1000\t1000`) |
| Multi-effect WAT (`sql_exec` + `fs_write` + `clock_now`) | 0.0350 s |
| Offline `walnut wasm replay` parity check | 0.0085 s (`replayed: 7 == recorded: 7`) |
| 3-way parallel speculative `branch race` | 0.0772 s (1 committed, 2 discarded) |
| Tier-2 Futamura `claims-squares` compiled `.wasm` | 541 bytes, 6/6 parity reuses, 0.0124 s/turn avg (vs 0.0967 s CPython-WASI) |
| CPython 3.15 WASI (`csv`+`json`+`walnut.sql`+`/workspace`+`undo`) | 0.1049 s exec, 0.0117 s `undo` |

All 10 workloads in `uv run python benchmark/longitudinal.py --native target/release/walnut --repeats 6`
passed (`filter`, `regional`, and `squares` 6/6 reuses; `rejection` stayed
unpublished; `squares` total `0.6287 s` vs `0.8953 s` off and `0.9148 s`
original). Targeted checks passed for pure-Python `install-pkg` (`[WALNUT]`,
`.so` rejected with `native extension binary`), all 5 parallel row-level
branch-merge and `--allow-destructive` forwarding checks (`APPEND`,
`DENIED_WITHOUT_FLAG`, `DISJOINT_UPDATE`, `ROW_CONFLICT`, `PK_CONFLICT`),
plain-dict Python return values without an `"operation"` key (`{'a': 1}`
after fixing SQLite 3-valued `NULL` evaluation in [`src/tools.rs`](../src/tools.rs)),
all 5 Lean proofs (`formal/lean/*.lean`), and all 7 TLC configs (`WasmReplay`,
`WasmReplayStall`, `WasmBranchMerge`, `Outbox`, `Runtime`, `RuntimeStall`,
`Scheduler`).

In a live 4-turn OpenAI recurring benchmark on `examples/expenses.csv` and
`examples/travel-policy.md` via `~/.local/bin/walnut` (all 8 turns `status: ok`,
matching totals `€10,195.15`, 47 rows, `€216.92` avg, `€633.30` flagged),
cold CLI (`WALNUT_CPYTHON_DAEMON=0`) finished in `63.782 s` across 28 calls
(`51,774` tokens, `14,478` cached, `3,455` output) while persistent
`walnut wasm daemon start` (`WALNUT_CPYTHON_DAEMON=1`) finished in `59.259 s`
across 24 calls (`44,109` tokens, `10,077` cached, `3,469` output).

## End-user chat and import integration

- `walnut import` ([`src/artifact.rs`](../src/artifact.rs)) accepts `csv`,
  `xlsx`, `txt`, `md`, `json`, `xml`, `html`, `svg`, `yaml`, `yml`, `toml`,
  `log`, `py`, and `sql`, and mirrors every imported file into
  `/workspace/<name>` (`fs_entries` + `fs_blobs`).
- `run_direct` ([`src/wasm/cpython.rs`](../src/wasm/cpython.rs)) auto-installs
  and precompiles CPython-WASI on first use when `cpython_auto_install=1`.
- Chat turns expose `branch_race`, `fs_list`, `fs_read`, `fs_write`,
  `fs_delete`, and `wasm_compile` ([`src/tools.rs`](../src/tools.rs)),
  seeded `python` and `speculate` skills ([`sql/seeds.json`](../sql/seeds.json)),
  live `/workspace` listings in `developer(...)` ([`src/model.rs`](../src/model.rs)),
  and `/fs` + `/wasm [effects|replay|branches]` slash commands ([`src/chat.rs`](../src/chat.rs)).


## Review of 0be5901 on 2026-12-14

I replayed the [merge statements](../src/wasm/branch.rs#L545) in a temporary
Walnut database. An append took row 2 after main inserted row 1. The next
replacement at row 2 erased the append. In a separate table, replacing row 2
with row 1's unique value deleted row 1. Both statements succeeded.
The [installer](../src/wasm/cpython.rs#L521) previously read each complete
entry before checking the cumulative size.

The isolated merge now appends all new rows in branch order if an implicit
row ID collides. It deletes rows first, updates existing rows, then inserts
new rows. SQLite aborts on a unique constraint violation, even if the table
specifies replacement. The merge rolls back and the worker reports failure.
The installer reads at most the remaining budget plus one byte per entry.
An open question is whether to support a swap of two unique values in a
single merge. SQLite can reject the first update before the second runs.

On 2026-12-14, seven isolated worker checks passed with a local model stub.
They covered concurrent appends, unique conflicts on update and append,
disjoint updates on two table layouts, and distinct and conflicting primary
keys. A 32 MiB package installed. An oversized package left no files.
All four [WebAssembly suites](../benchmark/wasm_os.py) passed.

## Branch review on 2026-12-14

I checked [branch commits](../src/wasm/branch.rs#L339) and
[verification](../src/wasm/branch.rs#L680) at `5c3199e` in temporary databases.
An unchanged branch removed a row inserted after the fork. An update to
`z_parent` removed a referencing row in `a_child` through `ON DELETE CASCADE`.
A race accepted both `SELECT 0.0` and `SELECT 1 WHERE 0`. Another race
reported success for `CREATE UNIQUE INDEX`, but the index was absent.

### Checks after the fixes

I repeated the checks with the release binary. The shared merge preserved
the concurrent insert and the child row. A conflicting update failed.
The merged unique index rejected a duplicate. Undo removed the index
and restored the changed row without reverting a concurrent update to
a different row. [Verification](../src/sandbox.rs#L336) now accepts one
nonzero numeric result. Empty results, zero, null, multiple columns,
multiple rows, and multiple queries failed.

I copied a successful file append entry in `_wasm_effects` to the next
call ID and turn in a temporary workspace. The original binary appended
twice. The [shared file commit](../src/wasm/vfs.rs#L381) kept the file at
one byte on retry. A fresh call appended the second byte.

Open question: Should a future merge support views and triggers?

### Checks before v0.2.0

I repeated the checks on the `v0.2.0` binary in new disposable
workspaces. All 33 checks passed, with all four
[WebAssembly suites](../benchmark/wasm_os.py) and all 10 cases of
`benchmark/longitudinal.py --repeats 6`.

- A race rejected `SELECT 0.0`, `SELECT 0`, `SELECT false`,
  `SELECT 1 WHERE 0`, `SELECT NULL`, text, a blob, two columns, two
  rows, and two queries. It committed nothing. `SELECT 1`, `SELECT 0.5`,
  `SELECT -1`, and `SELECT EXISTS(...)` committed.
- A branch update kept a row that a second process inserted after the
  fork. It also kept the child rows of the changed parent row.
- A merged unique index rejected a duplicate row. Undo removed it.
- Two commands in one branch both appended to a file.
- A commit dropped an old index and merged a new table with an index.
  Undo reversed both.

To repeat the retry check for file changes, note that the turn is the
`id` of the `user` row in `_log`. The next `walnut wasm exec` call uses
`max(id) + 1` as its turn. Copy the `wasi_fs_commit` row to that turn
and to its `cli-TURN` call ID before the second call. A copy to
`turn + 1` does not conflict, and the second call appends again.
The current merge rejects changes to them.
