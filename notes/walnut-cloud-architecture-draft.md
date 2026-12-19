# Archived Walnut Cloud architecture draft

Superseded on 2026-12-17 by the [long-term vision](walnut-cloud-spec.md).
Use the [single-node spec](walnut-cloud-v1.md) for implementation.
This archive preserves proposed designs, examples, and estimates for reference.
Its claims about current behavior, safety, and performance are unverified.

## Table of Contents

- [Layer 0 — One-Line Pitch & Executive Summary](#layer-0--one-line-pitch--executive-summary)
- [Layer 1 — Basic Concepts & Jobs to Be Done](#layer-1--basic-concepts--jobs-to-be-done)
  - [1. Basic Concepts](#1-basic-concepts)
  - [2. Jobs to Be Done (JTBD)](#2-jobs-to-be-done-jtbd)
- [Layer 2 — System Architecture & Implementation Strategy](#layer-2--system-architecture--implementation-strategy)
  - [3. High-Level System Topology](#3-high-level-system-topology)
  - [4. Architectural Principles & Non-Goals](#4-architectural-principles--non-goals)
  - [5. Language, Runtime & Dependency Strategy](#5-language-runtime--dependency-strategy)
- [Layer 3 — Deep Technical & Subsystem Specifications](#layer-3--deep-technical--subsystem-specifications)
  - [6. Execution Engine, Hibernation & Scheduling (`walnutd`)](#6-execution-engine-hibernation--scheduling-walnutd)
  - [7. Storage Fabric: Page-Sharded SQLite & O(1) Branching (`walnut_vfs`)](#7-storage-fabric-page-sharded-sqlite--o1-branching-walnut_vfs)
  - [8. Compute Sandboxing: 3-Tier Execution & 50 µs CoW CPython-WASI](#8-compute-sandboxing-3-tier-execution--50-µs-cow-cpython-wasi)
  - [9. Stateless Edge, Egress Gateway & Within-Tenant Security](#9-stateless-edge-egress-gateway--within-tenant-security)
  - [10. The Native A2A Mesh Protocol](#10-the-native-a2a-mesh-protocol)
  - [11. Developer Experience, Public API Contract & Observability](#11-developer-experience-public-api-contract--observability)
- [Layer 4 — Verification, Economics & Implementation Roadmap](#layer-4--verification-economics--implementation-roadmap)
  - [12. Correctness, Formal Verification & Deterministic Simulation](#12-correctness-formal-verification--deterministic-simulation)
  - [13. Density, Latency Budgets & Unit Economics](#13-density-latency-budgets--unit-economics)
  - [14. Incremental Build Roadmap](#14-incremental-build-roadmap)
  - [15. Open Design Risks & Research Questions](#15-open-design-risks--research-questions)

---

# Layer 0 — One-Line Pitch & Executive Summary

## One-Line Pitch

**Walnut Cloud is a tightly coupled, scale-to-zero Durable Objects and Workers platform purpose-built for AI agents—where every agent is an ACID SQLite workspace that hibernates to zero RAM while waiting on LLMs, wakes into 50-microsecond Copy-on-Write Python or sub-millisecond compiled WASM, forks speculatively in O(1), and collaborates across a zero-copy Agent-to-Agent mesh.**

## Executive Summary

Today's agent infrastructure treats stateful AI agents like heavyweight web apps: one Docker container or Firecracker VM per agent, 256–512 MB of idle RAM burned while waiting 15 seconds for an LLM stream, slow cold boots, ad-hoc external databases, and fragile English-over-HTTP webhooks between agents.

Walnut already solved the local half of this problem inside a single SQLite file: transactional state, content-addressed virtual filesystem (`fs_blobs` / `fs_entries`), deterministic effect journaling (`_wasm_effects`), reversible `_undo`, speculative `branch race`, Futamura Tier-2 WASM skill compilation (`_wasm_artifacts`), schedules, outbox delivery, and typed peer messaging (`_team_peers` / `_team_outbox`).

**Walnut Cloud** lifts those exact primitives into a bare-metal, minimal-dependency cloud runtime that fuses the **Cloudflare Durable Objects** storage/actor model with the **Cloudflare Workers** sub-millisecond compute model, adding four capabilities native to AI agents:

1. **Zero-RAM LLM Hibernation:** Because every Walnut effect commits before network I/O, an agent evicts itself completely while a stateless Edge/Egress Gateway streams LLM tokens directly to the user and holds all API secrets off worker nodes.
2. **Page-Sharded SQLite with O(1) Branching:** A custom 4 KB Copy-on-Write SQLite VFS backed by NVMe quorum WAL and content-addressed S3/R2 storage deduplicates millions of idle agents and makes speculative branching (`branch race`, isolated team workers) a 64-bit pointer copy.
3. **50 µs CoW CPython-WASI + Futamura Self-Compilation:** Pre-initialized CPython WASI memory snapshots instantiate via Copy-on-Write in microseconds, while repeated agent workflows automatically compile into verified Tier-2 WASM workers that run in < 1 ms with zero LLM tokens.
4. **Native A2A Mesh with Protocol Crystallization:** Agents exchange cryptographically scoped capabilities, budget escrows, 64-byte zero-copy workspace snapshots, verified WASM skills, and contract-checked tasks—and hot inter-agent English conversations self-compile into sub-millisecond typed RPCs.

### Target System Envelopes (Per 64-Core / 256 GB RAM / 2×4 TB NVMe Node)

| Metric | Target |
| --- | --- |
| Server runtime binary (`walnutd`) | 2–4 MB stripped (down from 26 MB CLI) |
| Idle / Cold Durable Agents per cluster | Millions (0 bytes RAM; deduplicated 4 KB pages on S3/R2) |
| Concurrently hibernating in-flight turns | 100,000+ per node (~0–4 KB state at Edge/Gateway) |
| Tier-0 wakeup (SQL / `fast_req` / compiled WASM) | < 0.5 ms p50 (< 2 ms p99 from NVMe) |
| Tier-1 wakeup (fresh isolated CoW CPython-WASI) | 50–200 µs (dirty pages only, ~64–512 KB RAM) |
| O(1) speculative branch fork (`branch race`) | < 50 µs (pointer copy + dirty-page overlay) |
| Local-to-cloud fidelity | 100% standard `.sqlite` export/import (`walnut push` / `pull`) |

---

# Layer 1 — Basic Concepts & Jobs to Be Done

## 1. Basic Concepts

If you understand **Cloudflare Durable Objects**, **Cloudflare Workers**, and **Git branches**, you already understand Walnut Cloud.

### 1.1 Durable Agent (= Durable Object + SQLite Workspace)
Every agent instance (`agent_id`) is a **single-writer, strongly consistent Durable Object** backed by one logical SQLite database ([sql/schema.sql](../sql/schema.sql)). That database holds everything the agent knows or has done: user tables, `/workspace` files (`fs_blobs`, `fs_entries`), conversation log (`_log`), FTS5 recall index (`_recall`), learned skills (`skills`, `_wasm_artifacts`), undo log (`_undo`), durable schedules (`_wakeups`), transactional outbox (`outbox`), and peer mailboxes (`_team_inbox`, `_team_outbox`).

When nobody is talking to the agent and no alarm is due, it consumes **zero CPU and zero RAM**. Its state rests safely as immutable 4 KB pages in object storage.

### 1.2 Hibernating Turn (= Durable Execution Without Burning RAM)
Agents spend ~95% of their wall-clock lifetime waiting on external I/O (LLM token streams, MCP tools, webhooks, peer replies, or timers). Walnut enforces a strict rule: **commit state and a pending `_wasm_effects` row before doing any network I/O**.

In Walnut Cloud, that rule enables **complete turn hibernation**: the moment an agent initiates an LLM call or awaits a peer `task`, its compute state is dropped from RAM. The Edge/Egress layer holds the open TCP/SSE stream and wakes the Durable Agent only when a tool call, completed message, webhook, or timer arrives.

### 1.3 Three-Tier Compute Ladder
Not every step needs an LLM or a Python interpreter. Every agent turn routes down the cheapest tier capable of answering:
- **Tier 0 — Sub-Millisecond Deterministic Compute:** Direct SQL queries, `fast_req` tool dispatch, and **Futamura Tier-2 compiled WASM skills**. Zero Python boot, zero LLM tokens, microseconds of execution.
- **Tier 1 — 50 µs CoW CPython-WASI Sandbox:** Full Python 3.15 + stdlib + `/workspace/.pylib` pure-Python packages running inside a fuel-metered WebAssembly sandbox instantiated via Copy-on-Write from a pre-imported golden memory snapshot.
- **Tier 2 — LLM Reasoning & Planning:** External frontier or cheap decision models (`Luna`) invoked asynchronously through the Egress Gateway while the Durable Agent hibernates.

### 1.4 O(1) Speculative Branching
Because the database is stored as a tree of immutable 4 KB pages, forking an entire agent workspace costs almost nothing. An agent can spawn *N* parallel speculative branches (`branch race`) or isolated sub-agent workspaces (`team_isolate`), verify each candidate with a read-only `verify_sql` predicate, atomically merge the winner via 3-way row/file conflict checks, and discard all losers instantaneously.

### 1.5 Futamura Self-Compilation (Inference → Computation)
Every recurring task is an opportunity to compile inference into deterministic code ([notes/futamura.md](futamura.md)). When an agent solves the same class of query repeatedly, Walnut synthesizes a candidate SQL or WASM procedure, tests it on past and holdout examples, and promotes verified procedures into `_wasm_artifacts`. Over time, an agent's hot paths automatically transform from slow, expensive LLM turns into sub-millisecond Cloudflare-Worker-style WASM endpoints—with automatic fallback to the LLM if schema or edge cases change.

### 1.6 The Native A2A Mesh
Instead of unstructured JSON webhooks, Durable Agents on Walnut Cloud communicate over a **native, zero-trust binary mesh** supporting five typed exchanges:
1. `message` / `event` (async pub-sub & direct mail)
2. `task` (durable RPC carrying a budget escrow + `verify_sql`/WASM acceptance contract)
3. `snapshot` / `branch` (passing 100 MB workspaces via a 64-byte content hash + signed read capability)
4. `fact` (structured claims with cryptographic source evidence hashes and TTLs)
5. `skill` (sharing verified ~500-byte WASM skills across agents without sharing private data)

Hot inter-agent `task` patterns also undergo **Protocol Crystallization**: two agents that start conversing in English automatically graduate to sub-millisecond typed WASM RPC calls.

---

## 2. Jobs to Be Done (JTBD)

### Job 1: "Give every end-user their own persistent, stateful AI agent without paying for idle containers."
* **Who:** SaaS founders and product teams embedding long-lived personal/workspace agents for 10,000–1,000,000 customers.
* **Today's pain:** Spinning up a container per user costs dollars/user/month even when users are asleep; stateless serverless functions lose workspace files, history, schedules, and mid-turn crash recovery.
* **Walnut Cloud outcome:** Provision 1,000,000 Durable Agents instantly at near-zero idle cost. Each user gets an isolated SQLite workspace, `/workspace` filesystem, scheduled background monitors, and instant undo—paying compute only for active milliseconds.

### Job 2: "Develop an agent locally in one SQLite file and deploy it to production with zero rewrite."
* **Who:** Individual engineers and AI builders.
* **Today's pain:** Local prototypes use SQLite and local Python scripts; production requires rewriting everything around Redis, Postgres, Celery/Temporal, S3, and Kubernetes.
* **Walnut Cloud outcome:** Run `walnut` locally on `agent.db`, inspect tables with `sqlite3`, verify behavior with `smoke/run.py`, then run `walnut push agent.db` to turn it into a live, globally routable Durable Object—and `walnut pull` any production agent back to a laptop for offline deterministic replay (`walnut wasm replay`).

### Job 3: "Run a 'Living Org Chart' of domain-isolated department agents that collaborate safely."
* **Who:** Operations, finance, legal, support, and engineering teams automating cross-functional workflows.
* **Today's pain:** Putting every company tool into one mega-agent creates a security nightmare (prompt injection leaks payroll data); splitting agents into separate apps destroys shared state and auditability.
* **Walnut Cloud outcome:** Deploy separate Durable Agents (`acme/finance`, `acme/legal`, `acme/support`, `acme/ops`), each owning its own SQLite domain and sitting at 0 bytes RAM until woken by a webhook, cron schedule, or peer `task`. Agents exchange policy-enforced `fact`s and contract-verified `task`s with hard dollar caps, provenance hashes, and zero credential exposure.

### Job 4: "Fan out 100 parallel agents over a shared dataset, verify results deterministically, and merge cleanly."
* **Who:** Data analysts, auditors, researchers, and coding/review teams.
* **Today's pain:** Fanning out sub-agents requires duplicating huge datasets to blob storage, manually orchestrating retries, and dealing with corrupted partial outputs.
* **Walnut Cloud outcome:** Fork 100 O(1) CoW branches across the cluster in milliseconds, run independent analyses or `branch race` candidates under split budget escrows, gate acceptance with `verify_sql`, and commit clean 3-way row/file merges atomically into the parent workspace.

### Job 5: "Turn recurring expensive LLM workflows into fast, cheap, deterministic APIs automatically."
* **Who:** Teams facing runaway LLM bills and multi-second tail latencies on repetitive operational workflows.
* **Today's pain:** Engineering teams must manually profile agent logs and hand-code deterministic microservices to replace expensive agent loops.
* **Walnut Cloud outcome:** Walnut's Futamura promotion and A2A Protocol Crystallization continuously compile verified recurring patterns into sub-millisecond Tier-2 WASM endpoints—cutting token spend and latency by orders of magnitude while automatically falling back to the model when inputs drift.

---

# Layer 2 — System Architecture & Implementation Strategy

## 3. High-Level System Topology

Walnut Cloud separates the **stateless, network-facing, secret-holding perimeter** from the **stateful, ultra-dense, zero-secret compute cells** and the **content-addressed storage fabric**.

```mermaid
flowchart TB
    subgraph External["External World"]
        Users["Users / WebSockets / CLI"]
        Webhooks["Inbound Webhooks / Cron"]
        LLMs["LLM APIs / MCP Servers / External A2A"]
    end

    subgraph Edge["Stateless Edge & Egress Gateway (DMZ)"]
        Ingress["TLS Ingress & Auth"]
        SSE["SSE Stream Pass-Through & Turn Buffer"]
        Vault["Secret Vault Injector & SSRF / Budget Gate"]
        Bridge["External A2A / MCP Protocol Bridge"]
    end

    subgraph Control["Control Plane"]
        Router["Consistent-Hash & Load-Aware Shard Router"]
        Leases["Fenced Lease Coordinator (epoch)"]
        Alarms["Distributed Alarm Index (Timer Wheel)"]
        Registry["Org Agent Registry & Discovery"]
    end

    subgraph Readers["Stateless Read-Only Viewers"]
        RO["Snapshot Read Replicas (No Writer Wake)"]
    end

    subgraph Cells["Walnut Compute Nodes (MicroVM Cells, Thread-per-Core)"]
        subgraph NodeA["Walnut Node A (walnutd)"]
            Core0["Core 0: io_uring + Fibers"]
            VFS["walnut_vfs (4KB CoW Page Map)"]
            Tier0["Tier 0: SQLite + fast_req + WASM JIT"]
            Tier1["Tier 1: CoW CPython-WASI Snapshot Pool"]
            MeshA["Binary A2A Mesh Router"]
        end
        subgraph NodeB["Walnut Node B (walnutd)"]
            Core1["Core 0..N + Local Actors"]
            MeshB["Binary A2A Mesh Router"]
        end
    end

    subgraph Storage["Storage Fabric"]
        NVMe["L2 Local NVMe Cache + Quorum WAL"]
        Obj["L3 S3 / R2 Content-Addressed Pages, Large Blobs & GC"]
    end

    Users --> Ingress
    Webhooks --> Ingress
    Ingress --> SSE
    Ingress --> Bridge
    Ingress --> RO
    SSE <--> Vault
    Vault <--> LLMs
    Bridge <--> LLMs

    SSE --> Router
    Bridge --> Router
    Alarms -->|"Due Wakeup"| Router
    Router <--> Leases
    Router <--> Registry
    Router --> NodeA
    Router --> NodeB

    MeshA <-->|"Binary RPC + 64B Snapshot Hashes"| MeshB
    Core0 --> VFS
    Core0 --> Tier0
    Core0 --> Tier1
    Core0 --> MeshA
    VFS -->|"WAL-Tailed _wakeups"| Alarms
    VFS --> NVMe
    NVMe -->|"Async Compaction"| Obj
    VFS -.->|"Cold Hydrate"| Obj
    RO -.->|"Immutable root_hash"| Obj
```

### Component Responsibilities at a Glance

1. **Stateless Edge & Egress Gateway:** Terminates public TLS, authenticates users, holds and injects real API credentials (`OPENAI_API_KEY`, Slack/MCP OAuth tokens), enforces SSRF IP pinning, prompt-injection egress guardrails, and spend limits, pools outbound HTTP/2 connections, streams LLM SSE tokens directly to users while Durable Agents hibernate, and bridges external HTTP A2A/MCP traffic to the internal binary mesh.
2. **Control Plane:** Maintains load-aware `agent_id → shard → (node, core)` placement, issues monotonic `epoch` fencing leases for single-writer guarantees, operates the external **Distributed Alarm Index** so cold agents wake on schedule, hosts the org agent discovery/skill catalog, and manages multi-region placement rules.
3. **Stateless Read-Only Viewers:** Mount any agent's latest immutable `AgentManifest` (`root_hash`) directly from L2/L3 storage to serve dashboards, BI queries, and fan-out reads without touching or waking the single-writer core.
4. **Walnut Compute Nodes (`walnutd`):** Ultra-dense, thread-per-core `io_uring` workers running inside KVM microVM cells. Each core hosts thousands of Durable Objects using a lock-free L1 page cache, custom `walnut_vfs`, baseline WASM JIT, CoW CPython-WASI snapshot pool, and binary A2A mesh router.
5. **Storage Fabric:** 4 KB page-sharded storage split across L1 per-core RAM, L2 raw NVMe + configurable Quorum WAL, and L3 S3/R2 content-addressed immutable pages, out-of-band large blobs (> 64 KB), and background GC.

---

## 4. Architectural Principles & Non-Goals

### Core Principles
1. **Strict Effect-Before-Network Discipline:** Every Durable Object state change commits with its journal row (`_wasm_effects`, `_team_outbox`, `outbox`) *before* any external I/O. Write transactions never span network calls.
2. **Zero Ambient Authority & Zero Secrets on Workers:** Compute nodes never possess raw customer LLM or third-party API secrets. Capabilities are cryptographically scoped, monotonic (attenuation-only), and enforced by the runtime fabric—never by prompt text.
3. **Bitter Lesson + Self-Compilation:** Keep the host runtime small, general, and fixed. Express agent workflows in SQL, Python, and versioned system WASM; compile repeated inference into verified Tier-2 WASM automatically.
4. **Shared-Nothing, Single-Writer Core Affinity:** One `(node, core)` owns an `agent_id` at a time. Eliminate cross-core locks inside the hot execution path; solve fault tolerance via fenced leases and deterministic WAL replay.
5. **Local = Cloud Parity:** Every cloud Durable Object remains a valid SQLite workspace compatible with local `walnut` CLI tooling, `sqlite3` inspection, and offline `walnut wasm replay`.
6. **Verify Before Shipping:** Every distributed protocol invariant (leases, WAL quorum, escrow conservation, 3-way branch merge, A2A delivery) is backed by TLA+/Lean specifications and a single-threaded Deterministic Simulation Testing (DST) harness.

### Explicit Non-Goals
* **Not a general-purpose container host:** Arbitrary Linux binaries, native `.so`/`.pyd` C extensions inside Python, or long-running background daemons inside tenant workspaces are out of scope (enforced already by Walnut's pure-Python `.pylib` policy).
* **Not a distributed multi-master SQL database:** Each Durable Object is strictly single-writer (optimized for KBs to low GBs per agent). Multi-agent collaboration happens via typed A2A messages, zero-copy read snapshots, and 3-way branch merges—not distributed 2PC across shards.
* **Not a hand-written SQL query engine:** Rewriting SQLite's planner, optimizer, FTS5, and JSON1 engine from scratch in assembly offers negative ROI and high corruption risk; we replace *storage/VFS*, not SQLite's query engine.

---

## 5. Language, Runtime & Dependency Strategy

A key goal of this architecture is shedding the dependency bloat that makes today's Walnut CLI binary **26 MB** (driven by `wasmtime`/Cranelift, `syntect`, `calamine`, `ureq`/`rustls`, `regex`, `jiff`, `chrono`, and `rustyline`) while keeping the codebase maintainable and secure for multi-tenant execution.

### 5.1 Layered Language Choice

| Subsystem | Recommended Language | Rationale |
| --- | --- | --- |
| **Compute Node Runtime (`walnutd`)** | **Zig** *(clean-slate ideal)* or **Stripped Rust** *(incremental ideal)* | See detailed comparison below. Both deliver 2–4 MB static Linux binaries, direct `io_uring`, and zero bloat. |
| **Hot-Path Primitives (~200–500 LOC)** | **Inline Assembly (`x86_64` / `aarch64`)** | Used *only* where the compiler cannot express the abstraction cleanly: ~15-instruction cooperative fiber context switch, Intel PKU `wrpkru` / ARM POE domain flips, and SIMD JSON/SSE framing scans. |
| **Embedded SQL Engine** | **Single Stripped `sqlite3.c`** | Compiled statically with `-DSQLITE_OMIT_*` flags, `SQLITE_THREADSAFE=0` (single-writer core affinity!), deterministic PRNG, `PRAGMA trusted_schema=OFF`, `sqlite3_progress_handler`, and hard heap caps. |
| **WASM Engine** | **Single-Pass Baseline JIT** | Replace Cranelift with a fast baseline compiler (e.g., Wasmtime **Winch** or a dedicated minimal Zig/Rust baseline JIT targeting core WASM 1.0 + WASI Preview 1). |
| **Walnut Orchestration Brain** | **System WASM + Embedded SQL** | Chat loop, prompt construction, compaction, MCP JSON-RPC framing, `.xlsx` ingestion, and Futamura heuristics run as versioned, hot-swappable system WASM/SQL bundles inside the runtime. |
| **Edge / Egress Gateway & Control Plane** | **Rust** (or **Go**) | Network-facing TLS 1.3, HTTP/2/3 pooling, OAuth/secret vault integration, and cluster lease coordination benefit massively from memory safety and battle-tested TLS stacks (`rustls` / Go `crypto/tls`). |

### 5.2 Zig vs. Stripped Rust for `walnutd`

| Dimension | Zig (`walnutd` clean-slate) | Stripped Rust (`walnutd` incremental) |
| --- | --- | --- |
| **Memory model** | Explicit `Allocator` parameter everywhere; natural fit for Process / Turn / Scratch arenas (TigerBeetle pattern). | Requires discipline (`bumpalo` / custom arenas), though `no_std`-style crates work well. |
| **C / `sqlite3.c` interop** | First-class (`@cImport` + built-in `zig cc`, zero bindgen/C-toolchain friction). | Good via `cc` crate + raw FFI, slightly more glue. |
| **Multi-tenant memory safety** | Runtime bounds checks in `ReleaseSafe`, but manual lifetime discipline (higher risk of UAF in complex async state). | Compile-time borrow checker eliminates UAF and data races across complex fiber/VFS state machines. |
| **Code reuse from current Walnut** | None (clean-room port; Walnut logic moves to system WASM). | High reuse of [src/wasm/compile.rs](../src/wasm/compile.rs), [src/wasm/fast_req.rs](../src/wasm/fast_req.rs), [src/wasm/branch.rs](../src/wasm/branch.rs), [src/replay.rs](../src/replay.rs). |
| **Binary size & compile speed** | ~1.5–2.5 MB static binary (incl. `sqlite3.o`); sub-second incremental builds. | ~2.5–4.5 MB static binary (incl. `sqlite3.o` + Winch); fast builds without Cranelift. |

**Recommendation:** Use **Stripped Rust** for Phase 1–2 if maximizing safety and time-to-first-prototype by reusing Walnut's existing compiler/merge logic; choose **Zig** if starting a clean-room, zero-dependency, TigerBeetle-style deterministic runtime from day one. In both cases, **strictly zero third-party crates** are allowed in the core runtime loop outside the stripped `sqlite3.c` amalgamation and baseline WASM compiler.

### 5.3 Dependency Elimination Matrix (vs. Current [Cargo.toml](../Cargo.toml))

| Current Crate(s) | Cloud Replacement | Savings |
| --- | --- | --- |
| `wasmtime` (Cranelift) + `wasmtime-wasi` P2 + `wat` | Baseline JIT (Winch / custom) + WASI P1 shim only | ~14 MB binary, 10× faster compile |
| `syntect` + `pulldown-cmark` + `rustyline` + `unicode-width` | CLI-only; completely removed from `walnutd` | ~4 MB binary |
| `calamine` + `zip` + `csv-core` + `encoding_rs` | Moved into pure-Python / WASM ingestion skills | ~2 MB binary |
| `ureq` + `rustls` + `url` | Moved out of `walnutd` into stateless Edge/Egress Gateway | ~2.5 MB binary + zero TLS in workers |
| `regex` | Static scanners + tiny linear-time Thompson NFA for dynamic policy regexes | ~1.5 MB binary |
| `jiff` + `chrono` | Unix epoch seconds (`i64`) in kernel; TZ formatting in CLI/WASM | ~1 MB binary |
| `rusqlite` (bundled default) | Custom stripped `sqlite3.c` + `walnut_vfs` (no OS filesystem VFS) | ~50% smaller SQLite + O(1) branching |

---

# Layer 3 — Deep Technical & Subsystem Specifications

## 6. Execution Engine, Hibernation & Scheduling (`walnutd`)

### 6.1 Thread-per-Core Shared-Nothing Architecture
Each `walnutd` process pins **1 OS thread per physical vCPU core** (`sched_setaffinity`). Every core owns:
* Its own Linux **`io_uring`** ring (submission queue + completion queue) for NVMe I/O, mesh TCP/QUIC sockets, and Egress RPC pipes.
* Its own **L1 Page Cache** (fixed pre-allocated slab of 4 KB pages, managed by a clock/S3-FIFO eviction policy—zero `malloc` during steady state).
* Its own **Active Actor Table** (`hash_map<agent_id, *ActorSlot>`), containing only agents currently assigned to this core by the consistent-hash shard ring.
* Its own **Cooperative Fiber Scheduler** running 8–16 KB green stacks. Context switches between active fibers take ~15 instructions (save/restore 6 callee-saved registers + stack pointer `rsp`).

Because an `agent_id` is pinned to exactly one core under a fenced lease, **no locks or atomic CAS operations** occur while reading or mutating an agent's SQLite pages, effect journal, or memory arenas.

### 6.2 Three-Arena Memory Discipline
To guarantee deterministic tail latency and eliminate heap fragmentation across tens of thousands of turns, `walnutd` forbids arbitrary global heap allocation in the hot path and uses three fixed arenas per core:
1. **Node Static Arena (allocated once at boot):** L1 page cache frames, golden CPython-WASI snapshot pages, shared read-only JIT code cache, and `io_uring` registered fixed buffers (`IORING_REGISTER_BUFFERS`).
2. **Actor Slot Arena (~2–4 KB per resident hot actor):** Actor metadata (`agent_id`, `epoch`, current `root_page_hash`, open SQLite handle state, active branch overlay pointers, pending inbox sequence). Evicted back to the free list when the actor hibernates.
3. **Turn Bump Arena (reset in 1 instruction at turn end):** Scratch buffers for JSON/binary envelope parsing, SQL bind parameters, temporary query rows, and outbound effect payloads. Capped per turn (e.g., 4 MB default) to prevent OOM DoS.

### 6.3 Three-State Agent Lifecycle & Exact Turn Trace

```mermaid
stateDiagram-v2
    [*] --> Cold: "0 B RAM (Pages on S3/R2)"
    Cold --> HotBurst: "Message / Webhook / Alarm arrives"
    HotBurst --> Hibernating: "Commit pending _wasm_effects + emit Egress/A2A"
    Hibernating --> HotBurst: "LLM tool_call / turn_end / A2A reply arrives"
    HotBurst --> Cold: "Turn finished + idle TTL expired (flush L1)"
    Hibernating --> Cold: "Evict ActorSlot (0 B on worker; Edge holds stream)"
```

#### Step-by-Step Trace of a Hibernating LLM Turn
1. **Wakeup (`t = 0.0 ms`):** User sends a message over WebSocket to the Edge Gateway. Edge routes `(agent_id, payload)` via the Shard Router to `(Node 7, Core 3)`.
2. **Hydrate (`t = 0.3 ms`):** Core 3 checks its Active Actor Table. Miss → allocates an `ActorSlot`, verifies its `epoch` lease, loads the agent's root page manifest from L2 NVMe (or L3 S3/R2 on full cold start), and attaches a single-threaded `sqlite3*` handle backed by `walnut_vfs`.
3. **Turn Start & Fast-Path Check (`t = 0.6 ms`):** Core 3 commits the user message to `_log`, checks whether a verified Tier-2 compiled skill matches the request ([sql/route.sql](../sql/route.sql)).
   - *If matched:* Executes Tier-0 WASM skill in ~0.1 ms, commits result, replies to user, done! Zero LLM tokens spent.
4. **LLM Dispatch & Commit-Before-Network (`t = 1.2 ms`):** No compiled skill matched. System WASM builds the prompt from SQLite, inserts a pending row into `_wasm_effects` (`response IS NULL, ok IS NULL`), commits the WAL batch to the 2-of-3 AZ Quorum WAL (~0.8 ms), and emits an `EgressLLMRequest(agent_id, epoch, turn_id, call_id, secret_handle, messages)` to the Egress Gateway.
5. **Hibernation (`t = 2.1 ms`):** Core 3 releases the Turn Bump Arena and marks the ActorSlot hibernating (or evicts it completely to **0 bytes RAM**).
6. **Streaming (`t = 2.1 ms .. 14,000 ms`):** The Egress Gateway injects the real API key, calls the LLM over a pooled HTTP/2 connection, streams text tokens directly to the user's WebSocket, and buffers the assistant response. **Node 7 consumes zero CPU and zero RAM for this agent during all 14 seconds.**
7. **Tool Call Wakeup (`t = 14,000 ms`):** LLM emits a `python` tool call. Egress delivers the completed tool-call payload to Core 3. Core 3 re-hydrates the ActorSlot, writes the LLM response to `_log`, instantiates a **Tier-1 CoW CPython-WASI** sandbox in ~80 µs, executes the script against virtual `/workspace` and SQLite, commits `_wasm_effects` + `_undo` + dirty pages to the Quorum WAL, resets the CoW pages via `madvise(MADV_DONTNEED)`, and loops back to Step 4 or finishes the turn.

### 6.4 Long-Lived Human-in-the-Loop Approval Hibernation (`policy='ask'`)
In local Walnut ([src/approval.rs](../src/approval.rs)), destructive SQL, sensitive webhooks, and `policy='ask'` MCP tools prompt synchronously on stdin. In the cloud, a human approver may take **minutes, hours, or days** to respond via Slack, email, mobile push, or a web console:

1. **Suspend & Hibernate:** When an action hits an `ask` policy gate, the agent commits a pending `_wasm_effects` row (`kind = 'approval_wait', response IS NULL`) alongside a signed, single-use `approval_token` (scoped to `(agent_id, turn_id, call_id, action_digest, expires_at)`), registers an expiration alarm in the Distributed Alarm Index, dispatches a notification webhook/event through Egress, and **evicts itself to 0 bytes RAM**.
2. **Deterministic Resume or Expiry:**
   * **Approved/Denied:** The human clicks Approve or Deny; Edge validates the caller's RBAC identity + `approval_token` signature and routes `ApprovalDecision(token, decision, approver_id, note)` to the agent. The agent wakes, verifies `action_digest` matches the pending effect, records the audit decision in `_log`, and either executes the gated tool or returns the denial to the LLM to continue the turn.
   * **Expired:** If `expires_at` fires first via the Alarm Index, the agent wakes, marks the effect denied (`timeout`), and notifies the user/coordinator cleanly.

### 6.5 Cold-Agent Scheduling: Distributed Timer Wheel & External Alarm Index
Walnut persists schedules inside each agent's SQLite database (`_wakeups`, `_team_schedules`). Because cold agents sit at 0 bytes RAM on S3/R2, the cluster cannot scan 1,000,000 SQLite files to discover due timers.

* **WAL-Tailed Alarm Mirroring:** Whenever an agent's WAL batch mutates `_wakeups` or `_team_schedules`, `walnut_vfs` extracts compact **Alarm Delta Records** (`UPSERT(due_at_ms, agent_id, wake_id, exact_timing)` / `DELETE(agent_id, wake_id)`) directly alongside `outbox_records` in the committed WAL batch.
* **Partitioned Distributed Timer Wheel:** Alarm deltas feed into a sharded, Raft-backed **Alarm Index** partitioned by `(time_bucket, shard_id)` (1-minute coarse buckets on disk, 1-second in-memory hierarchical timing wheels for the upcoming window).
* **Fire Semantics & Jitter:**
  * When `due_at_ms` arrives, the Alarm Index emits a `WakeAlarm(agent_id, wake_id, fired_at)` to the Shard Router, waking the cold agent and running `walnut tick` semantics (`sql/schedule.sql`).
  * Unless `exact_timing = true`, bulk recurring cron ticks (e.g., `09:00 UTC`) receive deterministic per-agent jitter (`hash(agent_id) % 30s`) to prevent cold-start thundering herds against L3 S3/R2.
  * **Missed-Fire Coalescing:** If an agent was unreachable or paused across 5 intervals, the Alarm Index delivers the latest missed fire once with `missed_count = 5` rather than flooding the inbox.
  * **Self-Healing Reconciliation:** On every normal agent wake, the runtime cross-checks its next local `_wakeups.due_at` against its mirrored alarm sequence number to repair any drift automatically.

### 6.6 Lazy Schema & System WASM Migrations (Migrate-on-Wake)
Platform upgrades cannot run synchronous `ALTER TABLE` migrations across 1,000,000 cold databases. Walnut Cloud uses **Lazy Migrate-on-Wake**:

* Every `AgentManifest` stores `schema_version: u32` and `system_wasm_digest: [32]u8`.
* When a new platform release ships (new [sql/schema.sql](../sql/schema.sql) migration or updated System WASM orchestration bundle), the Control Plane rolls out target version pins by canary cohort (`1% → 10% → 100%` of shards).
* On an agent's next wake, if `manifest.schema_version < target_schema_version`, `walnutd` runs the idempotent forward migration script inside a **single atomic WAL transaction** before processing the incoming event.
* **Instant Rollback Safety:** Because `AgentManifest.prev_manifest` points to the exact immutable pre-migration page tree, any failed migration or post-upgrade regression can roll back a single agent—or an entire canary cohort—in O(1) with zero data loss.

### 6.7 Graceful Node Drain, Live Migration & Hot-Agent Rebalancing
To support zero-downtime kernel/binary upgrades and shed hot spots when several busy agents land on the same CPU core:

1. **Graceful Drain Protocol (< 50 ms handoff):**
   * Control Plane marks Node *A* (or Core *C*) `DRAINING`.
   * Shard Router stops routing new cold wakes to Node *A*.
   * Active turns on Node *A* finish their current microsecond compute burst (or hit their next LLM/A2A hibernation boundary, capped at a 2 s drain grace period).
   * Node *A* flushes dirty NVMe WAL batches to L3 S3/R2 (or verifies AZ quorum sync), explicitly relinquishes its lease (`ReleaseLease(agent_id, epoch)`), and target Node *B* immediately acquires `epoch + 1` and serves queued requests without dropping a single user WebSocket (which stays pinned to the stateless Edge Gateway!).
2. **Load-Aware Dynamic Shard Splitting:**
   * Consistent hashing handles baseline placement, while each core reports rolling 10 s utilization (`cpu_us`, `l1_miss_rate`, `wal_bytes_sec`) to the Control Plane.
   * If a core exceeds 75% saturation, the Control Plane splits its virtual shard or moves specific high-traffic `agent_id`s via the same graceful lease handoff to an underutilized core/node—preventing noisy neighbors from degrading tail latency.

---

## 7. Storage Fabric: Page-Sharded SQLite & O(1) Branching (`walnut_vfs`)

### 7.1 Content-Addressed 4 KB Page Model
SQLite naturally operates on fixed 4 KB pages (`PRAGMA page_size = 4096`). `walnut_vfs` replaces POSIX file I/O (`pread`/`pwrite`) with a **persistent copy-on-write page tree (radix tree / HAMT)**:

```text
AgentManifest (signed, versioned by epoch + lsn):
  agent_id:           [32]u8
  epoch:              u64       // monotonic lease fencing token
  lsn:                u64       // monotonic commit sequence number
  schema_version:     u32       // triggers lazy migrate-on-wake
  system_wasm_digest: [32]u8    // pinned Walnut system bundle version
  durability_tier:    u8        // STANDARD_SAME_AZ | STRICT_CROSS_AZ
  page_count:         u32
  root_hash:          [32]u8    // BLAKE3 Merkle root of page_no -> PageRef
  prev_manifest:      [32]u8    // enables O(1) time-travel & migration rollback
  schema_hash:        [32]u8    // mirrors _replay_schema digest
  timestamp_ms:       i64

PageRef:
  page_hash:          [32]u8    // BLAKE3(plaintext_page) or BLAKE3(ciphertext)
  storage_tier:       u8        // RAM | NVMe | S3_SEGMENT | INLINE_ZERO
  segment_id:         u64       // S3/R2 packfile ID (batches many 4KB pages)
  segment_offset:     u32
  enc_nonce:          [12]u8    // per-page AEAD nonce (tenant DEK)
```

### 7.2 Write Path: Configurable Quorum WAL Tiers + Async S3 Compaction
Writing directly to S3/R2 on every SQLite `xSync` would add 30–100 ms of latency per commit. Instead, `walnut_vfs` uses a **two-stage durability pipeline** with two selectable durability tiers per agent/tenant:

1. **Synchronous Commit:**
   * When SQLite calls `xSync` at transaction commit, `walnut_vfs` collects all dirty 4 KB pages from the transaction's write set (typically 2–12 pages = 8–48 KB), computes their BLAKE3 hashes, updates the in-memory radix tree root, and packages a **WAL Frame Batch**:
     `{agent_id, epoch, lsn, new_root_hash, dirty_pages[], outbox_records[], alarm_deltas[], crc32c}`.
   * **Standard Tier (~0.5–1.2 ms commit, RPO ≤ 5 s on full-AZ outage):** Appends synchronously via `io_uring` to the local NVMe WAL and 1–2 peer NVMe WAL nodes in the **same Availability Zone** (2-of-3 quorum). Survives single-node crashes with RPO = 0; full-AZ loss has RPO bounded by the L3 compaction interval.
   * **Strict / Financial Tier (~1.8–3.5 ms commit, RPO = 0 on full-AZ outage):** Replicates synchronously across a **cross-AZ 2-of-3 NVMe quorum** before returning `SQLITE_OK`. Recommended for billing, compliance, and financial-transaction agents.
   * Once quorum acks (and verifies `epoch >= stored_epoch`), `xSync` returns `SQLITE_OK`.
2. **Asynchronous Compaction & Archival (Background):**
   * Every *T* seconds (e.g., 5 s), every *N* MB of WAL, or immediately upon agent eviction/hibernation, the node packs mutated pages from many agents into immutable **4–16 MB S3/R2 segment objects**, uploads them, and atomically advances the agent's durable `AgentManifest` pointer in L3 metadata.
   * Once confirmed in L3, local NVMe WAL segments can be reclaimed.

### 7.3 Global Deduplication vs. Tenant Confidentiality
* **Shared Immutable System Pages & Wheels (Deduplicated Globally):** Initial pages created by [sql/schema.sql](../sql/schema.sql), seed skills, and public `/workspace/.pylib` pure-Python wheels are stored in a **shared read-only content-addressed pool** keyed by plaintext `BLAKE3(page)`. One million freshly provisioned agents share the exact same ~40 base pages (~160 KB total across the entire cloud).
* **Tenant-Private Pages (Envelope Encrypted):** Once a page is mutated with tenant data, it is encrypted with a per-tenant Data Encryption Key (DEK, wrapped by KMS) using `XChaCha20-Poly1305` / `AES-256-GCM` before leaving RAM. Deduplication still operates *within* a tenant's own history, branches, and team clones (because identical snapshots share identical encrypted `PageRef`s).

### 7.4 Fenced Single-Writer Leases & Crash Recovery
* **Lease Acquisition:** Before Core *C* on Node *N* can serve `agent_id`, it acquires a time-bounded lease (e.g., 10 s, renewed every 3 s) from the Control Plane Lease Coordinator, receiving a strictly increasing **`epoch: u64`**.
* **Fencing Enforcement:** Both the NVMe Quorum WAL and L3 Manifest store reject any write where `write.epoch < current_epoch`. Even if an old node suffers a GC/hypervisor stall or network partition, it is mathematically incapable of corrupting state (split-brain proof).
* **Failover Recovery (< 50 ms):** When Node *N* crashes, the Lease Coordinator grants `epoch + 1` to Node *M*. Node *M* fetches the latest L3 `AgentManifest`, replays any tail WAL batches from the surviving AZ NVMe quorum peers, scans `_wasm_effects` for rows with `response IS NULL` (reconciling with Egress idempotency keys or marking interrupted cleanly per `formal/WasmReplay.tla`), and resumes serving.

### 7.5 O(1) Speculative Branching (`branch race`) & 3-Way Merge
Walnut's existing [src/wasm/branch.rs](../src/wasm/branch.rs) forks workspaces via `sqlite3_backup` (O(DB size) disk copy). Under `walnut_vfs`:

1. **Fork (O(1), < 50 µs):** Creating branch `B` from `parent` clones only the 64-bit `root_hash` pointer and allocates an empty in-memory **Overlay Map** (`hash_map<page_no, [4096]u8>`).
2. **Isolated Execution:** Reads check `B.overlay[page_no]` first, falling back to the immutable parent `root_hash`. Writes mutate only `B.overlay`. *N* candidates in `branch race` run concurrently on separate cores reading the exact same immutable parent L1 pages!
3. **Verification:** When candidate `B` exits cleanly, the runtime executes its read-only `verify_sql` (or WASM verifier predicate) against `B`'s view under a strict step/time limit (2 s default).
4. **Commit / 3-Way Merge:**
   - **Fast Path (Parent Unchanged):** If `parent.lsn == B.base_lsn`, splice `B.overlay` directly into `parent` as a single atomic WAL commit (zero row diffing needed!).
   - **Concurrent Parent Path (3-Way Merge):** If `parent` advanced while `B` ran (e.g., parallel isolated team workers), execute Walnut's row-level & file-level 3-way merge (`merge_isolated` from `formal/WasmBranchMerge.tla`): compare `(base_root, parent_root, B_root)` across non-underscore tables (excluding `outbox`) and `fs_entries`. Disjoint tables, disjoint row updates, implicit-rowid appends, and disjoint files merge cleanly with `_undo` entries; conflicts on the same row, explicit PK, DDL, or file abort cleanly with `branch merge conflict on ...` (or optionally invoke a configured conflict-arbiter turn).
   - **Discard (O(1)):** Losing branches simply free their `Overlay Map` arena.

### 7.6 Hybrid Out-of-Band Large Blob Storage (`fs_blobs` & `_artifacts` > 64 KB)
Storing large PDFs, audio transcripts, CSV exports, or binary datasets (10 MB–1 GB) directly inside SQLite 4 KB pages inflates B-trees and evicts hot index pages from the L1 RAM cache.

* **Threshold Split (64 KB):** Files and artifacts `<= 64 KB` stay inline inside `fs_blobs.data` for single-round-trip transactional locality.
* **Out-of-Band Pointer Stubs:** Any blob `> 64 KB` is encrypted with the tenant DEK, uploaded straight to content-addressed L3 S3/R2 keyed by `sha256` (with L2 NVMe read-through caching), and stored inside `fs_blobs.data` as a **64-byte tagged stub** (`WALNUT_EXT_BLOB_V1 | sha256 | size | enc_nonce`).
* **Transparent Dereference:** The WASI `/workspace` shim and `walnut_blob_read()` UDF stream out-of-band blobs transparently (supporting HTTP range reads / `pread` seeks without buffering the entire file in RAM). Zero-copy A2A `SNAPSHOT` handoffs pass these `sha256` references effortlessly without touching SQLite pages.

### 7.7 Stateless Zero-Copy Read-Only Views (Fan-Out Reads Without Waking the Writer)
When a web dashboard, BI query, audit tool, or 50 peer agents want to read an agent's state concurrently, routing reads through the single-writer core wastes writer capacity and wakes cold agents unnecessarily:

* **Immutable Snapshot Readers:** Any stateless **Read-Only Viewer** node can open a read-only `sqlite3*` connection pinned to an agent's latest committed `AgentManifest` (`root_hash`) directly from L2 NVMe / L3 S3/R2 pages.
* **Properties:** Zero locks, zero coordination with the writer core, zero wakeup of cold agents, and snapshot isolation guaranteed by page immutability. Strong read-after-write consistency is trivially supported by passing `?min_lsn=<lsn>` from the caller (the reader waits or fetches from the writer's Quorum WAL if L3 hasn't compacted `min_lsn` yet).

### 7.8 Garbage Collection, Time-Travel Retention & GDPR Crypto-Shredding
Because immutable 4 KB pages, `prev_manifest` chains, and out-of-band `fs_blobs` accumulate over time, Walnut Cloud runs a three-part lifecycle manager:

1. **Configurable Time-Travel Retention:** Each tenant configures a retention window (e.g., 7 days Free, 30 days Pro, 1–7 years Enterprise). Manifests older than `now - retention_window` (excluding explicitly pinned tags/checkpoints) become eligible for pruning.
2. **Generation-Compacting Mark-and-Sweep GC:** A background storage worker periodically scans live `AgentManifest` roots per tenant, marks reachable `PageRef`s and out-of-band `fs_blobs`, copies live pages out of sparse S3/R2 packfile segments (< 50% live utilization) into fresh compacted segments, and deletes dead segments and orphaned blobs.
3. **GDPR Right-to-Be-Forgotten via Crypto-Shredding:** Because every tenant-private page, WAL frame, and out-of-band blob is envelope-encrypted under the tenant's (or agent's) KMS-wrapped DEK, permanently deleting an agent or tenant simply **destroys its DEK in KMS** (followed by asynchronous physical sweep). Within milliseconds, every historical S3 segment, NVMe cache entry, and immutable backup for that agent becomes cryptographically irrecoverable.

### 7.9 Local = Cloud Parity
Because the logical format exposed to SQLite is 100% standard 4 KB SQLite pages:
* `walnut pull <agent_id> -o local.db` streams the active page map linearly into a standard `.sqlite` file (optionally hydrating out-of-band `fs_blobs` inline or alongside) inspectable with `sqlite3` or runnable offline with `walnut`.
* `walnut push local.db <agent_id>` chunks the local `.sqlite` file into 4 KB pages, deduplicates against existing hashes (sending only changed pages like `rsync`), extracts `> 64 KB` blobs to L3, and commits a new `AgentManifest`.

---

## 8. Compute Sandboxing: 3-Tier Execution & 50 µs CoW CPython-WASI

### 8.1 Tier 0: Pure SQL, `fast_req` & Futamura Tier-2 Compiled WASM
* **SQL Execution:** Runs on the core's stripped `sqlite3*` connection with `PRAGMA trusted_schema = OFF`, a per-turn byte-allocation limit (`sqlite3_config` custom allocator wrapping the Turn Arena), and a `sqlite3_progress_handler` firing every 10,000 VM instructions to enforce fuel/time budgets and abort adversarial SQL bombs (`WITH RECURSIVE ...`).
* **`fast_req` Dispatch:** Literal `request(...)` expressions ([src/wasm/fast_req.rs](../src/wasm/fast_req.rs)) parse in microseconds with zero WASM/Python overhead.
* **Futamura Tier-2 WASM Skills:** Pure `.wasm` modules stored in `_wasm_artifacts` run via the baseline JIT with **zero host imports** (deterministic pure functions or read-only `wasm_vtab` streams):
  * **Guard-Page Bounds Elimination:** Reserve an **8 GB `PROT_NONE` virtual address region** per linear memory slot (4 GB addressable WASM space + 4 GB offset guard). Pin the linear memory base in callee-saved register **`r15`** (`x86_64`) / **`x20`** (`aarch64`). Any out-of-bounds access triggers `SIGSEGV`, caught by the node's signal handler and converted deterministically into a WASM memory trap—zero explicit bounds-check instructions on the hot path!
  * **Register-Pinned Fuel Metering:** Pin remaining fuel in **`r14`** (`x21`). Every basic block/loop back-edge emits `sub r14, K; jle trap_out_of_fuel`, preventing infinite loops in ~2 CPU cycles.

### 8.2 Tier 1: 50 µs CoW CPython 3.15 WASI Sandbox
Today's [src/wasm/cpython.rs](../src/wasm/cpython.rs) avoids 100 ms Python cold starts by keeping a heavyweight pool of warm workers (~20+ MB RAM each) and copying `/workspace` files to ephemeral temp directories on disk. Walnut Cloud eliminates both bottlenecks:

1. **Golden Snapshot Creation (Once at Node Boot):**
   * At startup, `walnutd` compiles `python.wasm` once with the baseline JIT into a **single shared read-only `PROT_READ | PROT_EXEC` code buffer** shared by all cores and all tenants.
   * It executes CPython's initialization prologue (`import sys, json, csv, ast, math, re, base64, walnut; ...`) until the interpreter pauses at the job-dispatch boundary.
   * `walnutd` freezes the initialized WASM linear memory (~10–16 MB) as an immutable **Golden Snapshot** backed by an anonymous `memfd` (`MFD_CLOEXEC`).
2. **Instant Per-Turn Instantiation (~50–200 µs):**
   * When an agent executes a `python` block, the core maps the Golden Snapshot into a dedicated linear memory slot using **`MAP_PRIVATE` (kernel Copy-on-Write)** or a custom **`userfaultfd` / `mprotect` dirty-page tracker**.
   * Only pages actually written by the user's Python script allocate physical RAM (typically **64–512 KB** instead of 20 MB).
   * If the tenant installed pure-Python packages in `/workspace/.pylib`, they are mounted directly via the virtual WASI filesystem—zero disk unpacking.
3. **In-Memory Virtual `/workspace` (Zero Host Temp Files):**
   * Instead of materializing `fs_blobs` to `/tmp`, the WASI Preview 1 host shim (`path_open`, `fd_read`, `fd_write`, `fd_readdir`, `path_unlink_file`, `path_create_directory`) serves `/workspace` **directly from an in-memory overlay over the agent's SQLite `fs_entries` / `fs_blobs` tables**!
   * On clean exit, mutated files hash into `fs_blobs` and commit atomically with `_undo` and `_wasm_effects`. On trap, timeout, or fuel exhaustion, the overlay is simply dropped.
4. **Instant Teardown & Scrub:**
   * After execution finishes, `madvise(addr, dirty_range, MADV_DONTNEED)` (or unmapping dirty `userfaultfd` pages) instantaneously returns the linear memory slot to the pristine Golden Snapshot and guarantees **zero cross-tenant memory residue**.

### 8.3 Multi-Tenant Defense in Depth (Hardware + Software Isolation)
Because running thousands of untrusted users' code in a shared address space carries Spectre/Meltdown and runtime-bug risks, Walnut Cloud enforces **four concentric isolation rings**:

| Ring | Mechanism | Protects Against |
| --- | --- | --- |
| **Ring 1 — WASM SFI** | 8 GB guard pages (`r15`), fuel metering (`r14`), pure WASI P1 shim (no raw host FS/net/clock/RNG syscalls). | Infinite loops, OOM, unauthorized syscalls, direct out-of-bounds memory access. |
| **Ring 2 — Hardware Memory Protection Keys** | Intel PKU (`wrpkru`, ~20 cycles) / ARM POE assigns distinct protection keys to runtime metadata vs. active tenant pages vs. other hot tenants on the core. | In-process memory-safety bugs in `walnutd` or `sqlite3.c` leaking neighboring tenants' L1 pages. |
| **Ring 3 — Zero Secrets on Compute Nodes** | All LLM keys, OAuth tokens, and webhook secrets live exclusively in the stateless Egress Gateway. | Even a full memory dump of a worker node yields zero external credentials. |
| **Ring 4 — KVM MicroVM Cells** | Each `walnutd` runs inside a lightweight Firecracker / Cloud Hypervisor microVM (e.g., 8 vCPU / 16 GB RAM). Multi-tenant free/pro tiers pack densely inside shared cells; enterprise customers get dedicated single-tenant microVM cells running the exact same binary. | Spectre side-channels, Linux kernel `io_uring` vulnerabilities, and strict regulatory tenant-isolation requirements. |

---

## 9. Stateless Edge, Egress Gateway & Within-Tenant Security

Separating network I/O and credentials from stateful compute nodes is the single biggest scalability multiplier in Walnut Cloud.

### 9.1 Inbound Edge Responsibilities
* **TLS 1.3 & HTTP/2 / HTTP/3 Termination:** Handles public connections, WebSockets, SSE clients, inbound webhooks, and external A2A/MCP HTTP calls.
* **Authentication & Tenant Routing:** Validates JWTs / API tokens / webhook HMAC signatures, resolves `agent_id`, and forwards compact binary requests to the responsible `(node, core)` via the Shard Router.
* **SSE Pass-Through Multiplexer:** Maintains up to 100,000+ lightweight open client WebSockets/SSE streams per gateway instance, piping LLM tokens straight from the Egress side to the user while the Durable Agent hibernates.

### 9.2 Outbound Egress & Secret Vault Responsibilities
* **Opaque Secret Handles:** Agent SQLite databases store only references like `secret:openai_default` or `secret:slack_ops` (never raw secrets in `_secrets`). When an agent requests an outbound call, the Egress Gateway resolves the handle from the encrypted Vault (scoped to `(tenant_id, allowed_hosts)`) and injects the `Authorization` header on the wire.
* **Connection Pooling:** Maintains persistent HTTP/2 TLS 1.3 pools to OpenAI, Anthropic, Google, and popular MCP endpoints—eliminating tens of thousands of redundant TLS handshakes.
* **SSRF & Policy Enforcement:** Resolves DNS once, rejects private/link-local/metadata IP ranges (RFC 1918, `169.254.169.254`, IPv6 ULA) unless explicitly permitted by tenant VPC peering policy, and pins the resolved socket IP across redirects (generalizing [src/sources.rs](../src/sources.rs)).
* **Real-Time Budget & Escrow Metering:** Tracks exact input/output/cached tokens and dollar spend per turn and per A2A escrow ticket. If a budget is exceeded or a root task is cancelled, Egress immediately aborts the upstream HTTP stream (`RST_STREAM`).
* **Transactional Outbox Delivery:** Processes committed rows from Walnut's `outbox` table with idempotency keys, exponential backoff, circuit breaking, and `sent`/`failed`/`unknown` state transitions matching `formal/Outbox.tla`.

### 9.3 Cloud MCP Runtime: Remote HTTP/SSE, OAuth Token Vault & `argv` Policy
Local Walnut ([notes/mcp-client.md](mcp-client.md), `_mcp_servers`, `_mcp_oauth`) supports both remote HTTP/SSE MCP servers and local `argv` stdio subprocesses. In Walnut Cloud:
* **Remote HTTP/SSE MCP Servers (First-Class):** Executed through the Egress Gateway with pooled connections, per-tool `policy` enforcement (`ask` / `reads` / `allow`), and `_wasm_effects` journaling matching `formal/McpCall.tla`.
* **Vault-Backed OAuth 2.0 Lifecycle:** `_mcp_oauth` inside the agent's SQLite stores only non-sensitive metadata (`server`, `issuer`, `scope`, `expires_at`, `vault_handle`). Real `access_token`, `refresh_token`, and `client_secret` values stay exclusively in the Egress Secret Vault, which performs automatic token refresh transparently on `401` or near-expiry without waking the agent.
* **Stdio (`argv`) MCP Servers:** Raw arbitrary Linux executables are forbidden inside `walnutd` cells. Tenants have two safe paths:
  1. **WASI-Compiled MCP Modules** (run directly inside the agent's Tier-1 WASM sandbox with zero host network/FS escape), or
  2. **Managed Sidecar MicroVMs** (optional dedicated Firecracker sidecar pool for legacy Node/Python stdio MCP servers, invoked over the Egress Gateway just like a remote MCP URL).

### 9.4 Within-Tenant Security: Prompt Injection & Data-Exfiltration Defense
Hardware microVMs, PKU, and WASM SFI stop *Tenant A* from attacking *Tenant B*, but an equally critical threat for AI agents is **within-tenant prompt injection**—e.g., an untrusted web page, PDF, or inbound email tricking `acme/finance` into sending internal tables to an attacker's webhook or external peer. Walnut Cloud enforces four deterministic guardrails outside the LLM's control:
1. **Strict Egress Domain & Sink Allowlists:** Every agent declares an explicit egress policy (`allowed_domains`, `allowed_mcp_tools`, `allowed_external_peers`). Unlisted destinations fail closed at the Egress Gateway regardless of what the LLM generates.
2. **Coarse-Grained Input Taint Tracking:** Tool results originating from untrusted external inputs (`web_fetch`, external `inbound_email`, unverified external A2A messages) stamp the active turn with a **`tainted_external` bit** in the runtime context.
3. **Automatic Policy Escalation on Tainted Sinks:** While `tainted_external` is set in a turn, any attempt to write to an irreversible external sink (`outbox` webhook, email send, destructive MCP tool, external A2A `fact`/`artifact`) is automatically upgraded from `allow` → `policy='ask'` (triggering Section 6.4 Approval Hibernation) unless explicitly exempted by a verified deterministic Tier-2 WASM skill.
4. **DLP & Payload Inspection Hooks:** Enterprise tenants can attach lightweight regex/WASM egress inspectors at the Egress Gateway to block outbound payloads containing credit card numbers, SSNs, or secret-shaped strings before bytes leave the perimeter.

---

## 10. The Native A2A Mesh Protocol

Walnut Cloud elevates Walnut's local peer tables (`_team_identity`, `_team_peers`, `_team_policy`, `_team_outbox`, `_team_inbox`, `_team_refusals`) into a cluster-wide, zero-trust, high-throughput **Agent-to-Agent Mesh**.

### 10.1 Identity & Attenuated Capability Tokens
* **Cryptographic Identity:** Every Durable Agent holds an Ed25519 keypair (public key = immutable `agent_id`, private key managed by the control plane / HSM for signing peer attestations) plus human-readable hierarchical names (`org/dept/agent`, e.g., `acme/finance/billing`).
* **Capability Grants (UCAN / Macaroon Model):** Cross-agent permissions are encoded as signed, verifiable, **monotonically attenuatable capability tokens** checked by the Mesh Router before waking the target agent:

```json
{
  "iss": "agent:ed25519:finance...",
  "sub": "agent:ed25519:auditor...",
  "aud": "agent:ed25519:finance...",
  "exp": 1797600000,
  "attenuations": {
    "kinds": ["task", "fact"],
    "allowed_skills": ["overdue_check", "invoice_summary"],
    "snapshot_tables": ["invoices", "credit_notes"],
    "snapshot_mode": "read_only",
    "max_usd_cents": 50,
    "max_tokens": 50000,
    "max_hops": 2,
    "can_delegate": true
  },
  "proofs": ["<parent_cap_token_hash>"]
}
```

Any sub-delegation can only **narrow** `kinds`, `snapshot_tables`, `max_usd_cents`, `max_hops`, and `exp`. Unauthorized messages are rejected at the receiving node's policy gate and recorded in `_team_refusals` without burning LLM tokens.

### 10.2 Binary Wire Envelope

Internal node-to-node mesh traffic uses a compact, zero-copy binary framing format over persistent multiplexed QUIC/TCP streams (with in-memory ring-buffer bypass when sender and receiver share a node):

```text
MeshEnvelope (fixed header + variable payload):
  version:           u16        // protocol version
  flags:             u16        // SYNC_WAIT | STREAMING | CRYSTALLIZED_RPC | COMPRESSED
  msg_id:            [16]u8     // UUIDv7 / idempotency key (exactly-once inbox dedup)
  trace_id:          [16]u8     // distributed causal trace across swarm
  parent_msg_id:     [16]u8     // causal parent for DAG cancellation & replay
  sender_id:         [32]u8     // Ed25519 agent_id
  recipient_id:      [32]u8     // target agent_id
  sender_epoch:      u64        // sender's lease epoch at outbox commit
  kind:              u8         // MESSAGE | EVENT | TASK | TASK_REPLY | SNAPSHOT | FACT | SKILL | CANCEL
  hop_count:         u8         // incremented per delegation; rejected if > max_hops
  deadline_ms:       i64        // absolute UTC deadline; expired envelopes dropped
  escrow_id:         [16]u8     // budget escrow ledger reference
  escrow_max_cents:  u32        // hard dollar cap for this call subtree
  escrow_max_tokens: u32        // hard token cap
  escrow_max_fuel:   u64        // hard WASM fuel cap
  ancestors_bloom:   [16]u8     // 128-bit Bloom filter of active (agent_id, turn_id) for cycle detection
  cap_token_len:     u16
  payload_len:       u32
  cap_token:         [cap_token_len]u8
  payload:           [payload_len]u8
```

### 10.3 WAL-Tailed Delivery & Exactly-Once Semantics
1. Sender inserts a row into `_team_outbox` inside its SQLite write transaction and commits its WAL batch.
2. The node's Mesh Router tails committed `outbox_records` directly from the WAL batch (zero polling loops).
3. Router resolves `recipient_id → (target_node, target_core)` and forwards the `MeshEnvelope`.
4. Target core verifies: signature/capability token, `deadline_ms`, `hop_count`, `ancestors_bloom` (cycle check), and escrow validity.
5. Target core wakes `recipient_id` (hydrating from NVMe/S3 if cold), inserts into `_team_inbox` keyed by `msg_id` (`INSERT OR IGNORE` guarantees **exactly-once** acceptance across network retries), commits its WAL, and sends a lightweight `MeshAck(msg_id)` back so the sender marks `_team_outbox.delivered = 1`.

### 10.4 The Five Typed Exchange Channels

| Channel (`kind`) | Wire Payload | Runtime Behavior |
| --- | --- | --- |
| **`MESSAGE` / `EVENT`** | Typed JSON/CBOR body + optional topic string (`org/deploys.*`). | Async fire-and-forget mail or fan-out topic pub-sub to subscribed Durable Agents (`_team_subscriptions`). |
| **`TASK` / `TASK_REPLY`** | Objective/args, optional `verify_sql` or pure WASM acceptance predicate, budget escrow, optional `snapshot_ref`. | Durable RPC. Sender hibernates until reply, timeout, or cancellation. Before accepting completion, the mesh executes `verify_sql` / WASM verifier on the result or returned branch. |
| **`SNAPSHOT` / `BRANCH`** | **64-byte `(root_hash, base_lsn)`** + scoped table/path allowlist + read-only or CoW-fork flag. | **Zero-copy handoff.** Receiver mounts the sender's immutable pages directly from shared L2/L3 storage in < 1 ms, works on a CoW overlay, and returns a compact 3-way row/file diff patch. |
| **`FACT`** | Structured claim rows, `topic`, `confidence`, `expires` TTL, and cryptographic `evidence_sha256` digests. | Builds a federated, auditable cross-agent knowledge graph. Receivers can verify provenance and automatically drop expired or disputed (`disputes`) facts. |
| **`SKILL`** | Skill name, input/output schema, compiled `.wasm` artifact (~500 B–50 KB), and holdout test cases. | **Viral verified learning.** Receiver executes the holdout test cases locally inside Tier-0 WASM in microseconds; if parity passes, installs the skill into `_wasm_artifacts` without ever seeing the sender's private data. |

### 10.5 A2A Protocol Crystallization (Futamura Across Agents)

The signature emergent behavior of the Walnut A2A Mesh is **automatic compilation of inter-agent English into sub-millisecond typed RPCs**:

```mermaid
sequenceDiagram
    participant Sales as "Sales Agent (DO)"
    participant Mesh as "A2A Mesh Router"
    participant Billing as "Billing Agent (DO)"

    Note over Sales,Billing: Day 1 — Natural Language A2A (6s, ~4,000 tokens)
    Sales->>Mesh: TASK "Is Acme >30d overdue?" (escrow=$0.10)
    Mesh->>Billing: Wake + Deliver to _team_inbox
    Billing-->>Mesh: LLM + SQL -> TASK_REPLY {overdue_cents: 42000, hold: true}
    Mesh-->>Sales: Wake + Deliver Reply

    Note over Billing: Day 10 — Futamura Promotion
    Billing->>Billing: Compile verified Tier-2 WASM skill billing.overdue_check and advertise schema_hash

    Note over Sales,Billing: Day 11 — Crystallized Zero-LLM RPC (0.8ms, 0 tokens!)
    Sales->>Mesh: CRYSTALLIZED_RPC billing.overdue_check("acme", schema_hash)
    Mesh->>Billing: Tier-0 WASM Direct Dispatch (no LLM turn!)
    Billing-->>Mesh: {overdue_cents: 42000, hold: true}
    Mesh-->>Sales: Instant Reply (<1ms)

    Note over Sales,Billing: Day 45 — Schema Drift / Edge Case
    Sales->>Mesh: CRYSTALLIZED_RPC billing.overdue_check("acme", old_hash)
    Billing-->>Mesh: E_STALE_CONTRACT (or WASM precondition fallback)
    Mesh->>Billing: Seamless fallback to full LLM TASK turn -> Renegotiate & re-crystallize
```

* **Contract Versioning:** Every crystallized RPC binds to `(skill_name, artifact_digest, schema_hash)`. If the provider alters a table schema or hits an unhandled input edge case, the Tier-0 fast path returns `E_FALLBACK_LLM`, and the mesh transparently escalates that single call to a normal LLM `TASK` turn while queuing re-verification—zero broken integrations.

### 10.6 Budget Escrows, Cycle Killing, Cancellation & Backpressure
* **Hierarchical Budget Escrows:** A root turn starts with an escrow ticket `E0` (`$1.00`, `200k tokens`, `deadline = now + 60s`). When delegating to 4 sub-agents, the coordinator partitions `E0` into child escrows `E1..E4` such that `sum(child_caps) <= parent_remaining`. Actual usage is debited by the Egress Gateway and `walnutd` fuel meter; unused remainder refunds atomically to `E0` when each child finishes or fails.
* **Cycle Detection:** Because every Durable Object hibernates across outbound A2A calls, single-threaded deadlocks cannot lock a core. Logical recursion loops (`A → B → C → A`) are caught via `ancestors_bloom` + `hop_count > max_hops` and rejected fast with `E_CYCLE` (configurable per-policy to allow bounded explicit ping-pong up to `max_hops`).
* **Cascading Cancellation:** A `CANCEL(trace_id, root_msg_id)` frame propagates along recorded active child edges in `_team_tasks` / Mesh Router state across all nodes in milliseconds, simultaneously instructing the Egress Gateway to `RST_STREAM` every in-flight LLM call in that subtree.
* **Hierarchical Fair Queuing (Noisy Neighbor Protection):** Each node core maintains 4 priority queues per shard:
  1. `P0`: Cancellation frames & lease heartbeats.
  2. `P1`: Interactive user turns & crystallized Tier-0 RPCs.
  3. `P2`: Active A2A `TASK` / `TASK_REPLY` exchanges.
  4. `P3`: Background cron schedules, speculative `branch race` candidates, and async skill compilation.
  Per-tenant token buckets prevent a single 10,000-way fan-out swarm from starving neighboring tenants on the same cell.

### 10.7 Distributed Causal Replay & Multi-Region Residency
* **Distributed Replay (`walnut wasm replay --trace <trace_id>`):** Because every agent records inbound `_team_inbox` digests, outbound `_team_outbox` digests, and `_wasm_effects` responses linked by `trace_id`, engineers can pull the execution trace of a 5-agent workflow and replay any single agent—or the entire causal DAG—offline with deterministic clocks, RNGs, and mocked peer replies.
* **Multi-Region Data Residency:** Every Durable Agent carries a `region_policy` (e.g., `eu-central-1-only`, `us-east-1`, `global`). Zero-copy 64-byte `SNAPSHOT` handoffs work natively between agents sharing a region's L3 bucket; cross-region snapshots automatically degrade into policy-checked, end-to-end encrypted streaming transfers (or fail closed with `E_RESIDENCY_DENIED` if the policy forbids cross-border data egress).
* **External Federation (Open A2A & MCP Bridge):** At the Edge Gateway, any Walnut Durable Agent can publish a standard external **A2A Agent Card** (`.well-known/agent.json`) or **MCP Server** endpoint, and invoke external non-Walnut agents/MCP servers via the Egress Gateway—mapping external HTTP calls cleanly into Walnut's `_wasm_effects` journal and escrow ledger.

---

## 11. Developer Experience, Public API Contract & Observability

A bare-metal runtime only wins if developers can adopt it in five minutes and operate 10,000 agents without flying blind.

### 11.1 Declarative Configuration (`walnut.toml`) & CLI Lifecycle
Developers manage both single agents and multi-agent org meshes declaratively from Git, with full local-to-cloud parity:

```toml
[agent]
name = "acme/finance/billing"
region = "eu-central-1"
durability = "strict"           # standard (same-AZ) | strict (cross-AZ RPO=0)
isolation = "shared-cell"       # shared-cell | dedicated-microvm
retention_days = 90

[models]
planner = { provider = "anthropic", model = "claude-sonnet", secret = "secret:anthropic_prod" }
decision = { provider = "google", model = "gemini-flash", secret = "secret:gemini_prod" }

[egress]
allowed_domains = ["api.stripe.com", "hooks.slack.com"]
taint_escalate_to_ask = true

[a2a]
publish_card = true
peers = [
  { alias = "sales", target = "acme/sales", accepts = ["task", "fact"], max_usd_cents = 50 }
]
```

**Core CLI Workflow:**
* `walnut dev` — Runs the local SQLite + WASM engine with mocked Egress/A2A mesh (mirroring production policies).
* `walnut deploy` / `walnut push local.db acme/finance/billing` — Syncs manifest, secrets handles, and incremental 4 KB page diffs to Walnut Cloud.
* `walnut pull acme/finance/billing -o debug.db` — Downloads a point-in-time `.sqlite` snapshot (or `--lsn 4820` for time-travel) for local `sqlite3` inspection and offline `walnut wasm replay`.
* `walnut fork acme/finance/billing@lsn:4820 acme/finance/staging` — Instant O(1) cloud clone for safe testing against real state.
* `walnut tail acme/finance/billing --trace <trace_id>` — Streams live turn events, SQL/WASM timings, A2A envelopes, and hibernation transitions.

### 11.2 Public HTTP, WebSocket & Webhook API Contract

| Endpoint | Purpose |
| --- | --- |
| `POST /v1/agents/{id}/turns` | Submit a user prompt (returns `SSE` token stream or async `202 Accepted` with `turn_id`). |
| `WS /v1/agents/{id}/stream` | Persistent bidirectional chat + live progress + inline approval events (held at Edge while agent hibernates). |
| `POST /v1/agents/{id}/rpc/{skill}` | Direct invocation of a crystallized Tier-0 WASM skill endpoint (sub-ms, JSON in/out). |
| `GET /v1/agents/{id}/query?sql=...&min_lsn=...` | Stateless read-only SQL query routed to **Read-Only Snapshot Viewers** (no writer wake). |
| `POST /v1/agents/{id}/webhooks/{hook}` | Verified inbound webhook ingress (HMAC checked at Edge, committed atomically to `_team_inbox` / `_log`). |
| `POST /v1/approvals/{approval_token}` | Resolve a hibernating human-in-the-loop approval (`approve` / `deny` + RBAC audit trail). |
| `POST /v1/agents/{id}/fork` | O(1) CoW fork of an agent at current or historical `lsn`. |
| `GET /.well-known/agent.json` | Standard federated A2A Agent Card (when `publish_card = true`). |

### 11.3 Observability, Dead-Letter Queues & Tamper-Evident Audit
* **End-to-End Distributed Tracing:** Every user turn, Egress LLM stream, Tier-0/Tier-1 burst, and A2A `MeshEnvelope` propagates a W3C-compatible `trace_id` exported via **OpenTelemetry (OTLP)** to customer observability backends (Grafana, Datadog, Honeycomb).
* **Structured Metering & Burn-Rate Circuit Breakers:** Per-agent and per-org real-time counters track `llm_tokens`, `usd_cents`, `wasm_fuel`, `sqlite_pages_written`, `cow_dirty_pages`, and `futamura_hit_ratio` (percentage of turns answered at Tier 0 with zero LLM tokens). Configurable anomaly circuit breakers pause runaway agents automatically and alert operators.
* **Dead-Letter Queue (DLQ) Inspection & Replay:** Failed webhooks (`outbox.status = 'failed'`), expired A2A `TASK`s, and refused mesh envelopes (`_team_refusals`) surface in a unified org DLQ with one-click filtered replay after fixing policies or credentials.
* **Tamper-Evident Enterprise Audit Log:** Every approval decision, capability grant, secret-handle invocation, egress request, and manifest root hash transition can be streamed into an append-only, hash-chained external audit sink (S3 Object Lock / SIEM) for SOC 2, HIPAA, and financial compliance.

---

# Layer 4 — Verification, Economics & Implementation Roadmap

## 12. Correctness, Formal Verification & Deterministic Simulation

A tightly coupled distributed storage + compute + mesh engine lives or dies by correctness under crashes and partitions. Walnut Cloud treats verification as a core architectural pillar rather than an afterthought.

### 12.1 Extending Existing Formal Specs (`formal/`)
Walnut already maintains TLA+ model checks (`Runtime.tla`, `Outbox.tla`, `McpCall.tla`, `Scheduler.tla`, `WasmReplay.tla`, `WasmBranchMerge.tla`) and Lean 4 proofs (`Grants.lean`, `Interruption.lean`, `Outbox.lean`, `WasmPolicy.lean`). Walnut Cloud adds five TLA+/Lean models:
1. **`LeaseFencing.tla`:** Proves single-writer linearizability under arbitrary message delays, node freezes, and quorum partitions (`write.epoch < current_epoch` never commits).
2. **`QuorumWalCompaction.tla`:** Proves zero committed-data loss across NVMe WAL crashes, S3 segment uploads, manifest rollovers, and background GC sweeps.
3. **`EscrowConservation.tla` (Lean 4):** Proves total spend across any arbitrary delegation DAG with splits, partial failures, retries, and cancellations can never exceed the root budget escrow.
4. **`MeshDelivery.tla`:** Proves exactly-once inbox acceptance, cycle termination, and cascading cancellation liveness.
5. **`AlarmAndApproval.tla`:** Proves every committed `_wakeups` entry eventually fires (modulo cancellation) and every hibernated `approval_token` resolves at most once.

### 12.2 Deterministic Simulation Testing (DST)
Inspired by FoundationDB and TigerBeetle, `walnutd` abstracts all three non-deterministic OS boundaries behind a single injectable trait/vtable:
* **`SimClock`** (virtual nanosecond clock, controllable drift)
* **`SimNet`** (simulated mesh + Egress + S3 links with configurable latency distributions, packet drops, reordering, and asymmetric partitions)
* **`SimDisk`** (simulated NVMe blocks with configurable fsync reordering, torn writes, and sector corruption)

A single `u64` seed drives a **full simulated cluster** (e.g., 16 nodes, 2,000 Durable Agents, 50 concurrent A2A swarms, chaotic node kills, lease expirations, and scripted LLM failures) inside **one deterministic OS thread** at 100× wall-clock speed. Every CI run executes thousands of seeds, asserting storage linearizability, zero escrow leaks, zero cross-tenant page leaks, and exact replay parity—and any failing seed reproduces bit-for-bit on a developer's laptop.

---

## 13. Density, Latency Budgets & Unit Economics

### 13.1 Single-Node Capacity Model
Reference hardware: **1 bare-metal server** — 64-core AMD EPYC (128 threads), 256 GB DDR5 RAM, 2× 4 TB Gen5 NVMe, 25 Gbps NIC (~$600–$800/month rented or ~$180/month amortized owned).

| Resource / Workload | Memory Budget / Unit | Single-Node Capacity |
| --- | --- | --- |
| **L1 Shared Hot Page Cache** | 128 GB fixed slab (33.5M × 4 KB pages) | Holds hot working sets of ~30,000 active agents simultaneously |
| **CoW CPython-WASI Execution Pool** | 64 GB for dirty pages (~256 KB avg/burst) + 16 MB golden snapshot | ~250,000 simultaneous dirty-page bursts theoretically; CPU-bound to **~2,000–5,000 active Python executions/sec** |
| **Tier-0 SQL / Compiled WASM** | Turn Bump Arenas (16 GB total across 64 cores) | **100,000+ Tier-0 skill/RPC ops/sec** |
| **Hibernating In-Flight Turns** | 0 B on `walnutd` (~4 KB on Edge Gateway) | **100,000+ concurrent LLM-waiting turns** |
| **Cold Scale-to-Zero Agents** | 0 B RAM (L2 NVMe holds ~1–2M warm manifests; L3 S3/R2 unlimited) | **Millions of idle agents per cluster** |

### 13.2 Comparative Density vs. Container-Per-Agent Platforms

| Metric | Container / MicroVM-per-Agent (e.g., Docker / E2B) | Walnut Cloud (`walnutd` + CoW + Hibernation) |
| --- | --- | --- |
| **RAM while waiting on LLM (15 s)** | 256–512 MB | **0 B on worker (~4 KB at Edge)** |
| **Active users per 256 GB node** | ~400–800 | **25,000–100,000+** |
| **Cold start to Python execution** | 200–800 ms | **0.2–2 ms (NVMe) / 15–40 ms (S3 cold)** |
| **Fork 50 MB workspace for sub-agent** | 100–500 ms + 50 MB RAM/disk | **< 0.1 ms + 0 B copied (O(1) CoW)** |
| **Cost trajectory over time** | Flat/rising as usage grows | **Declines** as Futamura compiles hot loops to Tier-0 WASM |

### 13.3 End-to-End Latency Budgets

| Operation | p50 Target | p99 Target |
| --- | --- | --- |
| Tier-0 Crystallized A2A RPC (warm on L1/NVMe) | 0.4 ms | 2.0 ms |
| Tier-1 CoW CPython-WASI turn (warm, excl. LLM) | 1.5 ms | 8.0 ms |
| Quorum WAL commit (2-of-3 AZ NVMe) | 0.6 ms | 2.5 ms |
| O(1) `branch race` fork (3 parallel candidates) | 0.1 ms | 0.5 ms |
| Full cold hydrate from S3/R2 (2 MB workspace, lazy page demand) | 18 ms | 55 ms |
| Cross-node A2A `TASK` handoff + zero-copy snapshot mount | 1.2 ms | 5.0 ms |

---

## 14. Incremental Build Roadmap

Building this does not require a multi-year rewrite in the dark. Each phase ships a measurable, standalone milestone while preserving Walnut's existing CLI and `smoke/run.py` test suite.

### Phase 1 — Core Decoupling & Clean Boundaries (4–6 weeks)
* Extract `walnut-core` from the CLI so terminal UI crates (`syntect`, `pulldown-cmark`, `rustyline`) and ingestion crates (`calamine`) are strictly optional/external.
* Introduce clean **Storage/VFS** and **Egress** traits so outbound LLM/MCP/webhook calls no longer assume direct in-process `ureq`.
* Add `walnut push` / `walnut pull` snapshot manifest format (4 KB page chunking + BLAKE3 hashing) as the foundation for local-to-cloud parity.

### Phase 2 — Single-Node Dense Runtime Prototype (`walnutd`, 6–10 weeks)
* Build the single-node `walnutd` daemon (in stripped Rust or Zig) running stripped `sqlite3.c` over `walnut_vfs` (L1 RAM + L2 local NVMe + S3/R2 async archival).
* Replace the warm CPython worker pool with **CoW CPython-WASI Golden Snapshots** (`MAP_PRIVATE` / `userfaultfd` + `madvise(MADV_DONTNEED)`) and a baseline WASM JIT (Winch / custom), backed by in-memory virtual `/workspace`.
* Replace `sqlite3_backup` in `branch race` with O(1) CoW page overlays.
* **Exit Gate Benchmark:** Demonstrate 10,000 idle agents + 1,000 concurrent active agents on 1 machine, < 200 µs CoW Python boot, < 100 µs `branch race` fork, and 100% pass rate on `smoke/run.py`.

### Phase 3 — Stateless Edge/Egress Gateway & Turn Hibernation (6–8 weeks)
* Deploy the stateless Edge & Egress Gateway: TLS termination, secret vault injection, SSRF IP pinning, HTTP/2 LLM connection pooling, and SSE pass-through streaming.
* Implement full Durable Object hibernation during LLM calls (`0 B` worker RAM during 15 s token streams).
* Begin shifting high-level Walnut orchestration (`chat` loop, MCP framing, ingestion) into versioned **System WASM** modules.
* **Exit Gate Benchmark:** 50,000 concurrent simulated streaming LLM turns held at Edge while worker node RAM stays flat; zero API keys present anywhere in `walnutd` process memory.

### Phase 4 — Multi-Node Cluster, Native A2A Mesh & DST (8–12 weeks)
* Implement consistent-hash shard routing, fenced `epoch` leases, and 2-of-3 AZ Quorum NVMe WAL replication.
* Implement the binary A2A Mesh Router: WAL-tailed `_team_outbox`, UCAN/macaroon capability verification, zero-copy 64-byte `SNAPSHOT` mounts, hierarchical budget escrows, cycle detection, cascading cancellation, and **A2A Protocol Crystallization**.
* Stand up the Edge external A2A / MCP federation bridge.
* Build and run the single-threaded **Deterministic Simulation Testing (DST)** suite + new TLA+/Lean proofs (`LeaseFencing`, `QuorumWalCompaction`, `EscrowConservation`, `MeshDelivery`).

---

## 15. Open Design Risks & Research Questions

1. **Baseline JIT vs. CPython Throughput:** A single-pass baseline JIT eliminates Cranelift's bloat and compile latency, but CPython's bytecode dispatch loop (`_PyEval_EvalFrameDefault`) is hot C code compiled to WASM. *Experiment needed:* Benchmark CPython 3.15 WASI on Winch vs. Cranelift precompiled once at node boot (note: because `python.wasm` is compiled **only once per node startup**, an ahead-of-time optimized `python.cwasm` built offline by CI/Cranelift could give us **zero Cranelift in `walnutd` AND full native speed for CPython**, while using a tiny baseline JIT exclusively for user/Futamura WASM skills!).
2. **`MAP_PRIVATE` TLB Shootdowns at High Concurrency:** Calling `mmap`/`munmap`/`madvise(MADV_DONTNEED)` tens of thousands of times per second across 64 cores can bottleneck Linux's `mmap_lock` and trigger cross-core TLB shootdowns. *Mitigation to benchmark:* Pre-mapped linear memory slots per core + `userfaultfd` write-protect (`UFFDIO_WRITEPROTECT`) or per-core `io_uring`/process-per-core sharding (running 1 `walnutd` process per NUMA node or per 4–8 cores inside separate microVM cells eliminates cross-core `mmap_lock` contention completely!).
3. **Conflict Resolution in Massive Swarms:** Walnut's 3-way `merge_isolated` fails safely on same-row conflicts. For 100-agent swarms writing to shared tables, should the mesh support declarative CRDT column types (e.g., append-only logs, LWW registers, counters) or a pluggable LLM/WASM conflict-arbiter hook?
4. **Cross-Tenant Cold-Start Thundering Herds:** If a global cron tick (e.g., `09:00 UTC`) wakes 50,000 agents simultaneously, S3/R2 GET latency could spike. *Mitigation:* Deterministic cron jitter (unless `exact_timing` is explicitly requested), predictive pre-warming of manifests from L2 NVMe, and coalesced S3 segment reads.
5. **SQLite Vacuum & Page Fragmentation Over Years:** Long-lived Durable Agents that insert/delete millions of rows over years will fragment 4 KB pages. Background online compaction during idle windows (rewriting live B-tree pages into fresh sequential L3 segments) should be built directly into the L3 compactor.
