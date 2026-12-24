# Walnut learnings

- 2026-12-24. The MCP search adapter of `c552736` (`mcp::search` in
  [src/mcp.rs](src/mcp.rs)) failed against the live Parallel server. It
  sent `objective` and no `search_queries`. With `search_args` it
  returned titles with empty bodies. Its guesses about argument names
  and result keys fit Z.ai only. It is removed. With
  `search_model=mcp:SERVER`, the line `request("search_sources", ...)`
  returns an error that teaches the call. The model reads the tool
  schema in `_mcp_tools` and writes the call in Lua with
  `walnut.mcp(server, tool, arguments)`. The reason: a raw Parallel
  `web_search` result is 31,463 characters as a Lua table, and
  `max_chars` is 8,000. Only code from the model can select fields
  before the cut. A step result longer than `max_chars` now ends with a
  note that gives the full count. See
  [the model writes the call in Lua](notes/mcp-client.md#the-model-writes-the-call-in-lua).

- 2026-12-24. Seven live turns with `zai/glm-5.4` confirmed the Lua
  call of an MCP tool. Each answer agreed with the public page of the
  project. Three lessons:
  - The model copies the example. After it read the skill of the
    server, it returned selected fields in 5 of 5 search calls. When it
    did not read the skill first, it returned the whole result in 6 of 6
    calls. The server rejected 2 of the 6 for a wrong argument. Walnut
    cut both search results of Parallel at `max_chars`.
  - `request(...)` is a trap in a program. In CPython it returns the
    operation and the arguments, and it runs nothing. In 4 of 4 turns
    that tried to fetch a page, the model wrote a program around it and
    lost three or four calls. The text of `research` in `164e32b` had
    lost the sentence of `main`: "Run each line separately in Python."
  - The model does not always read before it calls. In 2 of 5 turns on
    Z.ai it sent the argument `query`. The server rejected the call. The
    turn lost one model call in turn 6. In turn 5, the wrong call shared
    a step with a failed `skill` call, so it lost none.
  See [live turns with a model](notes/mcp-client.md#live-turns-with-a-model).

- 2026-12-24. A binary from a feature worktree opened the default
  workspace `~/.walnut.db` during a `--help` check and upgraded it from
  schema 31 to 32. The installed Walnut supports 31 and refused the
  workspace. The repair restored the two changed skill rows and
  `user_version` from the managed backup, in one transaction. Two runs
  with words in place of a subcommand then started turns in the latest
  conversation of that workspace, and used the real model. A script
  removed the rows of those turns after a rehearsal on a copy. Lessons:
  - Run a worktree binary only with `--db PATH` or `WALNUT_DB`.
  - `walnut wasm exec LANGUAGE CODE` runs code and starts no turn.
  - `walnut WORDS` does not check for a subcommand. The words become
    the prompt of the latest conversation. The run first resumes the
    open turn of that conversation.
  - A closed pipe stops `walnut` during a turn, and the turn stays
    open. Write the output to a file. Do not pipe a turn into `head`.

- 2026-12-24. The Z.ai address `https://api.z.ai/api/v1` can return an
  error with HTTP 200 and `"success":false`. [The model client](src/model.rs)
  checks the body before it reads the output. See the
  [provider notes](notes/openai-compatible-providers.md).

- 2026-12-17. [Walnut’s module loader](src/wasm/mod.rs) uses a host key
  for compatibility. [Wasmtime](https://docs.wasmtime.dev/api/wasmtime/struct.Module.html#method.deserialize)
  requires trusted compiled bytes. The [cloud transfer design](notes/walnut-cloud-v1.md#workspace-transfer)
  discards imported native caches before execution.

- 2026-12-17. The [workspace schema](sql/schema.sql) stores host paths,
  credentials, and pending deliveries alongside user data. A SQLite
  backup preserves these records. The [cloud proposal](notes/walnut-cloud-v1.md)
  separates a local backup from a transfer to a new agent identity.

- 2026-12-17. All 28 direct dependencies in `Cargo.toml` are in use.
  `cargo rustc --profile ci --locked -- -W
  unused-crate-dependencies` reported none, with and without the
  `benchmark` feature. A scratch project with one unused crate showed
  that the lint fires on Rust 1.98.1. Clippy with `-D warnings` passed.
  No code changed.
  - The `zip` line in `Cargo.toml` has `default-features = false` and
    no features. The `deflate` feature reaches `zip` only because
    `calamine` asks for it. Only that shared feature lets the archive
    reads in `src/artifact.rs` and `src/wasm/cpython.rs` decompress
    entries. Open: add `features = ["deflate"]` to the `zip` line.
  - `Cargo.lock` lists `jiff` 0.2.46 because `deser-core` 0.10.2 lists
    it as an optional dependency. Walnut does not enable that feature,
    so Cargo does not compile that version.
  - Later on 2026-12-17, no file in `src/` names `wasm-encoder` in the
    working tree. Another session made that change, and it is not
    committed. At `4932c2d`, `src/wasm/compile.rs` used the crate in
    2 lines.

- 2026-12-17. A research of the dependencies found no known
  vulnerability in `Cargo.lock` on that date. The RustSec database
  (commit 2026-12-17) and the OSV database agree. Two locked crates
  are unmaintained: `chrono` 0.4.46 (RUSTSEC-2026-0543) and `bincode`
  1.3.3 through `syntect` (RUSTSEC-2025-0141). No code and no
  dependency changed. The report is in
  `/notes/2026-12-17-walnut-dependency-research.md`.
  - CI runs no advisory audit. RustSec published 78 advisories from
    2026-10-01 to 2026-12-17 for crates that compile into Walnut on
    Linux. The lock file is current for all of them.
  - `wasmtime` 51.0.1 is the security boundary for the WAT that the
    model writes. Wasmtime releases a major version each month. Its
    security fixes come about as often.
  - The installer of CPython-WASI in `src/wasm/cpython.rs` compares
    the hash of the download with no value. GitHub publishes a SHA-256
    digest of the asset.
  - `deser` and `deser-json` describe themselves as experimental and
    have one maintainer. No document records the reason for the choice.
  - Walnut loads the column `precompiled` of `_wasm_artifacts` and the
    file `python.cwasm` with the `unsafe` function `Module::deserialize`.
    wasmtime does not validate those bytes. The authorizer of SQL blocks
    the writes of the model. A workspace database from another source
    is trusted input.
  - Open: `signal-hook` 0.3.18 is 587 days old, and version 0.4.6 is
    current. `Cargo.toml` declares no `rust-version`, but `wasmtime`
    needs Rust 1.97.0.

- 2026-12-17. Both failed calls from the [paired review](notes/2026-12-17-paired-review.md#local-tool-replay-on-2026-12-17)
  passed on replay. `read_local` accepts a positive `limit` within the
  existing page caps. `search_local` accepts a regular expression in
  `pattern`. The original `query` still treats vertical bars literally.

- 2026-12-17. In a [paired review](notes/2026-12-17-paired-review.md),
  Walnut and Pi each reported six issues. Five overlapped. Walnut ran
  solo, reused 85.5% of main input and cost about $0.445 versus $0.367
  for Pi. Two Walnut lookups used invalid arguments. Both recovered.

- 2026-12-17. [History replay](notes/history-replay.md) confirmed 25
  changes to earlier history across 61 follow-up requests. Keeping recorded
  results until compaction reduced that count to zero. This increases the
  size of long requests. Provider savings remain unmeasured.
  - Schema 19 records reported cache writes in `_usage.cache_write_tokens`.
  - Workers ignore a leading `Luna:` when matching skills. The model now
    sees the solo suggestion and the limits for local searches.

- 2026-12-17. A [bug review against Pi](/notes/2026-12-17-walnut-vs-pi-bug-review.md)
  used 11 times more tokens than Pi for one prompt. The two reports
  share 4 findings.
  - The excerpt rule of `sql/history.sql` rewrote the history before 25
    of 61 follow-up requests. The provider then reused at most the first
    prompt of the turn, and only for about 30 seconds. The review estimated
    the cost at 67 to 70 percent of the main model cost. Workers made 17
    calls that read earlier results again from `_team_evidence`.
  - Each model response is one Python snippet. A worker that sent one
    request in each snippet used 41 calls. A worker that sent two to
    four requests used 13 calls.
  - A task that starts with `Luna: ` gets `luna`, `decide_batch`, and
    `decisions` in its skill shortlist, and `local_files` falls out. An
    offline replay of `sql/skills.sql` confirms it. The worker spent 6
    of its first 8 calls on the tools.
  - The clock message now costs 57 cached tokens in each call. The note
    of 2026-12-15 measured about 620.
- 2026-12-16. A comparison with `bare` (research note in
  `/notes/2026-12-16-bare-vs-walnut-learnings.md`) found two gaps and one
  test gap. No code changed.
  - A local command and an MCP server inherit `OPENAI_API_KEY`
    (`src/local.rs`, `src/mcp.rs`). `record` writes each output to `_log`
    with no mask. The Git views already use `bwrap --clearenv`.
  - A scheduled job has no time limit or step limit. The systemd unit
    sets no `TimeoutStartSec=`. A job that stops after 3 attempts reports
    one time, and each later tick exits 0.
  - CI sets 4 of the 34 settings through `walnut config`: `route`,
    `luna_review`, `compact_at`, and `sql_timeout`.
  - Measure before you adopt a guard from another agent. The completion
    guard of `bare` matches 0 of 416 benchmark turns.
- 2026-12-16. [Code Mode](notes/code-mode.md) already works through Python
  `mcp()` calls. Measure tool discovery separately from execution. The
  server summary switches from names to a count above 12 tools.
- 2026-12-15. A [new chat](notes/guide-checks.md#boundaries-of-a-clean-slate)
  keeps the current workspace. A new workspace still uses the model
  credentials from the environment. For [workspace recovery](notes/guide-checks.md#workspace-changes-after-v030),
  take the snapshot through a separate reader while the upgrade holds
  the write transaction. Four concurrent opens produced one backup.
  Close chat and completion connections before taking an exclusive lock
  for replacement.

- 2026-12-15. The [state machine review](notes/state-machines.md) found
  that isolated tasks counted their own lease as contention. The
  [worker](src/team.rs) now checks the owner, task, turn, and branch
  before publishing results or counting a failure. A successful merge
  closes the child turn. A suspended team schedule keeps its due time.
  Check the retry row before treating a due schedule as runnable.

- 2026-12-15. A [full codebase review](notes/codebase-review.md) found
  that resetting the version to 1 skipped upgrades. Version 12 restores
  upgrades and checks the content of shipped defaults before replacing
  them. Version 13 adds the outbox and effect journal checks.
  [Remediation checks](notes/remediation.md) cover release workspaces,
  read permissions, retries, compilation, and history size.
  - Two of six finder agents stopped on API rate limits, and the verify
    pass did not run.
  - Two reported defects came from databases assembled from schema
    files. Those never ran the upgrade loops of a release. Check the
    upgrade path of each release before you trust that reproduction.
  - An [independent run](notes/remediation.md#independent-check-on-2026-12-15)
    found that the list of prior hashes covered the releases but missed 16
    bodies from development commits. Version 14 completes the list. Build
    such a list from each commit of `sql/seeds.json`, not from the tags.
  - The same run found that an isolated task discarded its draft when the
    budget stopped a required review. The journal pointer in the error
    message was wrong. Check each message that points to data in the
    isolated path, because that path runs on a branch copy.
  - A deadline stops a task in every phase, because `ready` cancels a
    task at its deadline too. Before you relax a limit in one function,
    find each other place that enforces it.
- 2026-12-15. Recheck local grants after the first read prompt. An edit
  can trigger that prompt, and the user can block edits there. Record
  the grant before delegation so direct agents can read the same folder.
  See [local approval checks](notes/current-runtime-checks.md#local-approvals).

- 2026-12-15. `walnut undo TURN` no longer fails with "FOREIGN KEY
  constraint failed" when a later turn saved a file with the same
  content. `owner::undo` runs the blob deletes last and keeps a blob that
  an entry still uses. Smoke checks passed for both undo orders,
  `walnut fs import`, and a blob that no other entry uses. Undoing both
  turns in that order leaves the shared blob without an entry, because
  the later turn never inserted it.
  [Guide checks](notes/mcp-client.md#guide-checks-on-the-release-binary)

- 2026-12-14. Fixed the 15 codebase-review findings.
  Smoke checks on a scratch workspace confirmed these fixes:
  - Workspace paths match by literal prefix. `LIKE` treated `_` as a
    wildcard and ignored case, so removing `/report_1` also removed
    `/reportA1` and `/REPORT_1`.
  - Python sync applies deletes before writes. Replacing a file with a
    directory no longer loses the new files.
  - `walnut undo TURN` refuses when a later turn changed the same row, or
    the same table for statements without a rowid. It compares tables
    with a SQLite authorizer on a read-only connection.
  - Undo and branch merges defer foreign keys until commit.
  - Undo tracks `WITHOUT ROWID` tables by primary key. It refuses writes
    to tables that have no key.
  - Compiled scalar and tier-2 skills trap on `i64` overflow, so replay
    falls back to CPython.

  The team lease, the cancellation guard on merge, the model status check,
  Ctrl+C retry cancellation, compaction of unread mail, ordered MCP replay
  and MCP `isError` compiled without an end-to-end run until the release
  checks of 2026-12-16. See [Release checks](#2026-12-16--release-checks).
  Branch merge still could not snapshot `WITHOUT ROWID` tables.
  - Update of 2026-12-16. Commit `9174161` added the support. A merge
    reads a `WITHOUT ROWID` table by primary key: integer, text, binary,
    and composite keys. A key of another type stops the merge before any
    change. The check [benchmark/branch_keys.py](benchmark/branch_keys.py)
    passes 6 of 6 cases on the builds after that commit, and 1 of 6 on
    the tag v0.3.0.
- 2026-12-14. The default [soul](sql/seeds.json) now asks for concise,
  clear answers in ASD-STE100 with 20% freedom, and a witty tone.
- 2026-12-14. The [artifacts skill](sql/seeds.json) told the model to give
  only the saved ID, so Walnut suggested `walnut export 3` without a path.
  The command failed with "invalid artifact arguments". The skill now names
  `walnut export ID PATH`, and [artifact.rs](src/artifact.rs) prints usage.
  Saving and exporting one report took 23 calls and about 250k tokens. That
  procedure is a candidate for a skill.
- 2026-12-14. In turn 1599, Luna flagged the draft as unsupported.
  The revision replaced the database inventory with a clarification.
  [History](sql/history.sql) now keeps completed questions and answers.
  Active turns retain evidence. The [runtime](src/runtime.rs#L225) allows
  one further correction if Luna flags an incomplete replacement.
  Replaying nine completed turns reduced serialized history from 193,737
  bytes to 11,480 bytes. This measures history size only.
  The [inventory skill](sql/seeds.json) avoids restricted tables. A denied
  batch does not establish that each table in the batch is restricted.
  Fresh workspaces have walnut_memory and _team_tasks. Treat memory and
  tasks as optional tables. An isolated live run used one inventory call
  across the capability and database questions.
- 2026-12-14. Embedding [Wasmtime](src/wasm/mod.rs) 51.0.1 + WASI P1 turned
  SQLite into a deterministic, transactional agent runtime
  ([notes/wasm-runtime.md](notes/wasm-runtime.md)):
  - Pure `wasm_wat`, `wasm_eval`, `wasm_call`, and `wasm_vtab` must remain
    strictly import-free; keeping a per-connection `Weak<RwLock<Registry>>`
    keyed by SQLite handle lets `wasm_call` and `wasm_vtab` resolve
    `_wasm_artifacts` without re-entrant SQLite queries or cross-branch
    leakage.
  - Per the WebAssembly spec, `StoreLimits` denying `memory.grow` returns `-1`
    rather than trapping; guest code or fuel/epoch limits catch runaway
    allocation.
  - Precompiling CPython 3.15 WASI (`python.wasm` -> `python.cwasm`) avoids
    re-running Cranelift on every invocation (~0.51 s total CLI round-trip
    for CSV+JSON+SQL+FS), and CPython stdlib imports require ~`5_000_000_000`
    default fuel (`500_000_000` exhausts fuel inside `_PyTokenizer_Get`).
  - `walnut.py` yield-and-replay (`sys.exit(86)` + `\x1eWALNUT_YIELD:`)
    must include the 1-indexed `seq` in the yield payload so subsequent
    effect yields advance past seq 1 cleanly instead of colliding on `k.seq=0`.
  - When `WasiWorkspace` commits file deletions into `fs_entries`,
    `undo::Undo::new(db, turn, true)` is required because `undo.rs` installs
    `BEFORE DELETE` abort triggers whenever `destructive` is `false`.
  - In `wasm-encoder` 0.264.0, `MemArg` uses `target: MemArgTarget::Memory(0)`
    and `ordering: None` instead of `memory_index`.
  - Mirroring `walnut import` into `/workspace/<name>`, listing active
    `/workspace` files in `developer(...)`, and exposing `branch_race` +
    `fs_*` + `/fs` + `/wasm` in chat makes the WASM runtime directly usable
    without CLI setup.
  - Replacing exit-86 CPython reboots with a single-boot live OS pipe
    (`wasmtime_wasi::cli::{InputFile, OutputFile}` over `libc::pipe2`),
    precompiling stdlib `.pyc` once (`python -m compileall -q /lib`),
    checking `(len, mtime)` on `python.wasm` instead of re-hashing 31 MiB
    per CLI start, and storing portable `(precompiled_key, precompiled)`
    blobs in `_wasm_artifacts` cut CPython-WASI latency from `132.5–895.9 ms`
    to `51.5–74.5 ms` (`~0.13 ms` per extra `walnut.reads` RPC) and brought
    Tier-2 Futamura WASM skills to `13.8 ms` per CLI turn while running warm
    in-SQLite UDFs at `~1.5 µs/call`.
  - Unified `python` execution onto [CPython-WASI](src/wasm/cpython.rs) plus
    an offline native parser ([fast_req](src/wasm/fast_req.rs)) for literal
    `request(...)` / `[request(...), ...]` dispatch. Smoke checks on
    `target/release/walnut` verified `request(...)` dispatch offline
    (`WALNUT_CPYTHON_WASM=/nonexistent`, `cpython_auto_install=0`), CPython
    stdlib + `ast.parse` final-expr JSON + `host('reads', ...)` +
    `walnut.sql(...)` + `/workspace` mutations, VFS discard on uncaught
    exceptions, and `walnut undo <turn>` cleanup. `wasm_os.py` (all 4 suites:
    432 B Tier-2 WASM `0.0132 s` vs CPython-WASI `0.078 s`, 6/6 parity reuses,
    CPython-WASI `0.0838 s` + `undo 0.0115 s`), all 10 cases of
    `longitudinal.py --repeats 6`, all 4 Lean proofs (`formal/lean/*.lean`),
    and all 6 TLA+ TLC checks (`WasmReplay`, `WasmReplayStall`, `Outbox`,
    `Runtime`, `RuntimeStall`, `Scheduler`) passed cleanly.
  - Dogfooding `examples/` with live OpenAI turns surfaced four bugs that are
    now fixed: `walnut import` now accepts multiple positional files ([artifact](src/artifact.rs)),
    `replay_logged` ([wasm runtime](src/wasm/runtime.rs)) parses text-encoded
    model `arguments` JSON and replays logged Python calls (including calls
    that wrote `/workspace` via disposable workspace replay), CPython user
    code compiles against `linecache["<walnut>"]` instead of colliding with
    `walnut.py`, and `_wasm_effects` no longer logs the entire fuel budget on
    intermediate CPython RPCs. Added checkout/checkin warm CPython worker
    pools (`WORKSPACE_POOL`, `REPLAY_POOL`), cached `expected` outputs in
    [replay](src/replay.rs) (`squares` `proposal_check_seconds` dropped from
    `0.7896 s` to `0.3061 s`, 10-call Python turn in `0.2194 s`), expanded
    Tier-2 compilation in [compile](src/wasm/compile.rs) (`walnut.reads`,
    optional filters, `sum`/`len`/`min`/`max`, arithmetic/abs maps, recursive
    integer AST compiler with Python `//`/`%`), and added `/wasm [effects|replay|branches]`
    in [chat](src/chat.rs). Live dogfood (`22 s`, 5 calls, 12,924 tokens),
    targeted PTY/Tier-2/fuel checks, `wasm_os.py`, `longitudinal.py`, Lean,
    and TLC all passed after the final binary build.
  - Added lazy stdlib imports in `WORKER_PY` (cutting cold single-shot CPython
    WASI CLI turn from `0.1519–0.1911 s` back to `0.0938–0.1075 s` and
    `squares` `proposal_check_seconds` to `0.1711 s`), model-synthesized
    `accel-*` parity verification (`replay::accelerate_skill`) supporting both
    scalar and `{"sql": ...}`-backed WAT/WASM/Rust accelerators with runtime
    trap fallback, a `SO_PEERCRED`-guarded Unix socket sidecar (`walnut wasm daemon`,
    cutting CLI round-trip avg from `0.0965 s` to `0.0375 s`), and 3-way
    conflict-checked branch-per-worker isolated teams (`_team_branches`,
    [branch](src/wasm/branch.rs), [team](src/team.rs)).
    Verified end-to-end on `target/release/walnut`, `wasm_os.py`, all 10 cases
    of `longitudinal.py --repeats 6`, all 4 Lean proofs, and all 6 TLC models.
  - Added pure-Python wheel/zip installation into `/workspace/.pylib`
    (`walnut wasm install-pkg`, rejecting native `.so`/`.pyd`/`.dylib`/`.dll`
    extensions), cross-platform `os_pipe` / `peer_uid_ok` fallbacks off Linux,
    row-level 3-way `merge_isolated` (supporting disjoint row updates and
    implicit-rowid appends while rejecting overlapping row or explicit PK edits),
    forwarding `--allow-destructive` / `--yolo` into isolated team worker
    turns ([team](src/team.rs)), and [WasmBranchMerge](formal/WasmBranchMerge.tla) +
    extended [WasmPolicy.lean](formal/lean/WasmPolicy.lean) invariants for
    `may_merge_branch` and `use_accel` fallback. Live 4-turn OpenAI dogfooding
    on `examples/expenses.csv` + `examples/travel-policy.md` surfaced a SQLite
    3-valued `NULL` evaluation bug in [tools](src/tools.rs) when Python
    returned a plain dict without an `"operation"` key (`json_type(?1,'$.operation')='text'`
    yielded `NULL`); fixed with `IS 'text'` + `coalesce(..., 0)`. Installed
    `/home/agent/.local/bin/walnut -> /home/agent/wal/target/release/walnut`.
    All 8 live OpenAI turns (cold `63.782 s` / 28 calls / 51,774 tokens vs
    daemon `59.259 s` / 24 calls / 44,109 tokens), all 5 parallel row-merge /
    permission tests, `install-pkg`, `wasm_os.py` (all 4 suites), all 10 cases
    of `longitudinal.py --repeats 6`, all 4 Lean proofs, and all 7 TLC configs
    (`WasmReplay`, `WasmReplayStall`, `WasmBranchMerge`, `Outbox`, `Runtime`,
    `RuntimeStall`, `Scheduler`) passed on the final release binary.
- 2026-12-14. SQLite can delete a different row when a replacement violates
  a unique constraint. Reserve row IDs before appending and fail on conflicts.
  [WebAssembly review](notes/wasm-runtime.md#review-of-0be5901-on-2026-12-14)
- 2026-12-14. A documentation check of commit `0be5901` found open defects.
  The checks used `target/release/walnut`, disposable workspaces, and a local
  model stub. None of them is fixed.
  - The CPython installer does not follow redirects. GitHub answers the
    default address with `302`. So `walnut wasm install-cpython` and the
    automatic install on first use fail with `invalid Zip archive: Could not
    find EOCD`. The [HTTP agent](src/tls.rs) sets `max_redirects(0)`. A zip
    file with `--path` installs.
  - A `sql` candidate in `branch_race` runs with the destructive grant in its
    copy, and `commit` applies the change without a permission check. Without
    `--allow-destructive`, a direct `DELETE` is denied. The same `DELETE` in
    a candidate deletes the rows. [Branch](src/wasm/branch.rs)
  - A child agent gets the destructive grant when the process that starts its
    turn has `--allow-destructive` or `--yolo`. This also holds in an
    isolated copy. [Team](src/team.rs)
  - Python `read()` and `host()` for other operations fail with
    `missing host_call operation`. The [runtime](src/wasm/runtime.rs) reads
    `operation` from the arguments. The prelude puts it in the request. The
    [model instructions](src/model.rs) and `benchmark/learning.py` still tell
    the model to use `read()`.
  - The state of a forked branch lives in a static map of the process.
    `diff`, `commit`, and `discard` fail in the next process with `unknown or
    already closed branch`. Only `race` works from the shell.
  - `run.py` and `local.py` count host calls in `_log` rows of kind `host`.
    No code writes that kind, so the count is always 0. The `local` arm of
    `local.py` expects 2. I read this in the code and did not run `local.py`.
  - `fs_entries` and `fs_blobs` have no underscore. The model can read them
    and can insert rows without the file store layer.
  - `walnut wasm exec` exits with code 0 when the call fails. The usage line
    of `walnut wasm` without arguments omits `install-pkg` and `daemon`.
  - `walnut wasm compile` reports `Query returned no rows` for an unknown or
    ineligible skill.
  - Owner commands record no undo rows. `walnut fs write` and `walnut
    import` change `/workspace` without a record in `_undo`.
- 2026-12-14. Fixed four of the open defects above. A local model stub and
  disposable workspaces checked each fix on `target/release/walnut`.
  - The CPython download uses a separate [HTTP agent](src/tls.rs). It
    follows up to 5 redirects over HTTPS only. Model, MCP, and outbox calls
    still follow no redirects. A status other than `200` now fails with the
    HTTP code. The default address installs into a fresh `HOME`.
    `--url http://...` now fails. Use `--path` for a local zip file.
  - A `sql` candidate in `branch_race` uses the destructive grant of the
    turn. `commit` reads the same grant. Without it, `commit` rejects
    dropped tables, schema changes, and changed or removed rows, and the
    delete guards stay on. The owner CLI (`walnut wasm branch`) keeps full
    rights. [Branch](src/wasm/branch.rs)
  - A child agent gets the destructive grant only when the process allows it
    and the delegating turn has `destructive` or `yolo` in its journaled
    permissions. The delegating turn is the parent task's turn, or the root
    turn from a `turn:` budget scope. Tasks from `walnut team spawn` keep the
    process flag. Event and peer tasks get no grant. [Team](src/team.rs)
  - Still open: `read()`, branch state across processes, the `_log` host
    count, `fs_*` table names, `wasm exec` exit code, `wasm compile` errors,
    and owner undo rows. `merge_isolated` still applies merges with full
    rights. Child turns without the grant limit what reaches it.
- 2026-12-14. Interactive chat reports its state with OSC 7501 (the
  Program Status Protocol, spec revision 0.4 at
  https://www.superlogical.com/rex/docs/build/program-status). The
  root record moves through `idle`, `working`, `blocked:kind=permission`,
  `done`, and `error`. Team tasks appear as `id=task/<n>` child records. Exit
  sends `state=clear`. `done`, `error`, and paused/waiting states stay until
  the user submits the next line. The status is display output only and is not
  journaled. Output that is not a terminal, or `WALNUT_NO_STATUS`, turns it off.
  - A PTY smoke run with a live model showed the root sequence and a
    declined local read as `blocked`. The child task records were not run.
  - `walnut chat --new` sends "chat --new" as a prompt. Run plain `walnut`
    for the REPL.
  - `OSC 0` mirrors the state into the terminal tab title (`◐`/`◑ walnut`
    alternating every ~560ms while working, `? walnut` blocked, `✓ walnut` done,
    `× walnut` error, `walnut` idle), saving the prior title with `CSI 22;0 t`
    and restoring it with `OSC 0` + `CSI 23;0 t` on exit, gated by TTY and
    `WALNUT_NO_STATUS`.
- 2026-12-14. MCP client on branch `feat/mcp-client`. The owner registers
  servers with `walnut mcp add`. Each chat attaches servers with `/mcp`.
  Only attached servers add text to the developer message. Python calls
  `mcp(server, tool, arguments)` and `mcp_read(server, uri)`. Live checks
  against `ohya mcp` v0.10.0 on a temporary hub: 12 to 18 ms for each call
  with a new process, 89 ms for a probe that also lists the tools.
  [MCP client note](notes/mcp-client.md)
  - Python `host(op, ...)` for generic operations failed on `main` with
    `missing host_call operation`. The kernel read `operation` from the
    nested arguments. The fix reads it from the top level of the request
    and keeps the nested form for raw WASM.
  - The WASM kernel runs a pending external `host_call` again after a
    crash. MCP calls use the `approved` marker to refuse the same call
    ID again. A new call of the same tool has a new call ID and runs
    again after the approval. That is the limitation of the model
    `McpCallRetry`. Corrected on 2026-12-16.
  - `branch_race` candidates can make host calls. MCP allows only
    read-only tools in branches.
  - `walnut run --session X` stores the session as `agent-X`.
  - In a subquery on `_mcp_tools`, a bare `name` resolves to the tool name.
    Qualify the server name.
- 2026-12-14. MCP follow-up. Delegated agents get no servers by default.
  Their first call asks the user in the parent chat: this agent, all agents
  of the chat, or deny. Streamable HTTP works with JSON and SSE responses and
  header secrets. MCP prompts become editable text skills `mcp-SERVER-NAME`.
  [MCP client note](notes/mcp-client.md)
  - Children of a chat run in worker threads of the chat process. Prompts
    from children need a lock so that they do not overlap.
  - SQLite drops the JSON subtype of a scalar subquery. Wrap it in `json()`
    inside `json_object`, or the server receives a string.
  - Python MCP SDK 2.3.0 renamed FastMCP to `MCPServer`. Pin `mcp<2` for
    FastMCP test servers.
  - `pkill -f PATTERN` matches the shell that runs it when the pattern
    appears in the same command line. Use `pgrep -f "name[.]py" | xargs kill`.
- 2026-12-14. Chat input. A bare word that names a command, such as `exit`,
  does not go to the model. The chat prints a hint and prefills `/exit`.
  The same word on the next line goes to the model.
  - `pgrep -f 'cargo build'` in a wait loop matches its own shell, so the
    loop never ends. Use `pgrep -f "cargo[ ]build"`.
- 2026-12-14. Large MCP results from `request("mcp_call")` go to
  `/workspace/mcp/` in `fs_blobs` and the output gives the path.
  Replay-verified Python skills can call read-only MCP tools. Checks use
  the responses recorded in `_wasm_effects`. Live runs use the normal
  gates. [MCP client note](notes/mcp-client.md#replay-verified-skills)
  - `walnut config` accepts only keys from `defaults` in `sql/seeds.json`.
    `mcp_timeout` was missing, so the timeout hint pointed at a setting
    that the CLI refused. Add each new `team::cfg` key there.
  - `db.scalar::<Option<T>>` fails with "Query returned no rows" when no
    row matches. Add `.optional()?.flatten()`.
  - The model router uses `/responses` without tools. A stub model must
    send scripted `exec` calls only to requests that list the `exec` tool.
- 2026-12-14. Cleared remaining open defects and MCP follow-ups on `main`.
  - `walnut wasm exec` exits non-zero on failure via `LAST_OK`, activates
    `local::configure` + `local::begin` so Python `read()` works (`[package]\n`),
    `walnut wasm compile` reports an explicit error for missing/ineligible
    skills, `walnut wasm` usage includes `install-pkg` and `daemon`, and
    `benchmark/run.py` sums `_log` + `_wasm_effects` for `host_calls`.
  - Branches persist across CLI processes under `<db_dir>/.walnut-branches/`
    with `_wasm_branches.path`, `walnut wasm branch list|exec`
    work end-to-end, `merge_isolated` checks the child turn's journaled
    `destructive` grant, and owner `walnut fs write|rm|import` and
    `walnut import` record `_undo` rows via `undo::owner_turn`.
  - Verified-skill live MCP RPCs pause `WarmWorker`'s epoch deadline and
    `replay::compute`'s deadline (verified with a 10.5 s live MCP call).
  - Remote HTTP MCP supports OAuth 2.1 (`walnut mcp add --oauth`, `auth`,
    `logout` with PKCE `S256`, RFC 9728/8414/7591/8707, loopback callback,
    and automatic `refresh_token` refresh stored in `_mcp_oauth`).
  - Opt-in warm stdio pool (`mcp_pool=1`) reduced 5 sequential `mcp()` calls
    to a Python stdio server from `0.233 s` (5 inits) to `0.135 s` (1 init).
- 2026-12-14. Check the merged database after branch verification.
  SQLite can cascade deletes when a merge uses `INSERT OR REPLACE`.
  [Branch review](notes/wasm-runtime.md#branch-review-on-2026-12-14)
- 2026-12-14. Reserve the filesystem journal entry in the same transaction
  before applying the file changes. Give each independent branch command
  a distinct call ID so that recovery skips only retries.
  [Recovery check](notes/wasm-runtime.md#checks-after-the-fixes)
- 2026-12-14. Tag a release only from a clean tree. A review left four
  verified fixes uncommitted, and commit `493fc06` holds them before the
  `v0.2.0` tag. `benchmark/wasm_os.py` and 33 checks in disposable
  workspaces passed on the release binary.
  [Release checks](notes/wasm-runtime.md#checks-before-v020).
- 2026-12-14. The HTML guide describes 0.2.0. Run guide checks on the
  binary from the release archive. Another session rebuilt
  `target/release/walnut` from `main` during the checks. `curl -O URL1
  URL2` prints the second file to stdout, so write `-O` for each address.
  - `walnut undo TURN` fails with "FOREIGN KEY constraint failed" when a
    later turn saved a file with the same content. Two files with one
    digest share one `fs_blobs` row, and the undo deletes it. Undo the
    later turn first. Fixed on 2026-12-15.
  - `main` (`a0e8d19`) changed the reopen banner after the tag. The guide
    keeps the 0.2.0 text, which both revisions print.
  [Guide checks](notes/mcp-client.md#guide-checks-on-the-release-binary)
- 2026-12-15. The HTML guide describes 0.3.0. 230 checks in seven
  temporary scripts passed on the build of `b925434`. Run each script on
  the binary from the release archive before you tag.
  - The first question for a local read has the choices `r`, `y`, and
    `g`. `mcp()` in Python returns the full answer. Only a final
    `mcp_call` request saves a long result as a file.
  - A turn that resumes after a restart has no access to local files.
    It asks nothing, and each read, edit, and command fails. The guide
    said that it asks again. After a crash, `/resume` answers `session
    busy` until the lease ends.
  - In a test with `pty.openpty` and a child in a new session, byte
    `0x03` on the terminal did not stop a turn. Send `SIGINT` to the
    child process to test Ctrl+C.
  - `walnut backup` in 0.3.0 upgrades an old workspace before it saves
    the copy. In the notes of a release, say that the reader runs the
    command with the old Walnut.
  [Guide checks](notes/guide-checks.md)

## 2026-12-14 · Chat reopen looked broken

- Walnut reopened the last chat and the finished turn correctly, but the
  user read it as "did not resume". Causes: Ctrl+C at an idle prompt
  always suggested `/resume`, and the banner showed only the last prompt.
- Fix in `src/chat.rs`: the Ctrl+C hint names `/resume` only when a turn
  is open. The banner shows the last prompt and the last reply, or
  "Unfinished turn · /resume to continue".
- Open: `last_session` picks the newest chat from any directory. A chat
  that started in `~/wal` continued a Ploplet task from `~/ploplet`. `_log`
  does not record the working directory, so a per-directory choice needs
  a schema change.

## 2026-12-14 · Routed effort was hidden in chat

- Luna picks `low`, `medium` or `high` for each turn. `terminal::status`
  replaced the `effort:` line with a plain `Thinking` label, so the
  spinner never showed the level. A worker conflict raises the main
  request to `high` in `sql/respond.sql`, and nothing printed that.
- Fix: the spinner label is now `Thinking · <level>`. After a review
  logs a `conflict` revision in auto mode, `decisions::review` prints
  `effort: high (worker conflict)`. Fixed mode ignores conflicts, so it
  prints nothing.

## 2026-12-15 — Command review

- [CLI review](notes/cli-review.md) records how bare prompts can resume
  earlier chat work. Use `walnut run` for a fresh agent session.
- File import also records undo information and creates spreadsheet tables.
- A run can save multiple attachments and start the turn with
  `runtime::start_in` in one transaction. Read the files first. Keep
  import output out of the structured response. Each attachment retains
  its own undo entry.
- A child process can finish a fresh session in the shared workspace
  while the parent waits for a model response. The local stub confirmed
  this behavior. Managed delegation still handles shared budgets.

## 2026-12-15 — Workspace usage

- The [session review](notes/session-usage.md) separates 65 requests from
  25 child sessions. Seven requests account for 382 of 584 model calls.
- In the longest review, two drafts took 192 seconds of 403. Measure
  drafting and verification separately from child work. Check whether
  targeted revisions preserve accuracy before claiming any savings.

## 2026-12-15 — Current runtime checks

- [Independent checks](notes/current-runtime-checks.md) supersede earlier
  priorities based on historical sessions. Recovery, export guidance and
  filter learning passed the tested cases. Do not use personal workspace
  data or examples as benchmark inputs.
- A draft prefix can collide in the review cache. The temporary build
  distinguished changed drafts while retaining identical cache hits.
  It also returned completed child files and accepted a final answer
  exactly at the budget limit with review disabled.

## 2026-12-15 — Release verification

- [Current release checks](notes/current-runtime-checks.md) cover review
  cache identity, child artifacts, token limits and field errors. The
  final transaction can accept an answer exactly at the limit. A pending
  review or tool call still needs budget.
- A failed child can leave committed files. The parent lists files from
  successful children and counts only the files returned to its caller.

## 2026-12-15 — Implicit state machines

- [State machine fixes](notes/state-machines.md) cover nine cases. Each
  case lists its change and the checks that ran.
- An authorizer sees tables, not values. To limit what a sandbox insert
  writes, compare a count of rows that are not plain pending rows before
  and after the statement. Updates and deletes stay denied.
- Count a delivery attempt when you claim it, not when the result
  arrives. Otherwise a crash during the send never uses up an attempt.
- Do not rebuild a parent table with `ON DELETE CASCADE` children while
  foreign keys are on. `DROP TABLE` deletes the child rows. Validate in
  code instead, and add the check only to new tables.
- `walnut run --session ID` stores the session as `agent-ID`. The
  `lease` setting has a 10-second minimum.
- `walnut run --resume` and chat skip `local::begin`. A resumed turn
  loses the local grant, so `host_call` is denied.

## 2026-12-15 — Binary portability

- The release binary needs `GLIBC_2.38` and `GLIBC_2.39`. In an
  `ubuntu:22.04` container with glibc 2.35, `walnut --help` stops with
  exit code 1 and two "version not found" errors. SWE-bench images use
  Ubuntu 22.04, so Walnut cannot run in them with this binary.
- Build for an older glibc before you run the binary in such a
  container. The `x86_64-unknown-linux-musl` target and `musl-gcc` are
  present on this machine. A static build is not yet tested.
  - Update of 2026-12-15. A static build passed the recovery checks and
    started in Ubuntu 22.04. See [Three agents on everyday tasks](#2026-12-15--three-agents-on-everyday-tasks).
    That build is older than the later repairs. The build of 2026-12-16
    replaces it.
  - Update of 2026-12-16. A static build of the branch `request-cache`
    (digest `1c3a4336…`) passes 16 of 16 smoke cases, the key check and
    the recovery check on this host. In `ubuntu:22.04` it creates a
    workspace, downloads the CPython runtime in 15 seconds, and exits
    with 130 on SIGINT. The copy is `/tmp/wal-cache/walnut-static` on this
    machine. Git in Bubblewrap is not tested in a container. No artifact
    is published. See the
    [implementation notes](notes/implementation.md#static-build-of-the-new-source).

## 2026-12-15 — Three agents on everyday tasks

- The [three-agent comparison](benchmark/README.md#compare-three-agents-on-everyday-tasks)
  ran Walnut at `b925434`, Pi 1.10.0 and mini-SWE-agent 2.4.6 on the
  research, expenses and multiple files tasks with `gpt-6.2-sol`. Each
  pass has one run per cell. Pass 1 used the base prompts. Pass 2 added
  one sentence that asks for the answer in the final message.
- Walnut and Pi gave correct answers in all six runs each. Walnut needed
  8.8 to 22.6 seconds and 6 to 12 calls. Pi needed 6.1 to 18.9 seconds
  and 4 to 9 calls. Walnut was slower than Pi in each pair of runs, by
  0.4 to 7.4 seconds. Two runs per cell cannot show the variance. The
  cost of a cell changed by up to 100 percent between the passes, and
  the tasks are Walnut fixtures.
- One pass of three tasks cost about 0.07 USD (pass 1) and 0.12 USD
  (pass 2) for Walnut. These are estimates from its tokens. Pi reported
  0.05 and 0.06 USD. `mini` reported 0.07 and 0.08 USD.
- Walnut read 0 to 43 percent of its input tokens from the prompt cache,
  and Pi read 63 to 81 percent. Two causes are in the code.
  `src/model.rs` appends a developer message to the end of each request,
  and the message starts with the current time. So each model call reads
  about 620 tokens fewer than the full previous prompt. This gap is in
  15 calls of five runs. The sixth run (pass 1, expenses) stayed below
  the cache minimum. `sql/history.sql` replaces a long result with an
  excerpt when it is older than the six most recent results. The next
  call then reads no cached tokens (pass 2, files, last call). With the
  cache use of Pi, the cost of these six runs would be 37 to 52 percent
  lower.
- `mini` stated no complete answer in six runs, with and without the
  added sentence. Its default prompt frames each task as "Please solve
  this issue" and ends with a submit command. Its command output held
  the correct expense values. With the sentence it named `opened` and
  `NOFOLLOW` for research. For files it wrote "I found all four limits"
  and named only the five-attempt cap.
- The Responses API path of `mini` 2.4.6 with litellm 1.113.5 fails on
  the second request with `Unknown parameter: 'input[3].async_'`. The
  default chat completions path works.
- In the research task of pass 1, Walnut first searched for two names
  that are not in the files (`O_NOFOLLOW` and `open_local_read`). This
  cost one of its seven calls.
- A read of the six journals shows the same pattern. Walnut spent 9 of 38
  model calls on work that gave no new fact. Three calls searched for
  invented names. Two calls read the body of `local_files`, because the
  shortlist did not offer it. Two calls failed in `request()`. Two calls
  repaired a number check that rejected a negative amount. Pi spent 3 of
  31 calls.
- `request()` returns a descriptor. The host runs it only when it is part
  of the final value of the code. In pass 2 of files, the model used the
  descriptor as a result in Python (`json.loads(request(...))` and
  `request(...)['matches']`). Each failure returned a traceback of about
  400 to 640 characters. No skill states the rule for this case.
- In both runs of the files task, `local_files` was the sixth candidate
  of the shortlist, and the list keeps five. `sql` and `team` came first
  as exact names. Luna chose `artifacts`. An offline replay with the
  shipped catalog of 31 skills shows two repairs. Eight slots offer
  `local_files` sixth, and the other two lists stay the same. The bm25
  order with all terms offers it fourth and drops `artifacts`. Whether
  Luna then selects it is an open question.
- In pass 2 of research, the review flagged a correct draft as
  unsupported at 0.99. `decisions::review` gives the reviewer the first
  800 characters of the last four results. The reviewer saw 2,514 of
  7,897 characters, and two excerpts ended before the lines that the
  draft cited. The revision stated the same facts. It cost one model
  call, one Luna call and about 2.6 seconds.
- The [improvement plan](notes/improvement-plan.md) orders the work from
  these lessons and from the open items of the notes.

## 2026-12-15 — Improvement plan review

- The six saved Walnut runs contain 32 consecutive main model call
  pairs. The 15 gaps of 618 to 637 tokens total 9,331 tokens.
  Recovering just those tokens would save an estimated 11.7% at the
  [runner prices](benchmark/agents.py). The effect of moving the
  developer message remains open. See the [calculation](notes/improvement-plan.md#cache-calculation).
- [Local grants](src/local.rs) can retain a recorded read grant when
  a turn regains process ownership. [File tools](src/tools.rs) skip
  the prompt for that grant. The [plan](notes/improvement-plan.md)
  puts folder identity before renewed access. These changes are pending.

## 2026-12-15 — Implementation measurements

- [Repeated trials](notes/implementation.md) now separate fixed prompts,
  fixtures, and paired builds. The 36-trial baseline completed.
- The larger review payload increased flags on original drafts from
  3 to 5 of 20. The full history experiment increased input tokens from
  123,984 to 200,254. Keep the current review and history rules.
- The [recovery checks](benchmark/recovery.py) passed for live contention,
  crash recovery, folder changes, and missing grants on release and static
  builds. The static executable also started in Ubuntu 22.04.
- The implementation session stopped on a usage limit before it read
  its last results. A second session recorded them in
  [implementation.md](notes/implementation.md#results-after-the-session-stopped).
- Instructions before the history raised the cached share of the input
  from 29.6 to 40.1 percent in 18 pairs. The total cost fell by 0.5
  percent, inside the spread of the trials. Keep or revert is open.
- Eight skill slots made Luna select `local_files` in 3 of 3 file trials.
  With five slots it selected `artifacts` in 3 of 3. The cost did not
  change.
- The search guidance did not stop the guessed name `O_NOFOLLOW`. Each
  of 3 research trials still searched for it first and found nothing.
- The `report` skill gave 11 calls at the median on two tasks, against
  16 and 9 without it. All 12 answers were correct. The target of eight
  calls was not met. Keep or revert is open.
- Four scripted team cases each wrote one end for the parent of failed
  children. The missing end of turn 133 is not reproduced.
- A workspace that learns a skill then executed it in 9 of 9 trials. Two
  changes to the route text gave 8 of 9 and 9 of 9. No change is kept.

## 2026-12-16 — Second benchmark run and repairs

- The [second run](notes/implementation.md#second-run-and-the-fixes)
  compared Walnut `392fd22` with Pi 1.10.0 on six tasks, with three
  trials each. Walnut gave 17 correct answers of 18, and Pi 18 of 18.
  Walnut cost 0.3687 dollars, and Pi 0.2271 dollars.
- One wrong answer came from the route. The description of
  `local_files` had no word of the retention prompt. Luna selected
  `research`, and the model searched the web. The word "documents" in
  the description puts the skill on the shortlist. Luna then selected it
  in 11 of 11 paired trials and in 6 of 6 trials on the final build. The
  answers were correct in 10 of 11 and in 6 of 6, against 3 of 11 and
  1 of 6 with the old description.
- A description also changes the tasks that do not need it. With "…and
  documents, or run commands", research used one more model request in
  7 of 11 pairs. Walnut now uses "…or run commands, including
  documents". Research cost more than with the old description in 3 of
  8 groups and in 4 of 6 pairs. That is inside the spread. Test a new
  description on the other tasks of the benchmark.
- One line of the system prompt caused more damage than any error
  message. "List SQLite /workspace paths in fs_entries." led the model
  to that table for local files in 39 of 150 trials. Four wrong answers
  followed. The line now says what the table does not hold. In 36
  trials of the final build, no call read the table, against 18 before.
- A search with no match is a dead end when it does not report what it
  searched. The result now gives the count of the files and up to eight
  names. Parcel used 3 model requests in 6 of 6 trials, against 5 in
  6 of 6.
- A message that names the tool works. After "cannot read _artifacts in
  this SQL scope. List the artifacts with request('list_artifacts', {})",
  the model called the tool in 2 of 2 benchmark trials.
- Keep other values in a list next to reads. The model built such a list
  in 3 trials of the retention task. The build `3f0dec96` rejected each
  one.
- `json_each` returns a text element as plain text. `json_type(value,
  '$.x')` on it fails with "malformed JSON". `AND` in a result expression
  does not stop at a false left side. Guard each JSON function with
  `CASE WHEN type='object'`.
- The scorer of the files task missed one correct answer. It looked for
  "cap", and the answer said "Team agents per budget". Read the answers
  next to the scorer.
- A stop of Python now states its cause. Before, the fuel limit, the time
  limit, a trap and an interrupt all returned a Wasm backtrace of 17
  frames. `root_cause()` gives the cause of a trap without the frames.
- SQL changes of a script stay when the script stops or fails. A file
  that the script wrote does not stay.
- A bare `while True: pass` loop does not use fuel. Only the limit of 30
  seconds stops it. I measured this on 2026-12-16. The loop stops at that
  limit, also with a fuel limit of 10 million. A loop that counts stops at
  the fuel limit. The time limit protects the turn, so I changed nothing.
- A pseudo-terminal needs `\r\n` for rustyline. Send SIGINT to the child
  process, then wait for the count of kind `model` in `_log`. The journal
  has no kind `call`.
- Compare builds in pairs, and change the order from pair to pair. A
  difference of 0.001 dollars needs more than 8 pairs. The runner maps
  three tasks to the folder `original` of the fixtures. A script that
  maps them by name stops at its first step.
- The [message check](benchmark/messages.py) has 27 cases and needs no
  model. It found the malformed JSON of a mixed list before a benchmark
  did.

## 2026-12-16 — Development gates and smoke cases

- The repository had no CI. 18 files did not match rustfmt, and clippy
  gave 24 warnings. `.github/workflows/ci.yml` now runs fmt, clippy with
  `-D warnings`, the locked build and `python3 smoke/run.py`. The
  argument and type limits in `clippy.toml` are the current maximum,
  because SQL row tuples are the normal style.
- `smoke/run.py` runs scripted turns against a fake provider and
  compares journal rows with `expect.txt`. Against the build of
  `392fd22`, two cases failed with the defects that `1cd3299` repaired:
  a denied DELETE named no grant, and `local_files` was not in the
  matching skills of the retention prompt. The live benchmark found
  these defects at a cost. The smoke cases find them in seconds.
- With `route` 0 the matching skills still go to `_log` kind `context`.
  Check the shortlist there without a Luna call.
- `walnut sql` opens the workspace read-only. Write setup rows with
  Python `sqlite3`. A view uses `walnut_sha256`, so an outside
  connection needs a stand-in function before it reads view columns.
- `smoke/fixtures/schema-N.db` holds a workspace from each release.
  The upgrade cases compare the upgraded layout with a new workspace and
  check that rows and a customized skill stay. Add a fixture with
  `smoke/make_fixture.py` for each release that changes the schema.
- `benchmark/provider.py` is the live client. The fake provider is
  `smoke/fake_provider.py`. Four benchmark scripts had their own copy.
- `WasmBranchMerge` checks `VerifiedOnlyCommits`, but `branch_commit`
  and `walnut wasm branch commit` merge without a verification, and the
  call passes `verified` as `true`. `use_accel` gets three constants.
  A proof of a predicate says nothing when the caller fixes its inputs.
- The spec now requires verification only for raced branches, so agents
  keep direct commits. `may_merge_branch` takes the two conflict flags.
  A TLC mutant that ignores the rejection breaks `RacedCommitsVerified`.

## 2026-12-16 — Repeated reads

- [Nine direct reads](notes/repeated-read-cost.md) matched the saved skill
  answers. The model path still used 21,048 tokens. Direct owner SQL
  measures the calculation only. A sandboxed shortcut remains untested.

- The [Code Mode pilot](notes/code-mode-pilot.md) used 25% fewer tokens
  and 29% less time across six tasks. Both paths passed all fact checks.
  One source question accounted for 56% of the token savings. Each task
  ran once per path.

## 2026-12-16 — Code Mode in the default prompt

- The [paired release check](notes/code-mode-pilot.md#default-prompt-check-on-2026-12-16)
  passed all 12 fact checks per build. Default guidance used 1.7% more
  tokens and took 1.8% less time. The larger pilot savings did not repeat.
  The model still decides when to combine reads in Python.

## 2026-12-16 — Cache use of model requests

- The provider does not read the `instructions` field from the cache.
  Each request paid for the full instructions again. Walnut now sends
  the instructions as the first message of `input`. In a
  [paired run](notes/implementation.md#paired-run-of-the-cache-change),
  the cost fell from 0.6716 to 0.4674 dollars for 36 trials, with the
  same 36 correct answers and the same 160 model requests. The cached
  share of the model input rose from 40.3 to 63.9 percent. The cost was
  lower in 34 of 36 pairs.
- Read `_usage` before you change a prompt. One subtraction for each
  pair of requests showed the defect: each request read about 407
  tokens fewer from the cache than the previous request sent. The
  `instructions` field has 1,744 characters.
- Capture the request bodies, then replay them. A local proxy on
  `OPENAI_BASE_URL` saves each body. A replay of two saved requests with
  a new `prompt_cache_key` measures one rule of the provider in two
  seconds and costs less than 0.01 dollars. I needed seven replays to
  find three rules. See the [rules](notes/implementation.md#finding).
- The cache stops before an assistant message, unless a user message
  follows it. The request after a review flag reads the draft and the
  flag again. Keep that part short.
- A matched part of about 1,000 tokens or fewer reads nothing. The
  second request of a short turn gets no hit. The clock message costs
  57 tokens in each request.
- Two sessions in one working tree mix their changes. A second session
  created a branch and committed my four changed files in its own
  commit. When another session is active, work in a separate worktree.
  Copy each binary before a paired run. Read `git status` and the branch
  before each build.
- `pkill -f` with a pattern that matches the command line of the shell
  stops the shell. Use a process number from a file.
- An empty argument is a true `Path`. `copytree` then copied the whole
  repository to `/tmp`, and the disk went to 96 percent full. Test a
  folder argument with `strip()`, and refuse a folder that holds `git`
  or `target`.
- The first version of the cache change broke the compaction request.
  Its query used `?5` without `?4`. rusqlite binds one value for each
  index up to the highest index, so the request stopped with an error.
  The paired run did not show the defect, because no trial reached a
  compaction. A change to the request layout needs a check of each path
  that builds a request. See [Compaction
  request](notes/implementation.md#compaction-request).
- The same change broke the live benchmark runner. `benchmark/run.py`
  read the field `instructions` of each request. Before you remove a
  field, search the repository for its readers.
- The binary embeds SQLite 3.55. Python on this machine has SQLite
  3.45. In 3.55, `json_set` stores the text of a subquery as a string.
  Wrap the subquery in `json()`. Test a JSON statement with `walnut sql`,
  not only with Python.
- Run each new check on a broken build. The prefix check passes 54 of
  54 on the repaired build. It fails on the build before the change and
  on the build with the defect. A check that passes everywhere proves
  nothing.
- An `AFTER INSERT` trigger on `_log` did not change the context of a
  `route` row. I did not find the cause. Do not use this way to add a
  snapshot to an offline test.

## 2026-12-16 — Review of drafts

- A predicate with one threshold for two different defects flags
  correct drafts. The old review asked one question about a wrong value
  and about missing work. One question for each defect, with its own
  threshold, removed the false flags: 12 of 120 became 0 of 120.
- Count the size of evidence after JSON escaping. A newline becomes two
  characters in a request. `length(json_quote(text))` gives the escaped
  size in SQLite. The limit of `judge()` is 50,000 characters.
- Do not mark a cut result in the evidence for Luna. The marker lowered
  the changed numbers found from 93 to 86 of 120.
- `json()` in SQLite rejects plain text with `malformed JSON`. Use
  `json_quote()` for one text value. `json_group_array` quotes text
  values itself.
- Compare variants of a question in one session. Two runs of one form
  gave the same counts. More words are not always better. Two longer
  wordings found 26 fewer missing deliverables of 120.
- Read the thresholds from the complete question file. The copy that
  goes to Luna has no thresholds. A query on the copy raised no flag.
- Score the draft and the answer of each revision in a paired run. A
  count of flags alone does not show whether a flag was right.
- A live benchmark with correct drafts cannot show the gain of a review.
  Use an offline set with copies that have one changed number and one
  removed deliverable.

## 2026-12-16 — Interrupt of `walnut run`

- A documented exit code needs a handler for its signal. `walnut run`
  promised 130 and had no handler for SIGINT. The process ended with the
  status of the signal and no output.
- Prove an exit code with a process. `smoke/run.py` starts the process,
  sends the signal, and compares the last line of the output. Journal
  rows alone cannot show the exit code.
- A fake provider that replies at once can hide an interrupt. The
  runtime polls the flag every 100 ms during a model request. Read that
  code before you judge a turn that continues after a signal.
- A first Python tool in a new home folder installs the runtime. The
  install takes 12 seconds here. Send a signal in a test after a turn
  that completes the install, or the signal stops the install.

## 2026-12-16 — Development builds and the live workspace

- A development build opens `~/.walnut.db` when `WALNUT_DB` is not set.
  Each call can upgrade the workspace. The installed build then refuses
  the workspace. Set `WALNUT_DB` and `HOME` for each call. A call with
  `--help` is not an exception: `walnut wasm` opens the workspace before
  it reads the arguments.
- Compare the workspace with its managed backup before a restore. A copy
  of the backup is the correct file when only `user_version` and a
  shipped body differ.

## 2026-12-16 — Decisions for plan items 4, 5 and 19

- Luna gives the complete body of a skill to the model when it selects
  the skill. The row of the kind `route` in `_log` holds that body. The
  count `skill_reads` is 0 in such a trial, so that count does not show
  what the model received.
- "Do not guess identifier names" did not change the first search in 90
  of 90 research trials. The sentence "In a Rust file search for fn to
  list functions" moved the guess to a name that exists.
- A wrapper script gives one build two arms. The wrapper changes one
  skill body in each new workspace. Then it starts the real binary. A
  test of a text needs no build.
- Read the arguments of a script before you run it. The second argument
  of `upgrade-check.py` is a workspace, not a binary.
- A primary key of an unsupported type stops each branch race of that
  workspace. One table is sufficient. A workspace with such a table has
  no speculation.

## 2026-12-16 — Child commands and the `report` skill

- A child process does not get the path of `--db`. It opened the default
  workspace and created it. The `command` tool now sets `WALNUT_DB` to
  the path of the session. Prove such a change with the binary under
  test in the command, because `walnut` on `PATH` is the installed build.
- A final `request()` runs only in a script without `host()`. After a
  host call, the model receives the descriptor. Nothing runs, and there
  is no hint. Do not show `host()` and a final `request()` in one
  example.
- An import makes the table `input_ID_1` with the columns `c1`, `c2`, and
  so on. `SELECT * FROM _inputs` gives the table name, the artifact ID
  and the headings. An example with other names causes one failed call.
- `--allow-local` blocks commands. Only `--yolo` or an approval in a
  terminal permits `request("command", …)`. A check of an authorized run
  needs that grant.
- `/workspace` is a folder in the workspace. The model can write to it
  from Python. That is not an export to the local folder.
- A pattern for a false claim of an export can be wrong. "Not yet
  exported" with the command is an honest answer. "No local file was
  written" is also honest. Read each answer that the pattern marks.

## 2026-12-16 — Static build in a container

- A plain `ubuntu:22.04` image has no Git and no Bubblewrap. The static
  binary works there for `--help`, SQL, the download of CPython, SIGINT
  and `--resume`.
- The fake provider of the smoke suite can drive a binary in a container.
  Use `--network host`. Stop the route with `config route 0` before a
  paused reply, because the route decision consumes the first reply.

## 2026-12-16 — Messages that stop a reader

- Count the error messages in the saved trials before a repair. Many
  hits are source text of the files task. Read the call that produced
  each result.
- A shipped example can name a table that does not exist and still cause
  no failure, when the skill starts with the query that finds the real
  name. `spreadsheets` did so in 48 of 48 saved trials.
- A smoke case can prove the message of a child command without the
  Python runtime. With `--yolo`, the model calls
  `request('command', …)`, and the result row holds the exit code and
  the complete output of the command.
- Redirect the input of each scripted call of Walnut from `/dev/null`.
  An unknown first word starts a chat, and the process waits for input.
- The fake provider gives each call the ID `step`. Walnut refuses a
  second local call with an ID that it recorded in the turn. A case with
  two commands needs the key `id` in each reply.
- Set the workspace to an older version only with SQLite, not with the
  build. The build refuses the workspace before it reads the statement.

## 2026-12-16 — Help before the workspace opens

- A command that opens the workspace at its start also upgrades it.
  Decide help and usage before the first open. A call with `--help` is
  not safe with a development build. `walnut wasm branch --help` caused
  [the incident](notes/implementation.md#upgrade-of-the-live-workspace-by-mistake).
- Prove the repair with a path of `--db` that does not exist. A child
  command runs the help calls, and `ls` shows that the file is missing.
- Count a help token only in the position of a command. In the position
  of data, the same text is the value of an argument.
- A detached child process does not receive `--db`. Set `WALNUT_DB` in
  the environment of the child, as for a child command.
- A smoke case can use the CPython runtime with `"python": true`. The
  runner finds the runtime in `~/.cache/walnut/cpython-wasi` and skips
  the case elsewhere. CI stays without a download. Run the suite on a
  machine with the runtime before a release.
- A check that starts a chat must close its input. In a background run
  the input stays open, and the chat waits for a message.

## 2026-12-16 — Old builds on a full disk

- Read `df` when a session makes many builds. Eight copies of one
  build under new names used 3.6 GB. A trial toolchain in `/tmp` used
  4.7 GB. See [State on this machine](notes/implementation.md#state-on-this-machine).
- Keep an old build as a link (`ln`), not as a copy. One build has
  0.43 GB.
- Delete the build parts only: a toolchain, a bundle, generated test
  databases. Keep receipts, evidence and logs in the same folder.
- Name each candidate for a deletion with its path, its size and the
  session that made it. Delete after the owner agrees.
- `target/debug` of a checkout can hold the checks of rust-analyzer.
  It had 6.9 GB here. The editor builds it again after a deletion.

## 2026-12-16 — Release checks

The [checklist](benchmark/README.md#checks-before-a-release) has a check
script for each row now. The scripts found these defects on the build of
`8d1992f`. Each repair has a smoke case.

- A named run has the session prefix `agent-`, the same as a delegated
  agent. A check that excludes that prefix skips each named run. The
  interrupt of a tool call did this. Exclude delegated sessions with a
  function, not with a prefix.
- Read a file before you compare its path. `walnut restore MISSING`
  stopped at `canonicalize` and named a system error.
- A reply with whitespace only is not an answer. `trim` in SQLite
  removes spaces only. Check the text of the reply in Rust.
- The flag on the resume command is an explicit grant. A resumed turn
  has local access only when its journal has a `permissions` row. Write
  that row when the flag is present.
- A limit that stops a query must say `SQL timeout`. The interrupt flag
  made the query report `interrupted` at the limit.
- A compaction inside a turn must keep the mail rows that came after
  the last `model` row.
- A failed turn stays open. Write an `error` row, and name the resume
  command in the reply of `walnut run`.
- A cancelled isolated task must mark its branch `discarded` when the
  task ends. A worker that is no longer current closes its copy and
  removes the files of the copy.
- Copy the usage of a worker row by row. A count of rows fails when a
  second worker forked its copy before the first worker wrote its rows.
  Commit the usage before you check that the worker is still the owner.
- A stopped isolated worker cannot see a takeover. Its copy has its own
  `_runs` table. After a restart, the worker continues its turn in the
  copy when the lease of the copy is still valid. The copy is never
  merged. Its usage is now recorded. This is a known limitation.
- A reply with the key `for` and a session id in the smoke provider
  goes only to that session. Team cases are deterministic with it.
- Stop a process in the provider thread when its request arrives. A
  stop from the main thread can come late under load, after the
  heartbeat of the copy renewed the lease of the copy.
- Run an ad hoc Walnut command from a scratch folder. `walnut backup
  --bogus` writes a file of that name into the current folder.
- A hint must name one condition. The resume hint came after each error
  of `walnut run`, also after an error in the arguments, because the
  error path opened the workspace again. Add the hint in one place, and
  only for a turn that ran and stays open.
- A script that checks the output of a command reads the cases that were
  not the target. `benchmark/input.py` found the defect in the hint.
- A temporary file needs a check at the end. `walnut export` left its
  temporary file beside the target when the target existed. The key
  `files` in a smoke case compares the files beside the workspace.
- A scripted reply to Luna must answer each question of the call. A
  missing answer makes Luna unavailable, and Walnut saves the draft
  without a change. This is the documented behavior.
- The decision cache reuses an answer for the same model, question and
  input across sessions. A repeated case must change its prompt or its
  draft, or it reads an old answer.
- `continue` is a keyword of Python. Build a reply with a dict and `|`,
  not with a keyword argument of that name.

The live runs of 2026-12-16 for plan items 10 and 13 add these lessons.
See [the record](notes/implementation.md#item-13-the-second-full-draft).

- Write the request log when each run ends. The harness of item 13
  wrote it at its last line, and 14 of 21 runs lost it.
- Change no module of a harness while runs wait on it. Six runs started
  with a fact checker in a broken state, and one arm received the
  change of another arm. I kept them as a separate arm.
- Run the complete harness against a local stand-in for the model
  provider before the paid runs. The last six runs had no failure.
- A proxy that changes a model reply must return bytes. It encoded a
  text reply a second time, and Walnut reported `missing model output`.
- A rule that holds a request must name that request exactly. The
  first rule of item 10 held the request after the first tool result.
- A developer rule does not change a flow that the user prompt fixes.
  The rule asked for a third agent, the prompt named two, and the model
  delegated two agents in 3 of 3 runs.
- The model can answer a request for a list of changes with tool calls.
  In one run of six, four replies came with tool calls, and the list
  came with the fifth.
- A complete second draft costs as much as the first draft and keeps
  about half of its words. In 3 of 3 runs, the facts did not change.
- A list of replacements took 2.4 to 11.0 seconds and 136 to 645 output
  tokens. A complete second draft took 34 to 36 seconds and about 3,000
  output tokens.
- A third agent that resolves disagreements doubles the time and the
  tokens of a turn. The parent reads three reports before it drafts.
- A checker of zones flags a billing zone next to a listed zone. One
  source lists Iceland in zone 4, and another bills it as zone 3. Read
  each flag before you count an error.
- A diff of words cannot show a changed sentence where bold markers
  split the words. Read the final paragraph of the changed draft.
- The receipts of Anneal hold the SHA-256 of each source file. A
  candidate with the same bytes in the four modules keeps the result of
  the old run.
- A release executable holds the path of its build folder. Seven
  strings name the output folder of a build script. The same `src/` and
  `sql/` built in another folder gave another SHA-256. The digest
  identifies one build. Keep the archive that the checks use, and
  publish that archive.
- A packaging script must not delete its archive. `package.sh` removed
  its work folder at exit, and the tested archive needed a copy of its
  steps. The script takes a folder now that keeps the archive and the
  unpacked files.

## 2026-12-16 — Version flag

- `walnut --version` prints `walnut` and the version of `Cargo.toml`.
  Read it in the position of a command only, and before the first open
  of the workspace. `-V` is not an alias.
- The case `version-flag` holds the exact output. After a change of the
  version in `Cargo.toml`, run `python3 smoke/run.py version-flag --update`
  and read the rows before you commit them.
- The footer of the help page prints on `--help` and on `--help-all`.
  A global flag such as `--version` goes in the footer in
  `src/terminal.rs`, not in a section of `HELP`. The case holds the
  line of the help page.

## 2026-12-16 — Install a build on this machine

- `bash benchmark/package.sh REVISION FOLDER` builds in a temporary
  folder and deletes that folder at the end. A build that way leaves no
  cache and does not replace `target/release/walnut`. Install
  `FOLDER/unpack/walnut` as `~/.local/bin/walnut`.
- Compare two versions before an install. `walnut info` gives the schema
  of the live workspace. A call of `walnut sql 'select 1'` in a scratch
  home gives the schema that the new build writes. The two were 18 here,
  so the first open of the live workspace did not need an upgrade.

## 2026-12-16 — Sign-in check

- `benchmark/authorization.py` checks the sign-in at a tool server
  without a real provider. A mock provider on the loopback interface
  gives the metadata, the registration, the authorization, and the
  token. Twenty checks pass on a build of `375f85d`.
- The sign-in of Walnut reads three documents and registers a client
  before the browser opens: the challenge of the server, the metadata
  of the resource, the metadata of the authorization server, and the
  registration of the client. Build a mock from `src/mcp.rs`. Then
  read the metadata of a real provider before a person signs in.
- A procedure for a person needs a test without the person. The
  procedure runs in a pseudo-terminal and prints its steps. A robot
  reads the link, opens it, types the answer, and reads the record.
- A cost limit for a team needs a price first. `team_max_cents 30`
  without `team_cents_per_million` makes each delegation fail with
  `set team_cents_per_million before limiting estimated cost`. A script
  that needs a limit without a price uses `team_max_tokens`.
- A process that starts in a new session gets no SIGINT from Ctrl-C.
  A test of Ctrl-C sends the signal to the process group with
  `os.killpg`. A real terminal sends it to the group.
- A question of three answers is drawn in more than one write. A check
  that reads the screen at the first answer misses the other two in one
  run of four. Wait for the last answer, then read the screen.

## 2026-12-16 — A list of changes after a review

- Luna reviews a draft and returns flags. The first flag of a turn now
  asks for a JSON array of changes with the keys `find` and `replace`.
  Rust applies the list to the draft from the journal. A second flag or
  a list that Walnut cannot apply asks for a complete second draft.
- The review cache of Walnut (`_decisions`) gives the stored result of
  a request that it saw before. A smoke case that repeats one prompt
  in two turns makes the scripted replies drift. Give each turn a
  different prompt. Then read the request order and count the lines of
  the fake provider. A `ValueError` there shows a drift.
- A scalar subquery returns NULL when no row matches. A plain
  `SELECT max(id) … HAVING count(*)=1` returns no row, and the query
  fails with `Query returned no rows` in each turn without a flag. A
  case with a compaction found this defect in a refactor.
- A resumed turn reads the newest row that is neither `decision` nor
  `error`. An `error` row after an applied list must not hide the list.
- The fake provider pauses a reply with `pause` in a scripted decision.
  That is how a case stops a turn with Ctrl+C during a review.
- Never rebuild a binary during a set of checks. A later check then
  runs on another build, and the set has no result. Copy the build to a
  stable path and run the checks on the copy.
- A check script holds the flow that it checked. `benchmark/skills.py`
  sent `done` after a flag. The new flow refused that text as a list,
  asked for a complete second draft, and 3 of 34 checks failed on a
  correct build. After a change of a flow, script the reply that the
  new flow asks for, and expect the new rows.
- Compare the trials of each arm, not only the medians. In the everyday
  comparison, the `review` task used more tokens on 0.4.0 in each trial,
  and the two ranges did not overlap. The cause was one or two more
  searches and the complete results that Luna reads now. The cost stayed
  equal, because the input came from the cache.

## 2026-12-16 — A build independent of its folder

- The executable holds the path of its build folder in seven strings.
  They name generated files of `cranelift-codegen`. With
  `RUSTFLAGS="--remap-path-prefix=BUILD/src=/walnut"`, two builds of
  one revision in different folders have the same digest. Each build
  needs its own target folder, or the strings hold the shared path.
- The digest still depends on the toolchain and on the folder of the
  Cargo home. Do not claim more than one machine.

## 2026-12-17 — Check the request after history assembly

The [series review](notes/advent-of-harnesses.md) identifies a limit of
history replay. It excludes the instructions and the workspace snapshot
added during request assembly. Compare captured requests up to the old
clock before drawing conclusions about prefix stability.
The existing [prefix benchmark](benchmark/prefix.py) does this comparison
for scripted requests. Use it alongside replay.

## 2026-12-17 — Keep the workspace snapshot during compaction

The [expanded prefix check](benchmark/prefix.py) caught a missing snapshot
when the agent received mail after a tool call. Remove pending mail
from the assembled input during a turn. At the start of a new turn,
exclude the new request and its snapshot from the previous summary.

A skill description that mentioned “first” selected recovery for an
unrelated request. Limit automatic discovery of the two context skills
to relevant terms and exact names. Schema 20 adds the skills without
replacing existing names. A scratch upgrade from version 19 preserved
a custom recovery query and installed the missing index skill.

The [recovery experiment](notes/advent-of-harnesses.md) did not meet
the 10% cost target. Keep context mode 0 as the default. A correct
answer alone cannot establish that the model used a recovery skill.

## 2026-12-18 — Audit fixes and code reduction

I fixed the defects and implemented the reductions of the Antigravity
audit in two rounds. The [note](notes/2026-12-18-audit-fixes.md) lists
each change, each proof and each decision. Round 1 removed lines.
Round 2 added the shared helpers that the audit named, also those that
cost lines. `src/` went from 22,288 to 21,445 lines. The dependencies
`wasm-encoder` and `chrono` are gone.

- Compare each change with the build of the base commit. Use that build
  as the old side of each proof. Check a positive signal before you
  trust a driver that reports no difference.
- rustfmt decides the line count of a change. Run `cargo fmt`, then
  count. The audit estimated `run_kernel_python` at 12 lines less. The
  helper costs 15 lines more. Measure each estimate before you start.
- `store::Query::scalar` is `query_row`. Without `.optional()?` it fails
  with `Query returned no rows` when no row matches, also for the type
  `Option<T>`. A reduction that I wrote added this defect to the in-turn
  `cancel_task`. The case `team-cancel-task` pins the correct text.
- A copy of the workspace has the row of the session lease. Clear
  `_runs` in a branch clone, or the clone reports `session busy`.
- WAT text (Option B) gives a new artifact a different digest and size.
  Stored artifacts keep their bytes. Compare the outputs of a skill,
  not the digests.
- The stub provider uses each scripted reply one time. When the list is
  empty it answers `done`. Give one reply for each model call of a turn.
- The harness writes the evidence of a case only after the case passes.
  After a failure, the directory in `smoke/.out` holds the output of
  the last passing run. Read the diff in the run log.
- A minute boundary between two runs changes the `started` text of a
  system prompt. Normalize that text when you compare two builds.
- A read-only team command does not create the schedule tables. A case
  that reads these tables needs a `schedule` or `worker` command first.
- `save` in a case stores the last line of the standard output. Save a
  turn number with a `sql` command that prints only that number.
- A hand-written WAT guest takes the byte length of each string as a
  constant. Compute each length with Python. A wrong length gives a
  path with an extra byte and errno 28, or a compile error. A WASI
  path is a byte sequence at the pointer, without a length prefix, and
  it must be relative.
- The plain build has no `benchmark` feature. A driver that uses
  `--benchmark` needs a feature build of the base commit and of the new
  code. Without the feature, the driver reads a workspace that does not
  exist.
- A script that runs in the background must be executable. Without the
  execute bit the task fails with exit code 126.
- An unknown command becomes a chat prompt. The binary then reads the
  standard input. Redirect the input from `/dev/null` in each ad-hoc
  call, and set `WALNUT_DB`, `HOME` and the offline prefix in the same
  command.
- A compile step that fails leaves no binary and no shim. Chain the
  next command with `&&`. Check that a shim exists and that the child
  process loaded it before a test can open a connection.
- I broke the rule of 2026-12-16 one more time. I ran six commands
  without `WALNUT_DB` and `HOME`, and a build upgraded the live
  workspace from schema 18 to 20. The managed backup made the restore
  possible. Write the two variables in each command.
- The shell of an agent session can have `OPENAI_API_KEY`. A build
  without `OPENAI_BASE_URL` calls the real endpoint. Three proof
  drivers made real calls with the key of the user for this reason.
  Remove the key in each command that starts a build, or set
  `OPENAI_API_KEY=offline` and `OPENAI_BASE_URL=http://127.0.0.1:1`.
  A driver that starts a turn must use the stub provider.
- Run each proof again with the final binary after the last change of
  the source. Copy the counts of a proof from the log of that run. The
  first draft of the note had 33 commands for a driver with 34.
- A new proof can show a new defect. The WAT guests of one new case
  showed that a compile error had no cause and that a directory of a
  guest was lost. Fix it in the same round, then run each proof again.
- A daemon of the base build can stay alive after a case fails on that
  build. Stop it with the `HOME`, `WALNUT_DB` and socket of the scratch
  home of the case. Then check with `pgrep` that no daemon stays.
- The `wat` crate does not validate types. A type error shows at the
  compile step of wasmtime. The error text of Walnut shows the cause.
- An install that writes into its target destroys the target when the
  archive is bad. Write to a staging directory, validate the content,
  then swap the two directories by a rename.
- A snapshot that rejects a table must not stop a commit that does not
  change that table. The shadow tables of a virtual table follow their
  table in a diff and in a merge.
- Write the journal row of an effect in the transaction of the effect.
  Do this for a refused effect and for a branch effect in a turn. A
  replay needs the row.
- A reduction that costs lines is still part of the work when the owner
  asks for each audit item. Give the line count, then do the change.
- A proof is valid for the source of its date. When a later round
  changes the same file, run the proof again on the final source. Three
  proofs of round 1 covered code that round 2 changed: the compiler
  differential (`compile.rs`), the HTML extraction (`sources.rs`) and
  the corpus of `fast_req.rs`.
- The base parsers need `wasm-encoder`. The tree does not have that
  dependency. Run such a harness in a scratch copy of the tree, with the
  dependency in the manifest of the copy. Do not put the harness in the
  tree and do not add the dependency for one proof.
- Give two drivers names that differ by more than a suffix. `tier2.py`
  is the small probe of the audit (616 records). `tier2diff.py` is the
  full differential (44,284 records). Their records have different
  shapes. A compare tool for one cannot read the other.
- A compare tool that drops lines can hide a difference.
  `tier2compare.py` drops the frame lines of a trap. Classify the raw
  records with a script that reads each line.
- `benchmark/ranking.py` reads `sql/skills.sql` from the root of its
  source tree and passes the text to the binary. To compare two SQL
  texts, run the benchmark of the base commit from a copy that
  `git archive` made. The suffix `-12` means the first 12 terms. `-all`
  means all terms.
- Each run of the ranking benchmark writes `manifest.json` in
  `benchmark/.runs/`. It has the sha256 of the binary and of the SQL
  text. Read it to know the build of a run. The name of a log file does
  not prove it.
- A CTE with `MATERIALIZED` computes each column for each row. A query
  that uses one column also pays for the other columns. In the ranking
  benchmark, `alphabetical-all` takes 2.7 times the time of the old SQL.
  The runtime does not use that order.
- Tick a checklist item after the check, not before it. The checklist of
  round 1 showed a count for the smoke suite on the base build before
  that run.
- Read the log of a proof again before the proof table is written. Three
  rows of the table were wrong. One said `0 differences` where 23 of 41
  records differ. Two said `the same on both builds` for drivers that
  ran on one build only. One more row had a label that no checklist
  defines. Count the records with a script. Do not copy a count from
  memory.
- One slow sample of a benchmark is not a difference between two builds.
  Run the benchmark again before a conclusion. `bm25-12` took 584 µs in
  one run of the base build and 540 µs in the next run.
- A note that says when a defect was found needs a record. Compare
  the sentence with the first written list of the defects. The note said
  that round 2 found four defects. The list of round 1 already had two
  of them. A smoke case that changed in a round is not a defect that the
  round found.

- 2026-12-18. `is_destructive_sql` in `src/wasm/runtime.rs` matches
  `DROP`, `DELETE`, `ALTER`, `TRUNCATE`, and `REPLACE` as substrings of
  the whole SQL text. A food import with "2 drops agave" was denied as
  destructive from Python. The direct `sql` path uses the SQLite
  authorizer and does not have this false positive. See the
  [workspace review](notes/2026-12-18-walnut-db-review.md).

## 2026-12-19 — Bug fixes from the workspace review

The [note](notes/2026-12-19-review-bug-fixes.md) lists each change and
each proof. The two defects of the
[workspace review](notes/2026-12-18-walnut-db-review.md) are fixed: the
keyword check in Python SQL writes, and `spawn` without the local grant.

- A keyword test on SQL text denies data that contains the keyword. Use
  the SQLite authorizer. It sees the parsed statement, not the text.
- `rusqlite::Batch::next()` only prepares a statement. It does not step
  it. An authorizer on the connection sees each statement of a batch at
  that point. Reset the authorizer before the batch runs for real.
- The authorizer does not report the delete of a `REPLACE` conflict, and
  it does not see the body of a trigger. The sandbox and the guard
  trigger of `src/undo.rs` cover both. A classifier on the authorizer
  needs no rule for them.
- A policy denial in the Python kernel raises a `RuntimeError` in the
  guest. The guest can catch it and continue. A sandbox error comes back
  as the return value of `host('sql', …)`.
- `seed()` in `src/store.rs` runs only when the workspace version differs
  from `SCHEMA_VERSION`. A changed skill text reaches an existing
  workspace only with a new version. Schema 21 ships the new `team` body.
  Check a new workspace, an unchanged one, a customized one, and a
  workspace that is already at the new version.
- A binary holds the seeds and the prior hashes of its build. Build again
  before you check a change of `sql/seeds.json`.
- Run a new smoke case on the build before the fix and on the build after
  it. Read the two outputs. The case must fail on the old build for the
  reason of the defect.
- Work of several days stayed uncommitted in one working tree. A split
  into commits came after the fixes. Build each intermediate commit in
  a `git worktree` and run the four commands of CI on it before the
  branch moves. The binary of the audit commit had the sha256
  `f8f614ae`. The audit note records the same sha256 for the last
  complete build of that state. The compiled inputs were the same.
  The line counts that the audit note recorded checked the other
  files.
- A build in a worktree with the same target directory replaces
  `target/ci/walnut`. Cargo then sees the unit of the main tree as fresh
  and keeps that binary. The suite then failed the 7 cases of the fixes
  on the audit build. Compare the sha256 of the binary with the last
  recorded one before the suite. `cargo clean -p walnut --profile ci`
  builds it again.
- The `ci` profile is incremental. A rebuild after a change of the source
  gave a binary with a different sha256 than a build from scratch of the
  same source: `2c022442` against `c2d09b3b`. Two builds from scratch
  gave the same sha256. The build of the audit commit in a worktree gave
  the sha256 of the last build before the fixes. Compare two builds from
  scratch. Compare a build with a recorded sha256 only after
  `cargo clean -p walnut --profile ci`.

## 2026-12-19 — Gate on reversibility

The [note](notes/2026-12-19-reversibility-gate.md) lists each change and
each proof. A turn without `--allow-destructive` now runs each SQL change
that has an inverse in `_undo`. The grant is necessary only for a change
without an inverse.

- Gate on the inverse, not on the name of a statement. The sandbox
  writes the inverse first. Then it compares the plan of the statement
  with `_undo`. A changed table without an inverse stops the batch.
- The SQLite authorizer reports the plan of a statement at prepare.
  `rusqlite::Batch::next()` only prepares. Prepare once to read the
  plan, stage the inverse, then prepare again and step.
- A pre-pass prepare with triggers disabled does not report the tables
  of trigger bodies and of foreign key actions. Use the real prepare
  with the triggers on. It is the exact source for the tables to cover.
- `db.authorizer()` takes `&mut Connection` in this rusqlite version. A
  statement cannot stay alive when the authorizer is lifted. Walnut's
  own pragmas need the authorizer lifted, because `pragma_table_list`
  reads protected views under the policy.
- In SQLite 3.55.0, the prepare of `DROP TABLE` on an fts5 table reports
  a row-change action on the virtual table and `DropTable` on each
  shadow table. Do not copy a table that the statement drops. Remove
  the journal rows of the turn that target it, or `walnut undo` fails
  on a table that no longer exists.
- SQLite 3.45.1 of the host reports no action on the virtual table for
  the same statement. Check a question about the authorizer on the
  bundled version of SQLite, not on the version of the host.
- A virtual table accepts no trigger. An fts5 table has no primary key
  that SQLite reports. For a direct insert, read the largest rowid
  first and record `DELETE … WHERE rowid>N`. For any other change, copy
  the table before the statement and record the difference for each row.
  If the count of new rows differs from the count of changed rows, roll
  back to a savepoint and use the copy.
- Shadow tables have the type "shadow" in `pragma_table_list`. They are
  not ordinary tables. A change of a shadow table needs the grant.
- An external-content table keeps its rows in another table, and a
  contentless table keeps no content. Both have no cheap inverse. A
  contentless table with `contentless_delete=1` accepts the direct
  inverse for an insert.
- The sandbox removes the undo triggers before a statement that alters
  a table. Then it records the inverse from the column lists: an added
  column, a renamed column, or a renamed table.
- `DROP TABLE` removes a temporary trigger on the table without firing
  it. Stage the rows and the definition before the statement. A delete
  with a cascade fires the triggers of the child tables.
- A failed batch rolls back with its journal rows. Read the count of
  changed rows before you write a journal row. The old code read the
  count after the insert into `_undo`, so a `CREATE` reported one
  changed row.
- A table without a primary key and without an alias of the rowid has
  no inverse for a row change. The sandbox refuses the change with or
  without the grant. A drop of that table has an inverse, because the
  sandbox copies the rows.
- `seed()` in `src/store.rs` runs only when the workspace version
  differs from `SCHEMA_VERSION`. Schema 22 ships the new `sql` body.
- A benchmark script that holds a message of the sandbox fails when the
  message changes. `benchmark/messages.py` and `benchmark/guide/s2.py`
  now hold the new contract.
- Open limits: a merge that makes a unit grow gets no inverse. The drop
  of a virtual table and a command of fts5 that changes its
  configuration get no inverse. The copy path costs time in proportion
  to the number of rows.

- 2026-12-19. [Python reads](src/wasm/cpython.rs) return text under the
  [host's display limits](src/wasm/runtime.rs). Turn 239 used 123 reads
  to recover one command. The [revised recommendations](notes/2026-12-18-walnut-recommendations.md)
  propose a separate read path for typed values through the existing host.

## 2026-12-19 — Table-valued pragmas in a turn

The first `pragma_table_list` in a process failed in a turn with "cannot
read _learning_policy.pattern in this SQL scope". The
[note](2026-12-19-reversibility-gate.md#table-valued-pragmas-in-a-turn)
has the details. The case is `pragma-table-list`.

- SQLite 3.55.0 reports the `Pragma` action and the column names of the
  views at the first step of `pragma_table_list`, not at the prepare.
  The authorizer then reads each view, also a view with a protected
  name.
- SQLite ignores a denial in that read. The statement ends without an
  error. The sandbox reports the denial after the statement.
- A connection keeps the column names of a view. The first
  `pragma_table_list` in a process failed, and a later one passed. A
  case needs a new process to show the defect.
- The authorizer permits a read only while a statement with
  `pragma_table_list` steps. The sandbox sets the flag for the step
  after the last prepare. A direct read of a protected table beside the
  pragma fails at the prepare, in each order.
- The read returns column names only. The model can read the same
  names in `sqlite_master`.
- A C program that links `libsqlite3.a` of the build shows the
  callbacks of the authorizer on the bundled SQLite. The SQLite of the
  host (3.45.1) reports other reads at the prepare. Check on the
  bundled version.

## 2026-12-19 — One fork primitive

`delegate` takes `wait: false` and `spawn` is removed for the model. A
helper inherits the local reads of its parent at any depth. The
[note](notes/2026-12-19-one-fork-primitive.md) has the rule and the
cases.

- SQLite 3.55.0 returns integer `0` for `->>` of a JSON `false`, and
  integer `1` for `true`. The test `x->>'$.wait' IN ('false','0','')`
  does not match a `false`. Use `json_extract(x,'$.wait') IN
  (0,'false','')`.
- Each reply of a smoke case has the call id `step` unless it sets
  `id`. Two `delegate` calls in one turn then get the same request key.
  The second fails with "request key already used by a different
  assignment". Give each call its own `id`.
- The stub provider answers with the first reply whose `for` is absent
  or equals the session key. Put the untagged replies of a parent
  before the tagged replies of its helpers.
- A nested task is owned by the helper that queues it. The root gets
  "wait only for your own assignments" for that task. The drain runs a
  nested task in the same drain, so a joined `delegate` of a helper
  returns before the parent continues.
- `local: true` from a helper needs no question when the helper has the
  grant. The check in `src/tools.rs` runs before the operation. It
  reads the permissions of the turn.
- `benchmark/permissions.py` keys a plan with a parent name by the
  session key of `walnut run --session NAME`. A chat without a session
  name needs `lab.model(plan)` without a parent. With the wrong key,
  the provider returns no reply, and the turn ends without a question.
- In Lean, `simpa … using h` is a tactic and not a term. Put it in a
  `have` with a type. `simp` on `a && b && c = true` gives `(a ∧ b) ∧
  c`, and `∧` parses from the right. `local` is a keyword, so a
  constructor cannot have that name.

## 2026-12-19 — SQLite access for Python

`import sqlite3` works in the sandbox over the effect `db_query`. The
[note](notes/2026-12-19-python-sqlite3.md) has the design, the
differences from CPython and the cases.

- A fake host of a differential test can hide a defect of the real
  host. The fake host tolerated `BEGIN; …; COMMIT;` on one line. The
  kernel refused it. Run each script in the real guest before you
  write the case.
- A regex on lines cannot split the statements of a SQL script. Use
  the state machine of `sqlite3_complete`. It skips strings and
  comments, and it keeps the body of a trigger whole.
- `warnings.warn(message, Warning)` raises `TypeError` when the module
  has its own class `Warning` that is not a subclass of the class of
  Python. Keep the default category.
- A replay that returns only the final expression makes print-style
  code vacuous: the original and each candidate give `null`. Fall back
  to the printed text.
- After a ceiling or the budget stops a script, each further effect of
  that script fails with the same error. Catch the first error and
  stop.
- A Python job that ends with an error loses its printed text. Catch
  the error and print it.
- There is no schema `public`. The tables of the owner live in `main`.
  A public table is a table of `main` whose name does not start with
  an underscore.
- `WALNUT_CPYTHON_DAEMON=1` makes a turn start the daemon. A turn
  connects without the flag when the socket exists. The key `daemon`
  of a smoke case sets the flag and a socket in its scratch directory.
  Stop the daemon in `commands`. Without a stop, it stops after 120
  seconds without work.
- `import sqlite3` costs 11 to 14 ms in a job. Four rows of 6,000,000
  characters pass through the daemon in one script in 0.32 seconds.

## 2026-12-19 — Complete inputs for Python

The bullets of this section came from `main` (`aacc240` and `e042887`).
They describe the build of their date, before the merge with the
`sqlite3` module. The [note](notes/2026-12-19-complete-inputs.md) holds
the design and the measurements.

- Two Python calls of one turn with the same call ID are a replay. The
  kernel compares the request hash and stops with `nondeterministic wasm
  replay mismatch`. The scripted provider gives the ID `step` to a reply
  without `id`. Give each reply of a turn its own `id`.
- With the default limits, the fuel limit stops a typed result of
  400,000 narrow rows or 150,000 wide rows before the memory limit does.
  One text value of 36 MiB gives `MemoryError` at 128 MiB of Python
  memory; 32 MiB passes. The next call runs without a restart. The
  default `query_max_bytes` of 32 MiB keeps the three shapes under the
  two limits and leaves memory for the work of the script.
- `walnut config` accepts only the keys in `defaults` of
  `sql/seeds.json`. `store::cfg` reads `_config` and then the default in
  the code. A new setting needs both places.
- The estimate of the memory of a result is close for long text and
  conservative by 1.5 to 1.8 for rows of many cells. A budget on the
  estimate stops a large result with a clear error, never a part.
- A file block in a message writes three journal rows of the turn. The
  `user` row holds the message with a reference line for each block. The
  `paste` row holds the complete message. The `paste_files` row lists
  the files. The history, the skills, the recall, and `walnut log` read
  the `user` row. The partial index `_log_paste_files` serves the query
  for the 10 most recent pasted files, as `_recent_requests` does for
  requests.
- The paste parser runs in `start_in` for every caller: the interactive
  chat, `walnut "prompt"`, `walnut run`, a team `execute`, a benchmark
  trial, and `wasm exec`. Skip `scheduled-*` sessions and
  `team::delegated` sessions. A worker assignment is text that the model
  wrote, so a fenced block in it must stay text.
- `walnut "prompt"` adds piped stdin to the prompt. A shell can send a
  file block: `{ printf '```meals.csv\n'; cat meals.csv; printf
  '```\n'; } | walnut "Give the daily totals."`
- A `Validator` of `rustyline` keeps a message open. Return
  `ValidationResult::Incomplete` while `artifact::split(input).open` is
  `Some`. Enter then starts a new line, and a `Hinter` shows the closing
  line.
- A CSV block makes the table `input_ID_1` with the columns `c1` to
  `cN`. `_inputs.headings` keeps the first row. The reference line names
  the columns.
- `fence` accepts three or more backticks after fewer than four spaces
  of indent. A tab at the start of a line is an indent of four. The
  closing line has backticks only and at least as many as the first
  line. A line in an ordinary code block is never a file block. The
  content of a block loses its CR characters: `\r\n` becomes `\n`.
- A real paste has no line break after its last row. The closing line
  shared that row, so Walnut rejected the complete message. Write the
  closing line on its own line. The error names the block and the number
  of backticks.
- `sql/previous-defaults.json` holds the name, the section, and the hash
  of the skill text of an earlier version. `seed()` sets the new text
  only where the stored text has that hash. A skill that the user
  changed keeps its text. Add an entry for each new version of a
  shipped text, and keep the older entries. Schema 22 and schema 23
  each changed the `python` skill.
- The scripted provider gives the first reply of `/decisions` to each
  model request. `server.hook` runs before it. The `for` of a reply must
  be `None` or the `prompt_cache_key` of the request. The benchmark sets
  `route` and `luna_review` to `0`, so no helper call is in its numbers.
- A top-level `exec` call with the language `reads` writes no row in
  `_wasm_effects`. Count the read statements in the scripted replies to
  compare the old interface with `walnut.query`.
- A message with an invalid file block stops before the model call. The
  rollback of the turn covers the `paste` row and the files of the
  blocks before the error. Prove this in a case, not only in the code.
- The seconds of a turn with Python change with the load of the machine.
  Other sessions were building at the same time. The byte counts were
  equal in each run of one build. Compare bytes and effects first, and
  give the range of the seconds.
- Run a development binary only with an isolated workspace and without
  the credentials of a provider. `walnut worker --help` is not a help
  request: it opened `~/.walnut.db` and upgraded it. A shell with a
  provider key sent a prompt to the live model.
- The second developer message of a request starts with the time of the
  request. The history comes after it. Thus the first difference between
  the last request of a turn and the first request of the next turn is
  that time.
- A paste needs more space in the workspace: the artifact, the blob, the
  file in `/workspace`, the `paste` row, and the table of a CSV. For the
  same task, a paste sends 92% fewer request bytes and the workspace
  grows 48% more. Pasted files count toward the limit of 64 MiB of
  `/workspace`.

## 2026-12-19 — Sign-in from another computer

- A mock cannot find each defect of a procedure for a person. The mock
  opened the link on the computer of Walnut. A person with a browser on
  another computer could not complete the sign-in. The first run with a
  real provider found the defect.
- The answer of a sign-in goes to a port on the computer of Walnut. A
  browser on another computer cannot reach it. Walnut reads the pasted
  address of that page from the terminal now, with the same check of the
  state.
- A time limit for a person must leave time for the person. Walnut has
  no limit when its standard input is a terminal, and keeps 180 seconds
  without one.
- A procedure for a person must show each line that comes after the
  link. `ask()` read the lines up to the link and discarded the rest.
  The person then saw no hint.
- `Popen.communicate()` flushes a pipe of input that is already closed,
  and it fails with `ValueError`. Write, flush, and let `communicate`
  close the pipe.
- A difference between two builds can come from the model of that day.
  On 2026-12-16, the `review` task used more tokens on 0.4.0 in each
  trial. On 2026-12-19, both builds used about 16,300 tokens, and the
  baseline made more calls. Three trials per task do not separate two
  builds when the model changes from one day to the next. Repeat a
  comparison before you change code for one difference.
- A check that reads the history of a repository must name its
  branches. `upgrade.py` runs `git log --all`. It saw two commits of the
  unmerged branch `context-recovery`, and the check reported 229 of 231
  on a correct build. In a clone of `main` alone, it passes 229 of 229.
  Run a release check in a clone of the branch of the release.
- The guide deploys from `main` at each push. A version bump on `main`
  publishes a guide with a link to a release that does not exist. On
  2026-12-16 the bump went to `main`, and the release waited for the
  check with a real provider. For the next release, keep the bump on a
  branch until each row passes, and merge it on the day of the tag.

## 2026-12-19 — Merge of `main` into `context-recovery`

The merge of `b6507fc` brings `walnut.query` and the file blocks into
the branch that has `sqlite3`. The [note](notes/2026-12-19-python-sqlite3.md#addendum-after-the-merge-of-main-2026-12-19)
compares the two typed paths.

- Two branches can add private functions with the same name and
  different signatures. The textual merge of `src/sandbox.rs` had no
  conflict, and the build failed on duplicate definitions of `bind` and
  `typed_query`. After a merge of a parallel branch, search for each
  name that both sides add before you build. Keep the code of the other
  branch as it is, and rename the function of this branch.
- Two branches can add a capability that overlaps. A merge that drops
  one of them loses the cases and the records that a session verified.
  Keep both, describe each one in the skill text, and leave the choice
  to the owner.
- `sql/previous-defaults.json` must hold the hash of each body that a
  build wrote into a workspace. Collect the hashes of both branches
  before the merge, or a workspace of the other lineage keeps its old
  skill text.
- A fixture for an upgrade case must come from a build of the other
  lineage. Build that commit in a scratch worktree with its own target
  directory, make the workspace there, and copy the file. The case
  `upgrade-from-23` has such a fixture.
- A read-only open of a workspace in WAL mode creates `-wal` and `-shm`
  files beside it. The file `-wal` is empty when no connection wrote.
  Check its size before you copy a workspace as a fixture.

## 2026-12-19 — Merge of `context-recovery` into main

The merge `4e0f028` brings the four commits of the branch into `main`.
The branch took `main` in `2e15a94` twelve minutes before, so the
merge adds no change to the tree.

- Two sessions that merge two branches in both directions get two
  resolutions of the same conflicts. The session that starts second
  stops its merge with `git merge --abort` and merges the commit of the
  first session. One resolution exists, and one set of checks covers
  it. Compare `git write-tree` with the tree of the branch before you
  commit.
- The smoke suite needs the network for two cases: `paste-rules` and
  `team-cancel-task`. Each has a Python reply and no `python` mark, so
  the runner does not set `WALNUT_CPYTHON_WASM`, and the binary
  downloads the runtime from GitHub into its temporary home. With the
  network blocked, the suite passes 131 of 133 cases. With
  `WALNUT_CPYTHON_WASM` set to an installed runtime, it passes 133 of
  133 cases with the network blocked, and it takes 24 seconds less. A
  trace of the 17 cases that have a Python reply and no mark shows two
  processes that connect to GitHub.
- `git worktree remove` deletes the ignored files of a worktree. Before
  you remove one, read `git status --short --ignored` and search the
  notes for its path. The worktree `wal-wt/request-cache` held 21 run
  folders of 2026-12-16 that `notes/implementation.md` cites. They are
  now under `benchmark/.runs/` of `/home/agent/wal`.

## 2026-12-20 — The length of a request in a smoke case

The case `paste-file` compares the length of each request to the model.
It came into `main` with the merge `4e0f028`, and it failed on the next
day. The repair of the query is in the commit that adds this section.

- Each request holds the clock in three developer messages: the system
  prompt (`Session … started 2026-12-20 11:57 CET`), the message
  `Request received …`, and the message `Local time …`. The name of the
  day, the name of the zone, and the abbreviation of the zone change the
  length. The expected rows held the day and the zone of the author.
- A length of a request must leave out the developer messages, or the
  case must hold a clock that does not change. The query subtracts the
  length of each item with the role `developer`.
- Do not select the other items with `role <> 'developer'`. A function
  call has no role, and SQLite drops a row when that comparison is
  `NULL`.
- Read the rows after `--update`. A query that returns `NULL` passes
  the case, because the runner compares text. I saw six rows `NULL`
  after a wrong path in the query.
- Run a case that measures a request under `TZ=UTC` and
  `TZ=Australia/Sydney` before you commit it. The zone of this machine
  is `Europe/Zagreb`, and the case passed there only.
- The runner skips a case with `"python": true` when it finds no runtime
  of CPython. CI passed 98 of 133 cases and skipped 35 on `979ee7a`. CI
  was green, and the case failed on this machine only.
- Two sessions found the same defect on the same day. The session that
  owns the branch repaired the weekday, and the case still depended on
  the zone. Send the other session the evidence and the repair before
  you push to the same file. We agreed on one version in two messages.

## 2026-12-20 — The second check with a real provider

A person ran the kit at Notion and got 8 of 9 checks. Commit `927e86f`
repairs two defects in the script. See
[the record](notes/guide-checks.md#the-second-attempt-with-a-real-provider).

- A person can type another answer at a question. A check must read what
  Walnut stored, and not only the count of the rows. When the answer is
  wrong, the record must name the answer and the repair. The checks that
  depend on it must stop.
- A read-only tool with no arguments can answer an error from the
  server. Walnut writes that result as `error: …`, and the token allowed
  the call. A check of "the agent reads the result" must accept that
  error. It must refuse only a failure of the token.
- A mock that always succeeds hides the errors of a real server. Give
  the mock a mode that returns an error, and run the check in each mode.
- A chat continues the latest chat of its folder. A check that needs a
  new chat needs a new work folder. My first helper reused the folder,
  and an old grant let the call pass with no question.
- Run a check for a person with each answer that a person can type. The
  answer `2` has its own check now.
- The text of a procedure must state what a person must not do. The
  person sent three more messages in the chat of the check. The text now
  says: send no other message in that chat.
- A session that works on another branch can move `main` after a
  candidate is checked. Read the log of `main` before you record a
  result, and name the commit of each result.

## 2026-12-20 — Compiled code in a workspace file

The executable of `a7effa8` loads compiled native code from the table
`_wasm_artifacts` of a workspace. `Module::deserialize` does not validate
that code, and nothing binds it to the WASM source of the row. A
workspace file from another person can thus run native code outside the
sandbox. The other session found the defect and repaired it in `9bab467`
on `context-recovery`. I withdrew `a7effa8` as the commit for `v0.4.0`.
See [the record](notes/guide-checks.md#a-sandbox-defect-in-the-candidate).

- A file that a person can copy is input of another person. Compiled
  code in that file runs with the rights of the user. Compile from the
  source in the workspace, and keep the compiled code in the cache of
  the process or of the user.
- Read the trust boundary of each file that Walnut opens before you
  recommend a release: the workspace, a backup, a fixture, and the
  archives that Walnut downloads. The checklist had no row for that
  boundary, and the review of the candidate did not find the defect.
- When another session reports a defect, repeat the test on the release
  binary before you change a recommendation. The test took two minutes:
  load two modules, copy the compiled bytes of one row into the other,
  and run.
- A check that passes proves only the behavior that it covers. The
  candidate `a7effa8` passed 25 of 26 rows and had this defect.
- Two sessions that append a section at the end of `learnings.md` on two
  branches get a conflict at the merge. Keep both sections.
## 2026-12-20 — A skill that the code adds

The preview of `9bab467` failed three checks in `benchmark/backup.py`
and `benchmark/upgrade.py`. One stale expectation caused each. Since
`4932c2d`, `seed()` adds the skills `context_index` and `recover_result`
in code. A fresh workspace holds 34 skills, and `sql/seeds.json` lists
32. Commit `9ccc3ee` repairs the two scripts. See
[the record](notes/guide-checks.md#the-checks-on-the-tip-of-the-branch).

- A seed file is not the only source of shipped skills. A check that
  compares a workspace with the seeds must read each place that ships a
  default. `CODE_SKILLS` in the two scripts is a copy of `seed()`. A third
  skill in code makes two checks fail, and that is the signal to extend
  the list.
- A build changes and its check scripts must change with it. Commit
  `4932c2d` changed `seed()` and left the two scripts. Run each release
  check after a change of the seeds.
- The upgrade check reads the history with `git log --all`. A checkout
  that has an unmerged branch gives two false failures on a binary that
  does not contain that branch. Pass `--history PATH` with a clone of one
  branch. That folder needs a working tree, because the script reads
  `sql/previous-defaults.json` from it.
- A tool in `/tmp` does not stay. The script of the TLA+ checks looks for
  `/tmp/wal-tlc.jar`, and the file was gone. `formal/README.md` names the
  jar and its hash. Compare the hash before you use a copy, and keep the
  copy with the other release files.
- Run the free checks on a preview before the merge. The merge commit has
  the same executable when `main` changed no file of the executable since
  the merge base. Check that with `git diff --stat MERGE_BASE MAIN -- src
  sql Cargo.toml Cargo.lock`.

## 2026-12-20 — Dependency audit and the CPython digest

The [dependency report](/notes/2026-12-17-walnut-dependency-research.md)
listed risks on 2026-12-17. This session closed two of them.

- RustSec published three `wasmtime` 51.0.1 advisories after a clean
  audit on 2026-12-17. None matched the configuration: no async
  support, Cranelift and not Winch, and no `gc` feature. A feature that
  a dependency turns on (`async` through `wasmtime-wasi`) is not the
  same as a feature that Walnut uses. Search `src/` for the call before
  you rate an advisory.
- `cargo update -p wasmtime` reported "Locking 0 packages", and two
  sessions read that as "51.0.2 is not published". It was published on
  2026-12-17. The `wasmtime` crates pin each other with `=`, so one
  crate cannot move while `wasmtime-wasi` stays locked. Run
  `cargo update -p wasmtime -p wasmtime-wasi`, and check the versions
  on crates.io before you conclude that a release is missing.
- The default CPython download now has a stored SHA-256 hash.
  `install-cpython --sha256 HEX` checks a `--path` zip or a `--url`
  download. Each archive entry has a cap of 64 MiB and the archive a cap
  of 256 MiB. GitHub publishes the digest of a release asset in the
  `digest` field of the release API. Compare it with a hash of your own
  download before you store it.
- A smoke case cannot test the default download, because `tls::download`
  accepts only HTTPS and the fake provider serves HTTP. The case
  `install-cpython-digest` tests the check through `--path`.
- A smoke case that measures request lengths breaks with the clock.
  The developer messages hold the day name, the time zone, and its
  abbreviation (`CET` or `CEST`). A repair that removed only the day
  name still failed with `TZ=UTC`. Subtract the length of each
  developer message before you compare, as the release session did on
  `main` for `paste-file`. Run such a case with two values of `TZ`.

## 2026-12-20 — Workspace WASM compiles from source

The dependency report of 2026-12-17 left two decisions open. The owner
settled both on 2026-12-20.

- Walnut uses `deser` and `deser-json` by the owner's choice. No
  technical requirement drove it. A move to `serde` needs no other
  reason than a defect or the loss of its maintainer.
- `_wasm_artifacts.precompiled` held native code that
  `Module::deserialize` ran with no validation. A workspace file from
  another person could carry native code that runs outside the
  sandbox. The test on 2026-12-20: after the compiled bytes of `r42`
  were copied into the row of `rev`, `walnut wasm run rev` printed 42.
  Walnut now compiles each workspace module from its WASM, writes no
  compiled bytes, and ignores the old ones. The case
  `wasm-precompiled-ignored` repeats the test. Old rows keep their
  bytes, because the runtime preserves existing data.
- The cost of a compile from source is small for model-written
  modules. A 242-byte module took 5.9 ms with a compile and 6.2 ms
  with the compiled bytes. A 119 KB module with 5,000 functions took
  360 ms against 12 ms. The module cache of the process keeps each
  compiled module, so the cost comes once in each process. The
  compiled bytes were 7 to 60 times larger than the WASM.
- `host_precompile_key` held the literal `wasmtime-51.0.1` after the
  upgrade to 51.0.2. The key now comes from
  `Engine::precompile_compatibility_hash`, so an upgrade changes it.
  Only the CPython cache under `~/.cache/walnut` uses it now.
- Two `wasm load` calls with the same module share one row, because
  the digest of the WASM is the key. The second name replaces the
  first.
- The plan for `wasmtime` 52: Walnut 0.4.0 stays on 51.0.2.
  Wasmtime patches the two newest major versions, so 51 gets fixes
  until 53 comes out. Upgrade to 52 after the release, in a separate
  change with the full suite.

## 2026-12-20 — The package of the merge commit

The other session merged `context-recovery` on the word of the user.
The commit for `v0.4.0` is `20d4460`, and its executable is `831fff3c…`.
See [the record](notes/guide-checks.md#the-merge-and-the-candidate-20d4460).

- Two sessions can work on one release. One holds the records and the
  checks, and the other owns the branch. Say who merges and who pushes
  to `main`. Send the facts that the merge needs: the tip of `main`,
  the conflicts, and the digest to expect.
- A dry run of a merge in a private clone shows the conflict before the
  real merge. It costs nothing, and it gives a package to compare.
- Run the checklist on the packaged executable of the exact commit. The
  bytes were the same as in the preview, and the run took 17 minutes. A
  record that names the commit and its digest needs no argument.
- Replace the executable in the kit before the person runs it. Keep the
  old kit under a new name. Run the new kit against a mock provider in a
  pseudo-terminal in both modes first.
- The archive holds the time of the commit, so a build of another commit
  gives another archive. The executable depends on the sources only.

## 2026-12-23 — The first baseline of the premise

- The [premise benchmark](benchmark/premise.py) gives the
  first baseline for repeated work, at commit `20d4460` with the `ci`
  profile. Of 170 repeats, 0% finished with zero model calls and 68.2%
  ran as learned programs. No learned answer was wrong.
  - `avoided` is 0% by design. `runtime::run` returns to the model after
    `Next::Verified`, so each reuse needs two model calls. The scripted
    repeats used 2.14 calls on average.
  - The automatic learner needs 2 tasks. A proposal needs 4: two
    examples, one turn that saves the proposal, and one later turn as
    the unseen input. The median is 4.
  - A learned answer takes 43.5 million instructions. `walnut sql
    "select 1"` takes 5.2 million. Two runs differed by 0.1% in the
    median.
  - Walnut did not offer a valid skill in 3 requests. Open: find the
    cause.
  - CPython did not finish in 120 seconds under `valgrind`, so the
    count covers only SQL skills.

## 2026-12-23 — Direct dispatch of verified skills

- Walnut can answer with a verified skill and no call of the main model.
  The default only records the answer (`direct` is `1`). The
  [design and the measurements](notes/2026-12-23-direct-dispatch.md) are
  in one note.
- With `direct` set to `2` and a scripted Luna, the premise suite gives
  `direct` 60%, `avoided` 5.3%, and `wrong` 0. Before, `direct` and
  `avoided` were 0%.
- The runtime checks do not find a lookalike whose values fit. A Luna that
  accepts everything gave 279 wrong answers in 279 lookalikes.
- A second live test used new wordings and limits that were fixed first.
  It failed: 2 of 300 lookalikes got a wrong direct answer. The first set
  gave zero errors, but it had also chosen the limits. Commit the test set
  and the limits before the run.
- `gpt-6-luna` gives low confidence when a choice has many options. With
  nine options, a correct skill got 0.78. Earlier requests in each option
  increased the median for reworded requests from 0.53 to 0.92.
- SQLite 3.55 does not keep the JSON type of a scalar subquery. Put
  `json()` around the subquery, or the array becomes a string. A scripted
  provider did not find this. The case `direct-answer` now prints the
  questions.
- `walnut run` uses sessions with the prefix `agent-`. `is_chat` is false
  for them. Use `team::delegated` to find delegated work.
- Luna replies with a missing answer lost their usage row. They now keep
  it.

## 2026-12-23 — Approval prompts

- Enter approves at each approval prompt of a chat. `n`, Ctrl+C, and the end
  of the input deny. An unknown answer asks again.
- Enter approves, so Walnut discards the keys that you typed before the
  prompt appeared. Without this, an early Enter could approve a command that
  you did not read.
- `yolo` at a prompt or `/permissions yolo` applies to the current turn.
  Automatic approval needs the grant in the process and in the journal of the
  turn. Walnut therefore adds a `permissions` row to the open turn.
- A smoke case can drive a chat in a terminal. Give `chat` a list of pairs:
  the text to wait for and the line to send. See `approve-yolo`.

## 2026-12-23 — Release v0.5.0

- A new version number changes four smoke cases: `version-flag`, `mcp-http`,
  `mcp-oauth`, and `mcp-oauth-refresh`. Run all smoke cases before you build
  the package.
- Four checks at a time finish all offline checks in under five minutes. Ten
  at a time made one terminal check fail.

## 2026-12-23 — Menus and long links in a chat

- `rustyline` edits one line. A menu on top of it puts the label in the line,
  and a number after an arrow key then fails. `terminal::menu` reads each key
  and draws the list again.
- A terminal joins the parts of a long link only if the terminal wraps the
  line. A line break or an indent from Walnut cuts the link. `wrap` keeps a
  link in one piece, and `join` marks it as a hyperlink (OSC 8).
- A terminal can report a height of zero rows. Use a default height then.

## 2026-12-23 — Lua tool exposure and default compute

- Merging `exp/lua-wasm` wired `language = "lua"` into `runtime.rs` and `wasm/`,
  but left `"lua"` out of `TOOLS` in `src/model.rs`, `sql/seeds.json`, and the
  skill/show SQL queries (`program.sql`, `skills.sql`, `route.sql`, `show.sql`).
  Without those, the model reported that it had no Lua tool and saved Lua skills
  could not execute via `exec(language="skill", ...)`.
- Exposing `"lua"` in `TOOLS` (under `cfg(feature = "lua")`), adding the `lua`
  seed skill, updating `programs`, and bumping `SCHEMA_VERSION` to `28` makes
  existing workspaces pick up Lua automatically on open.
- `PROMPT.md` and `TOOLS` now default lightweight SQL/JSON/text/SVG compute to
  embedded Lua while keeping CPython-WASI for Python stdlib/wheels, `read(path)`,
  and `request(...)` host calls.

## 2026-12-23 — Lua skill crystallization and replay guardrails

- `lua::run_replay` runs embedded Lua 5.4.7 in an isolated replay store with a
  dedicated `walnut::effect` handler (max 16 reads, dynamic buffer resize, fuel
  and deadline limits, `max_chars` cap) and `sandbox::typed_query_replay`
  (`reads: true, replay: true`).
- Read-only public SQL via `walnut.sql_query(sql, params)` is allowed during
  proposal/holdout verification and verified execution; writes (`sql_exec` or
  mutating SQL), journal/private table reads (`_log`, `_secrets`, etc.), VFS
  calls (`fs_read`/`fs_write`), and non-deterministic effects (`clock_now`,
  `rand_u64`) trap immediately so `pcall` cannot bypass replay guardrails.
- `_replay_examples`, `_verified_programs`, and `direct.sql` now include `'lua'`
  (schema version `29`), enabling end-to-end Lua skill proposal, holdout
  verification, promotion, and verified execution without CPython-WASI.

## 2026-12-23 — Shaded chat input

- The `rustyline` highlighter in `src/chat.rs` paints the chat input gray.
  The prompt turns the shade on, and the chat loop turns it off after Enter.
  Typed characters then inherit the shade without a full redraw.
- Do not return `true` from `highlight_char`. Each key then redraws the full
  input. A message taller than the screen leaves a copy in the scrollback for
  each key.
- Each line starts with `ESC[K` after the background color. This fills the row
  without trailing spaces. The last row of a wrapped line is shaded only up to
  the end of its text. An `ESC[K` at the end can erase the last character when
  the text fills the row exactly.
- A chat turn in `smoke/cases` accepts `contains`. It checks the raw terminal
  output, with escape sequences.

## 2026-12-23 — Open turn in another process

- An open turn has no `end` record. This does not show that the turn stopped.
  `runtime::running` also reads the leases in `_runs` and ignores an owner
  that exited.
- A parent turn releases its lease while it waits for delegated tasks. The
  check follows `_team_waits` to the leases of the children at each depth.
- Open: in that wait, `/resume` in a second process can take over the turn.

## Personal examples — 2026-12-23

- [Two missing nights](examples/health/) reduced the recorded total from
  49 to 35 hours. The observed mean stayed at seven. Compare coverage
  before comparing outcomes. Check headers separately from table names:
  the same `c2` column can describe minutes or hours.
- [A scripted threshold](smoke/cases/sleep-reuse/) reads the corrected
  value and rejects the renamed column. Three transformation checks are
  not proof of the user's intent. `/overview` counts executions by skill
  and version, not lessons learned or correct answers.
- An import canary disappears from the
  artifact list after undo. Its filename remains in the owner log and
  the earlier snapshot retains its contents. Test and document recovery
  separately from deletion.

## 2026-12-24 — Luna swarm profile

- Luna answers `swarm` and `worker` in the route call. `sql/route.sql`
  stores the effective values in `swarm` of the route row. A setting in
  `_config` wins for its key. A turn without a `swarm` object keeps the
  old limits. See [the record](notes/luna-swarm-config.md).
- Find the route row of a turn with `WHERE turn=? AND kind='route'`.
  Its `turn` column is the id of the user row. Its own `id` is a later
  number. `Swarm::of` reads the row for a `turn:N` scope. A query by the
  `id` of the turn finds no row. The profile is then absent, and a
  `delegate` above the default cap fails with "team budget exhausted or
  depth exceeded".
- `team::drain` runs `max(team_workers, swarm.workers)` tasks at the
  same time, from 1 to 32. Each drain with queued tasks prints one line
  through `terminal::notice`. A chat gets a gold line. A command gets
  the line on stderr.
- The tier model applies to a new task without a `model` field. A
  verifier keeps the default worker model (`prompt != VERIFY`).
- A case with route on: each worker turn takes one `/decisions` reply
  while `luna_review` is `0`, the default of the runner. With
  `luna_review` on, each worker draft takes one more reply for the
  questions `unsupported` and `continue`. Target each reply with `for`,
  and add one `{"for": "luna", "answers": {}}` for each worker. A worker
  without a reply gets the final text of the provider.
- A second `delegate` in one turn uses the same budget and prints a
  second notice. A scratch run confirmed this, and the `team` profile
  gave the budget a cap of 8.
- `walnut worker --once` runs the queued tasks of a `wait: False`
  delegation. It does not resume the parent, because the parent has no
  row in `_team_waits`. It prints no reply.
- The route SQL adds `swarm` only when Luna selects a profile. The
  patch is `coalesce(json_object('swarm', …), '{}')`, and an empty patch
  changes no key.
- Verified on 2026-12-24 at 09:52 UTC on the binary with sha256
  `f82cb613`: `cargo fmt --check`, clippy with `-D warnings`, the build
  of the `ci` profile, and 166 of 166 smoke cases.

## 2026-12-24 — Undo and syntax checks for local edits

- `edit_local` saves the earlier text in `_local_edits` before it replaces the
  file (schema version `32`). The inverse in `_undo` is a `DELETE` of that
  row, so the turn lookup, the counts, and the completion need no change.
- A file has no SQLite transaction. `undo` restores files after all SQL
  statements. A file that already has the earlier text counts as restored, so
  you can repeat an undo after a crash.
- `undo` compares the SHA-256 digest of the file with the digest of the edit.
  It keeps a file that changed later. The inverse row then stays in `_undo`.
- A branch refuses `edit_local` and `command`. A discarded branch cannot
  discard a change of a real file.
- `edits` changes several files with one approval. Walnut checks each edit
  before it writes. If a write fails, it restores the files that it wrote.
- `src/syntax.rs` parses the edited file and reports only failures. A checker
  that also fails on a valid sample is broken, and its report is dropped.
- `node --check` reads standard input as CommonJS. Give it a file with the
  extension `.mjs` or `.cjs`.

## 2026-12-24 — Time limit of a command

- `command_timeout` sets the default limit, and `timeout` sets the limit of
  one command. The heartbeat renews the session lease during the command.
  The Python deadline stops during a host call. So a long command needs no
  other limit to change.
- A command that times out returns the last 2,000 bytes of its output.
- A command result keeps the first 2,000 and the last 4,000 bytes. Build
  tools print the error at the end.

## 2026-12-24 — Release v0.5.5

- The releases `v0.5.1` to `v0.5.4` have no record in
  `notes/guide-checks.md`. Write the record in the session of the release.
- A session that stops at a usage limit of the provider leaves no report.
  Run the release checks on the merged tree before you merge more.
- A changed body of a shipped skill needs its old body in
  `sql/previous-defaults.json` and a new workspace version. Three bodies
  were missing. `benchmark/upgrade.py` reads the history of
  `sql/seeds.json`, so a miss names the commit that made it.
- A change of a message or of a behavior on `main` must also change the
  scripts in `benchmark/`. Seven scripts expected the text from before
  the change.
- A smoke case must not depend on the version of a tool or on the mode of
  a file that git checks out. The runner of GitHub has a newer bash and
  files with mode `644`. Keep the start of the message of a tool. Set the
  mode of a file in the case itself.
- To reproduce the host of CI, run the suite in a tree from `git archive`
  with umask `022`. Put a stand-in for the tool first in `PATH`. The
  stand-in must keep the name of the program in `argv[0]`, or the tool
  prints its path.
- `walnut mcp add --help`, `config --help`, `sql --help`, `skill --help`,
  and `chat --help` create the default workspace. The last two then ask
  the model provider for the Luna route. `walnut --help` and
  `provider --help` create no workspace. The repair `9e2a94c` of
  2026-12-16 did not cover these forms. Row 22 of the plan holds the
  defect. A check of `--help` needs a scratch `HOME` and no key of a
  provider in the environment.
- `walnut mcp list` prints the local time. `walnut artifacts` prints the
  time in UTC.
- With `zai/glm-5.4`, the model lost three calls on programs around
  `request()` in one turn, although the first result had the note. It
  also sent the argument `query` to the search tool before it read the
  schema.
