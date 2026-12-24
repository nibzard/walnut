# Experiment: Sandboxed Lua-in-WASM Computational Swarm & SQLite I/O Bottlenecks

Date: 2026-12-24
Branch: `exp/swarm-harness` (base `6cb05f2`)

## Summary

We benchmarked spawning 100 to 1,000 fresh sandboxed Lua 5.4.7-in-WASM actors (`wasm/lua/lua.wasm`, 253 KiB) across 1–32 worker threads under three SQLite I/O architectures (`shared_wal_rw`, `shared_wal_ro_batch` with/without per-thread read-only connection pooling, and `isolated_copy`), plus a 1,000-row real Hugging Face dataset benchmark (`fancyzhx/ag_news`).

Key findings:
- **1,000 sandboxed Lua-in-WASM actors finish in 132.2 ms (7,563 actors/s) at 32.7 MB peak RSS** when worker threads reuse read-only SQLite connections and the coordinator commits all 1,000 results in one transaction (`shared_wal_ro_batch`, `pool=true`, 8 threads, 0 `SQLITE_BUSY`, 0.7 MB written).
- **Direct concurrent writes (`shared_wal_rw`) hit a hard SQLite single-writer wall at ~300–380 actors/s** regardless of thread count (1 to 32 threads). At 32 threads / 1,000 actors, `SQLITE_BUSY` retries climb to 5,673 (64,228 with Walnut's short backoff), p99 balloons to 935 ms, and WAL writes amplify 100× (75.0 MB vs 0.7 MB).
- **Opening a fresh SQLite connection per actor is a hidden scaling bottleneck:** without pooling, `conn_p50` grows from 0.67 ms (1 thread) to 35.2 ms (32 threads). Reusing one read-only connection per worker thread speeds up 1,000 actors by **11.6×** (1,529 ms → 132.2 ms at 8 threads).
- **Full-copy isolation (`isolated_copy`, as in `isolate: true`) does not scale to 1,000 actors:** 50 actors on a ~2 MiB workspace already take 911 ms (8 threads), write 122 MB to disk, and peak at 114.5 MB RSS (316.5 MB at 32 threads). Extrapolated to 1,000 actors: ~18.2 s and ~2.45 GB disk churn (and 50+ GB for a 50 MiB workspace).
- **Hybrid Lua-filter → LLM-escalation on Hugging Face `ag_news` (1,000 rows):** 100 Lua actors × 10 rows ran in **161.2 ms** (1,000 actors × 1 row in **1.33 s** unpooled), kept **40.2% (402 rows)** at **86.3% accuracy** for $0 in LLM cost, extracted **2,921 entities**, and flagged the hard **59.8% (598 rows)** (54.2% Lua accuracy) for LLM escalation.

## Matrix Results (`benchmark/swarm_matrix.py`)

Command:
```sh
python3 benchmark/swarm_matrix.py --bin target/ci/walnut --repeat 1 \
  --actors 100 500 1000 --threads 1 4 8 16 32 \
  --grids rw ro copy rw-walnut ro-pool --out /tmp/swarm-matrix.json
```

### 1,000 Actors Summary Across Modes

| Mode | Threads | Wall (ms) | Actors/s | p50 (µs) | p99 (µs) | Commit (ms) | Busy Retries | Written (MB) | Peak RSS (MB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `shared_wal_rw` | 1 | 3,326.7 | 301 | 3,024 | 14,801 | — | 0 | 56.3 | 27.7 |
| `shared_wal_rw` | 8 | 3,240.5 | 309 | 10,007 | 333,391 | — | 2,460 | 73.6 | 36.7 |
| `shared_wal_rw` | 32 | 3,181.2 | 314 | 22,095 | 934,864 | — | 5,673 | 75.0 | 64.7 |
| `shared_wal_rw` (`backoff=walnut`) | 4 | 2,621.6 | 381 | 9,284 | 30,476 | — | 15,543 | 69.8 | 31.5 |
| `shared_wal_ro_batch` (unpooled) | 4 | 1,112.1 | 899 | 4,299 | 7,406 | 10.46 | 0 | 0.7 | 30.3 |
| `shared_wal_ro_batch` (unpooled) | 8 | 1,529.2 | 654 | 12,052 | 18,002 | 15.79 | 0 | 0.7 | 34.0 |
| `shared_wal_ro_batch` (`pool=true`) | 1 | 549.6 | 1,820 | 535 | 634 | 11.43 | 0 | 0.7 | 27.5 |
| `shared_wal_ro_batch` (`pool=true`) | 4 | 176.7 | 5,659 | 629 | 1,013 | 9.71 | 0 | 0.7 | 29.8 |
| **`shared_wal_ro_batch` (`pool=true`)** | **8** | **132.2** | **7,563** | **815** | **1,526** | **9.22** | **0** | **0.7** | **32.7** |
| `shared_wal_ro_batch` (`pool=true`) | 16 | 222.6 | 4,492 | 2,919 | 7,624 | 9.04 | 0 | 0.7 | 39.6 |
| `shared_wal_ro_batch` (`pool=true`) | 32 | 266.2 | 3,757 | 6,310 | 16,560 | 10.84 | 0 | 0.7 | 51.3 |
| `isolated_copy` (50 actors, actual) | 8 | 911.4 | 55 | 131,241 | 233,915 | — | 0 | 122.3 (disk) | 114.5 |
| `isolated_copy` (1,000 extrapolated) | 8 | ~18,228 | ~55 | — | — | — | 0 | ~2,446 (disk) | — |

## Hugging Face `fancyzhx/ag_news` Benchmark (`benchmark/swarm_hf.py`)

Dataset: 1,000 rows fetched from `https://datasets-server.huggingface.co/rows` (mean 250 chars; world 212, sports 142, business 174, tech 472; 905 KB workspace).

| Mode | Actors × Rows | Threads | Wall (ms) | Actors/s | p50 (µs) | Commit (ms) | Busy | Peak RSS (MB) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `shared_wal_rw` | 1,000 × 1 | 8 | 2,950.0 | 339 | 10,845 | — | 2,348 | 35.2 |
| `shared_wal_ro_batch` | 1,000 × 1 | 4 | 1,328.7 | 753 | 4,790 | 6.05 | 0 | 28.8 |
| `shared_wal_ro_batch` | 500 × 2 | 4 | 574.9 | 870 | 4,419 | 10.92 | 0 | 28.2 |
| `shared_wal_ro_batch` | 100 × 10 | 8 | 161.2 | 620 | 11,882 | 7.86 | 0 | 31.2 |
| `isolated_copy` | 50 × 20 | 8 | 896.2 | 56 | 131,327 | — | 0 | 60.2 |

Filter quality (identical across Mode A and Mode B):
- **Kept by Lua:** 402 / 1,000 (40.2%) at **86.3% accuracy** (347/402)
- **Escalated to LLM:** 598 / 1,000 (59.8%) — borderline 408, no_keyword 103, tie 87 (Lua accuracy on escalated rows: 54.2%)
- **Entities extracted:** 2,921 (2.92/row)

## Architectural Takeaways

1. **Read-only parallel fan-out + single-writer batch commit is the right primitive for computational swarms.** Keep a pool of `min(cores, 8)` read-only SQLite connections, run fresh Lua-in-WASM instances per slice, and commit results in one parent transaction.
2. **Oversubscribing threads hurts:** Peak throughput is at 8 threads (matching host cores); 16–32 threads degrade throughput due to CPU scheduling and Wasmtime store contention.
3. **Never use `isolate: true` full DB copies for large swarms:** Reserve full-copy isolation for small speculative races (2–10 candidates), or wait for CoW/page-overlay branches (`notes/walnut-cloud-spec.md` §5.1–5.2).
