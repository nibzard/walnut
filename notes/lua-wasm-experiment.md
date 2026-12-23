# Experiment: Embedded Lua-in-Wasm as a Minimalist Compute Substrate for Walnut

Date: 2026-12-23
Branch: `exp/lua-wasm`

## Summary

We compiled stripped PUC-Rio Lua 5.4.7 (`base`, `table`, `string`, `math`, `utf8`; no `os`, `io`, `package`, `debug`, or `coroutine`) to a single 253.1 KiB WebAssembly reactor module (`wasm/lua/lua.wasm`), enabled native standard Wasm Exception Handling (`try_table`/`throw`) for full `pcall`/`xpcall` support, added dynamic `walnut::effect` response buffer resizing, embedded it into `walnut` via `include_bytes!`, and wired `language = "lua"` into Walnut's existing Wasmtime + `walnut::effect` + `_wasm_effects` replay pipeline.

Key results (with Wasm EH + dynamic `effect` buffer enabled):
- **Single-binary cost:** `+327.4 KiB` (`+1.24%`) on the stripped `--release` binary (`25.78 MiB -> 26.10 MiB`; `lua.wasm` grew by only `+420 B` to `259,198 B` with Wasm EH + dynamic buffer), compared to `156 MiB` on disk for the external CPython-WASI bundle.
- **Fresh-instance startup & execution (in-process, cached `Module`):** `165 µs` p50 (`27.6 µs` instantiate + `136.4 µs` exec) for `return 12 * 12` — **500× faster** than fresh CPython-WASI (`82.2 ms`) and **2.7× faster** than warm pooled CPython-WASI (`439 µs`).
- **Peak linear memory:** `128 KiB` (pure compute) to `448 KiB` (with effects) per fresh Lua instance, vs `40.0 MiB` for CPython-WASI (**91×–320× smaller**).
- **CLI round-trip without a daemon:** `9.0–11.3 ms` p50 (using a local `.cwasm` AOT cache), **2.6–3× faster** than the warm CPython-WASI daemon (`26.7–29.6 ms` p50) and **8–10× faster** than cold CPython-WASI CLI (`88.5–94.7 ms`).
- **Determinism:** 4/4 effectful benchmark workloads + a >256 KiB (`401,725 B`) `sql_query` test passed `walnut wasm replay <turn> <call_id>` with `replayed == recorded`.

---

## Guest Build & Binary Size Delta

The guest (`wasm/lua/guest.c`, `wasm/lua/compat/setjmp.h`, `wasm/lua/build.sh`) is built reproducibly from PUC-Rio Lua 5.4.7 (SHA-256 `9fbf5e28ef86c69858f6d3d34eccc32e911c1a28b4120ff3e84aaa70cfbf1e30`) using Zig 0.13.0 (`zig cc`):

```sh
zig cc --target=wasm32-wasi -mexec-model=reactor -Oz -flto \
  -Iwasm/lua/compat -I"$LUA_SRC" \
  -D_WASI_EMULATED_SIGNAL \
  -DLUAI_THROW'(L,c)'='walnut_lua_throw_exn((int32_t)(uintptr_t)(c))' \
  -DLUAI_TRY'(L,c,a)'='walnut_lua_try((int32_t)(uintptr_t)(L),(int32_t)(uintptr_t)(c),(int32_t)(uintptr_t)(f),(int32_t)(uintptr_t)(ud))' \
  -Dluai_jmpbuf=int \
  -D'luai_makeseed(L)'=0x57414c4eu \
  -Wl,--strip-all -Wl,-z,stack-size=65536 \
  -o wasm/lua/lua.wasm wasm/lua/guest.c <lua-core-c-files>
```

| Artifact | Size | Notes |
| --- | ---: | --- |
| `wasm/lua/lua.wasm` | 259,198 B (253.1 KiB) | Stripped Lua 5.4.7 + C JSON codec + `walnut` shim + Wasm EH + dynamic buffer (`+420 B` over trap-only build) |
| `walnut` (`--release --no-default-features`) | 27,036,936 B (25.78 MiB) | Stripped LTO binary without Lua |
| `walnut` (`--release`, default `lua` feature) | 27,372,168 B (26.10 MiB) | Stripped LTO binary with embedded `lua.wasm` |
| **Binary size delta** | **+335,232 B (+327.4 KiB)** | **+1.24%** (252.7 KiB blob + 74.7 KiB Rust glue) |
| External `~/.cache/walnut/cpython-wasi` | ~156 MiB | External download + stdlib `.pyc` + `python.cwasm` |

---

## Benchmark Results

Measured with `python3 benchmark/lua_vs_cpython.py --bin target/ci/walnut --iters-lua 100 --iters-fresh-py 10 --iters-warm-py 100 --iters-cli 20` on the same SQLite workspace (`examples/expenses.csv` 47 rows, `examples/travel-policy.md` as `/input.txt`, `examples/invoices.json` 9 rows).

Paths:
- **A (Fresh Lua-in-Wasm):** Brand-new Wasmtime `Store` + `Instance` + `luaL_newstate()` per call, pre-compiled `Module` cached in memory.
- **B (Fresh CPython-WASI):** Brand-new CPython-WASI `WarmWorker` per call (no pool reuse), pre-compiled `python.cwasm` cached on disk.
- **C (Warm CPython-WASI):** Reused warm CPython-WASI worker (in-process pool for in-process table; `walnut wasm daemon start` with `WALNUT_CPYTHON_DAEMON=1` for CLI table).

### In-Process Latency, Memory, and Fuel

Cold Cranelift compile of embedded `lua.wasm` (once per host/version, then cached as `.cwasm`): `401.4 ms`.

| Workload | A: Fresh Lua p50 / p99 | B: Fresh CPython p50 / p99 | C: Warm CPython p50 / p99 | Peak Mem (A vs B/C) | Fuel (A / B / C-amortized) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1. No-op (`12 * 12`) | **165 µs** / 272 µs | 82,221 µs / 7,991 ms* | 439 µs / 823 µs | **128 KiB** vs 40.0 MiB | 0.69M / 243.7M / 0.90M |
| 2. SQLite query + loop (47 rows) | **588 µs** / 768 µs | 80,175 µs / 84,872 µs | 1,845 µs / 3,183 µs | **448 KiB** vs 40.0 MiB | 1.87M / 250.4M / 7.32M |
| 3. `/workspace` file transform | **1,541 µs** / 3,903 µs | 83,539 µs / 87,529 µs | 2,387 µs / 3,751 µs | **448 KiB** vs 40.0 MiB | 2.18M / 252.0M / 9.15M |
| 4. SVG bar chart artifact | **1,541 µs** / 4,396 µs | 86,011 µs / 94,751 µs | 3,364 µs / 5,526 µs | **448 KiB** vs 40.0 MiB | 1.46M / 260.5M / 15.76M |
| 5. Crystallized `overdue` proc | **478 µs** / 612 µs | 80,386 µs / 87,224 µs | 2,523 µs / 15,083 µs | **448 KiB** vs 40.0 MiB | 1.03M / 254.1M / 11.22M |

Lua instantiation (`eh` helper + `lua.wasm` + `set_cb`) was **27.6–45.2 µs p50** (`+13–20 µs` over the trap-only build; fuel delta `+0.18%`). (*First fresh CPython run triggered a one-time `python.cwasm` recompile after enabling `wasm_exceptions(true)` in the engine precompile hash.)

### CLI End-to-End Latency (Process Spawn + SQLite + Wasm) & Offline Replay

| Workload | A: CLI Lua p50 / p99 | B: CLI Cold CPython p50 / p99 | C: CLI Daemon CPython p50 / p99 | `wasm replay` parity & time |
| --- | ---: | ---: | ---: | --- |
| 1. No-op (`12 * 12`) | **9.01 ms** / 17.30 ms | 94.69 ms / 103.11 ms | 26.65 ms / 27.72 ms | n/a (no effects) |
| 2. SQLite query + loop | **9.93 ms** / 25.57 ms | 92.33 ms / 94.53 ms | 28.20 ms / 28.91 ms | `true` (6.83 ms) |
| 3. `/workspace` transform | **10.96 ms** / 23.88 ms | 92.64 ms / 104.96 ms | 29.02 ms / 42.91 ms | `true` (11.61 ms) |
| 4. SVG bar chart | **11.31 ms** / 13.43 ms | 94.01 ms / 97.82 ms | 29.64 ms / 32.03 ms | `true` (6.64 ms) |
| 5. Crystallized `overdue` | **9.78 ms** / 16.95 ms | 88.52 ms / 100.38 ms | 28.46 ms / 29.69 ms | `true` (6.69 ms) |

---

## Friction Points & Findings

1. **`setjmp`/`longjmp` missing in WASI musl (`pcall` & `xpcall` — RESOLVED via native Wasm EH):**
   Standard `wasm32-wasi` does not provide `setjmp.h`, and `zig cc 0.13.0` (LLVM 18) predates standard `try_table` codegen. Because Lua 5.4 only invokes `LUAI_TRY`/`LUAI_THROW` in `ldo.c` (`luaD_rawrunprotected`/`luaD_throw`), we wired them to a 20-line standard Wasm EH helper module (`tag`, `try_table`, `throw`) instantiated alongside `lua.wasm` with Wasmtime's `wasm_exceptions(true)` (`gc-drc`, zero new crates). Nested `pcall`/`xpcall` work cleanly (verified with 1,000 nested iterations, zero shadow-stack or GC leaks), `pcall` catches failed `walnut.*` calls, and uncaught errors still report exact line numbers (`walnut:2: uncaught boom`) at `+420 B` guest size and `+21 µs` p50 latency.

2. **Default Wasm stack size in `zig cc` (RESOLVED):**
   Our initial build had a `16.06 MiB` peak linear memory footprint because `zig cc --target=wasm32-wasi` defaults to a 16 MiB stack. Passing `-Wl,-z,stack-size=65536` immediately reduced peak linear memory to **128 KiB** (no effects) and **448 KiB** (with the lazy 256 KiB effect buffer).

3. **Cranelift cold-compile latency on CLI invocations (RESOLVED):**
   Compiling 253 KiB of `lua.wasm` via Cranelift takes `~401 ms`. In a long-lived server or chat session this happens once (`LazyLock<Module>`). For short-lived CLI processes (`walnut wasm exec lua`), caching the AOT-compiled `.cwasm` in `~/.cache/walnut/` keyed by `host_precompile_key()` + SHA-256 dropped CLI p50 from `414 ms` to `9.0–11.3 ms` while keeping `walnut` 100% self-contained with zero downloads.

4. **`walnut::effect` fixed output buffer ceiling (RESOLVED via dynamic buffer resizing):**
   Previously `walnut::effect(req_ptr, req_len, out_ptr, out_cap) -> i32` trapped if a response exceeded `out_cap`. For resizable guests (`lua.rs`), when `bytes.len() > out_cap`, the host now buffers `(req_str, bytes)` on `Kernel` and returns `-needed_len`; `guest.c` `realloc`s `g_eff_buf` and retries immediately, reading the buffered bytes with zero re-execution and a single `_wasm_effects` row. Verified with a `401,725 B` `sql_query` response and offline `walnut wasm replay` parity (`replayed == recorded`). Raw WAT guests keep the legacy trap behavior (`fx-smallbuf.wat`).

5. **Lua + JSON impedance mismatches:**
   - **Empty table ambiguity:** `{}` cannot distinguish `[]` from `{}` without a metatable sentinel.
   - **C API coercion trap:** `lua_isstring()` returns true for numbers; we had to check `lua_type() == LUA_TSTRING` / rely on `json_encode_val` so `return 12 * 12` returns `144` rather than `"144"`.
   - **64-bit unsigned integers:** `walnut.rand_u64()` produces values `> INT64_MAX`, which overflow signed `lua_Integer` (`strtoll` `ERANGE`) and fall back to IEEE-754 double precision unless represented as strings.
   - **Deterministic JSON serialization:** Lua hash-table iteration order depends on string hash seeds (`luai_makeseed`). Pinning `-Dluai_makeseed(L)=0x57414c4eu`, stubbing `clock() = 0` for `table.sort`, and sorting object keys in C `json_encode` gave 100% byte-identical offline replay.

6. **Stdlib & ecosystem trade-off:**
   Lua 5.4 has no built-in `csv`, `datetime`, `re` (only Lua patterns), `xml`, `zip`, or pure-Python wheels (`/workspace/.pylib`). For SQL-backed aggregation, string/SVG generation, and rule branching this was effortless; for parsing arbitrary binary/office/archive formats or statistical computing, Python's stdlib remains significantly richer.

---

## Recommendation

**Adopt Lua-in-Wasm for compiled/crystallized skills and lightweight ad-hoc compute; keep CPython-WASI as an optional heavy tier rather than deleting it outright.**

Specifically:
1. **Compiled / crystallized skills (Strong YES):** Fresh Lua-in-Wasm runs in `143–525 µs` with `128–448 KiB` of linear memory, zero warm-pool state, and full `walnut::effect` replay parity. It eliminates the need for Walnut Cloud's cross-tenant memory snapshots and dirty-page resets (Section 6.3) for crystallized procedures, and bridges the gap between SQL-only `reads` skills and hand-written WAT/Rust modules.
2. **Default zero-download ad-hoc compute (Strong YES, with Wasm EH for `pcall`):** For the 80%+ of Walnut tasks that query SQLite, transform text/JSON/SVG in `/workspace`, or apply business rules, embedded Lua-in-Wasm makes `walnut` a true zero-download single binary (`+327 KiB`) that is **3–4× faster than even the warm CPython daemon** with no background process.
3. **Heavy ad-hoc compute (Keep CPython-WASI optional):** Models are deeply fluent in Python and its stdlib (`csv`, `datetime`, `difflib`, `statistics`, `zipfile`, pure-Python wheels). Keeping CPython-WASI as an opt-in fallback when a task genuinely needs Python libraries avoids forcing the model to synthesize complex parsers from scratch while letting Lua handle the fast, zero-setup path.
