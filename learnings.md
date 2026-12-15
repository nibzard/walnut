# Walnut learnings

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
  and MCP `isError` compile but had no end-to-end run. Branch merge still
  cannot snapshot `WITHOUT ROWID` tables.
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
    crash. MCP calls use the `approved` marker to stay at-most-once.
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
