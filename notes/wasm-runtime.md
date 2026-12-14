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

## Measured checks (`target/release/walnut`, 2026-12-14)

Results from `uv run python benchmark/wasm_os.py` (timings include CLI
process startup unless noted):

| Benchmark | Measured result |
| --- | --- |
| `wasm_eval(wasm_wat(...))` CLI round-trip | 0.0351 s |
| `wasm_vtab` 1,000-row stream + SQL `sum`/`count` | 0.0067 s (`1000\t1000`) |
| Multi-effect WAT (`sql_exec` + `fs_write` + `clock_now`) | 0.0482 s |
| Offline `walnut wasm replay` parity check | 0.0068 s (`replayed: 7 == recorded: 7`) |
| 3-way parallel speculative `branch race` | 0.1309 s (1 committed, 2 discarded) |
| Tier-2 Futamura `claims-squares` compiled `.wasm` | 541 bytes, 6/6 parity reuses, 0.0163 s/turn avg (vs 0.1519 s CPython-WASI) |
| CPython 3.15 WASI (`csv`+`json`+`walnut.sql`+`/workspace`+`undo`) | 0.1911 s exec, 0.0192 s `undo` |

All 10 workloads in `uv run python benchmark/longitudinal.py --native target/release/walnut --repeats 6`
passed (`filter` and `regional` and `squares` 6/6 reuses; `rejection` stayed
unpublished), with `squares` proposal verification at `0.3061 s` (down from
`0.7896 s` before warm workers + cached expected outputs). A 10-call Python
turn completed in `0.2194 s` total inside one process via warm worker reuse;
generalized Tier-2 compilation verified `walnut.reads` + `max(abs(...))`,
unfiltered `sum(int(x)*3 ...)`, `(abs(value - 10) * 3) + (value // 3) - (value % 3)`
across negative/zero/positive inputs, and pure `wat` skill promotion. Live
dogfooding on `examples/` (`walnut import examples/*`, OpenAI audit writing
`/workspace/audit.md` in 22 s across 5 calls / 12,924 tokens, `walnut wasm replay`
on both logged Python calls including the `/workspace/audit.md` write, and
`walnut undo`) passed, along with all 5 Lean proofs (`formal/lean/*.lean`) and
all 6 TLC models (`WasmReplay`, `WasmReplayStall`, `Outbox`, `Runtime`,
`RuntimeStall`, `Scheduler`).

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

