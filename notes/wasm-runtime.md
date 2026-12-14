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
- **CPython-WASI guest runtime** ([`src/wasm/cpython.rs`](../src/wasm/cpython.rs)):
  `walnut wasm install-cpython` installs and precompiles `python.wasm` to
  `python.cwasm` (`~/.cache/walnut/cpython-wasi`). Scripts run with full
  CPython 3.15 stdlib over `/workspace` and communicate with Walnut's
  `_wasm_effects` kernel through the `/walnut_prelude/walnut.py` effect
  bridge (`walnut.sql`, `walnut.reads`, `walnut.luna`, `walnut.outbox`,
  `walnut.clock_now`, `walnut.rand_u64`).
- **Futamura Tier-2 WASM skill compiler**
  ([`src/wasm/compile.rs`](../src/wasm/compile.rs),
  [`src/replay.rs`](../src/replay.rs)):
  When a proposal passes holdout verification, `replay.rs` attempts
  in-process compilation via `wasm-encoder` (e.g., SQL-backed
  filter-map-aggregate Python skills and scalar expressions), verifies exact
  output parity on every training and holdout case against the snapshot,
  stores the verified `.wasm` in `_wasm_artifacts`, and runs it directly
  on reuse while `schema_hash` and `source_sha256` match.

## Measured checks (`target/release/walnut`, 2026-12-14)

Results from `uv run python benchmark/wasm_os.py` (timings include CLI
process startup unless noted):

| Benchmark | Measured result |
| --- | --- |
| `wasm_eval(wasm_wat(...))` CLI round-trip | 0.0297 s |
| `wasm_vtab` 1,000-row stream + SQL `sum`/`count` | 0.0083 s (`1000\t1000`) |
| Multi-effect WAT (`sql_exec` + `fs_write` + `clock_now`) | 0.0397 s |
| Offline `walnut wasm replay` parity check | 0.0053 s (`replayed: 7 == recorded: 7`) |
| 3-way parallel speculative `branch race` | 0.0641 s (1 committed, 2 discarded) |
| Tier-2 Futamura `claims-squares` compiled `.wasm` | 432 bytes, 6/6 parity reuses, 0.0132 s/turn avg (vs 0.078 s CPython-WASI) |
| CPython 3.15 WASI (`csv`+`json`+`walnut.sql`+`/workspace`+`undo`) | 0.0838 s exec (live pipe + `.pyc`), 0.0115 s `undo` |

CPython-WASI timing probes (`target/release/walnut`, CLI process startup
included): `print(1)` 51.5 ms (down from 132.5 ms); `1× walnut.reads` 73.3 ms
(down from 494.7 ms); `3× walnut.reads` 73.6 ms (down from 895.9 ms);
`10× walnut.reads` 74.5 ms (~0.13 ms per additional RPC over the live pipe).

All 10 workloads in `uv run python benchmark/longitudinal.py --native target/release/walnut --repeats 6`
passed with 6/6 skill reuses where eligible (`filter` in original/general,
`regional` in general, `squares` in general), verified `rejection` stayed
unpublished, and promoted `claims-squares` to Tier-2 WASM (~11–15 ms/turn vs
~71–86 ms/turn on CPython-WASI). All 5 Lean proofs (`formal/lean/*.lean`) and
all 6 TLC models (`WasmReplay`, `WasmReplayStall`, `Outbox`, `Runtime`,
`RuntimeStall`, `Scheduler`) passed with zero errors.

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
  and `/fs` + `/wasm` slash commands ([`src/chat.rs`](../src/chat.rs)).

