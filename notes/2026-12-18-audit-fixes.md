# Audit fixes and code reduction

From 2026-12-17 to 2026-12-18 I fixed the defects and implemented the
reductions of the Antigravity audit in two rounds. The audit is a review
of this repository at `4932c2d` that looks for duplicated and oversized
code. I read it through ohya from session
`antigravity:05b0ff2c233cb6a22d24cb1722f9204f:65a8db26-e8cc-40ae-bbb9-17d0be3c92e3`
(2026-12-17, 15:22 to 15:29 UTC).

- Round 1 removed lines and fixed four defects: B1, B2, B3 and one
  more.
- Round 2 added each shared helper that the audit named, also those
  that cost lines. It fixed each defect that the proofs of round 1
  showed: D1 to D13, new 2 and new 4. Its own proofs found two more
  defects, new 1 and new 3. They are fixed.

The changes are committed on branch `context-recovery` since 2026-12-19.
Two defects of a later [workspace review](2026-12-19-review-bug-fixes.md)
changed `src/sandbox.rs`, `src/wasm/runtime.rs`, `src/team.rs`,
`src/tools.rs`, and `src/store.rs` after the proofs of this note.

## Results

| Measure | Before (`4932c2d`) | After round 1 | After round 2 |
| --- | ---: | ---: | ---: |
| Lines in `src/` (40 files) | 22,288 | 20,928 | 21,445 |
| Files in `sql/` | 24 | 23 | 25 |
| Direct dependencies in `Cargo.toml` | 28 | 26 | 26 |
| Lines in `Cargo.lock` | 3,178 | 3,165 | 3,165 |
| Smoke cases | 52 | 80 | 93 |

The two removed dependencies are `wasm-encoder` and `chrono`. The
`.sql` files in `sql/` have 658 lines before and after. They have
299 bytes less: 36,183 instead of 36,482. Two fragments are new files:
`finished.sql` and `context-budget.sql`. `workspace.sql` is merged into
`schema.sql`.

Round 2 adds 517 lines. The helpers of the audit cost lines under
rustfmt. The fixes D1 to D3, D10 and D11 add code for the staging
directory, the shadow tables and the journal rows.

| File | Before | Round 1 | Round 2 |
| --- | ---: | ---: | ---: |
| `src/wasm/compile.rs` | 1,309 | 692 | 659 |
| `src/wasm/branch.rs` | 1,181 | 1,103 | 1,334 |
| `src/wasm/cpython.rs` | 1,738 | 1,676 | 1,715 |
| `src/wasm/runtime.rs` | 851 | 795 | 837 |
| `src/wasm/vfs.rs` | 425 | 394 | 412 |
| `src/wasm/cli.rs` | 286 | 253 | 264 |
| `src/tools.rs` | 1,323 | 1,246 | 1,266 |
| `src/store.rs` | 405 | 452 | 471 |
| `src/undo.rs` | 177 | 202 | 202 |
| `src/chat.rs` | 1,386 | 1,337 | 1,343 |
| `src/team.rs` | 1,673 | 1,617 | 1,625 |
| `src/mcp.rs` | 1,726 | 1,680 | 1,681 |
| `src/schedule.rs` | 409 | 377 | 375 |
| `src/local.rs` | 1,108 | 1,070 | 1,084 |
| `src/peers.rs` | 410 | 362 | 368 |
| `src/terminal.rs` | 1,285 | 1,249 | 1,249 |
| `src/wasm/udf.rs` | 325 | 277 | 277 |

| File | Before | Round 2 |
| --- | ---: | ---: |
| `src/runtime.rs` | 789 | 835 |
| `src/wasm/mod.rs` | 331 | 367 |
| `src/sandbox.rs` | 617 | 631 |
| `src/workspace.rs` | 258 | 264 |
| `src/decisions.rs` | 443 | 453 |
| `src/sources.rs` | 429 | 421 |
| `src/artifact.rs` | 389 | 379 |
| `src/replay.rs` | 762 | 757 |
| `src/run.rs` | 270 | 258 |
| `src/wasm/fast_req.rs` | 304 | 272 |
| `src/outbox.rs` | 155 | 139 |
| `src/owner.rs` | 317 | 309 |
| `src/chat/recall.rs` | 106 | 99 |
| `src/benchmark.rs` | 152 | 146 |
| `src/model.rs` | 518 | 524 |
| `src/main.rs` | 167 | 166 |
| `src/tls.rs` | 68 | 71 |
| `src/wasm_policy.rs` | 24 | 20 |

`team/lifecycle.rs` changed 14 lines and keeps its 160 lines.
`permission.rs`, `recovery.rs` and `retry.rs` did not change.

## Defects fixed

### Round 1

| Id | Where | Defect | Proof |
| --- | --- | --- | --- |
| B1 | [`mcp.rs`](../src/mcp.rs) `auth` | The code ran a second metadata GET, also when the first GET succeeded. | `mcp-oauth-metadata` |
| B2 | [`wasm/runtime.rs`](../src/wasm/runtime.rs) `run_in_branch` | An error before the run left the `_runs` lease active until it expired. The new `with_lease` clears the lease on each path. | `branch-exec-lease` |
| B3 | [`workspace.rs`](../src/workspace.rs) backup | `unwrap_or(store::expand(id)?)` evaluated the expansion on each call. | No case can reach it (see below) |
| extra | [`wasm/branch.rs`](../src/wasm/branch.rs) `clone_db_to_path` | A branch clone inherited the lease row of the live session. An in-turn race with a WAT candidate then always failed with `session busy`. The fix deletes `_runs` rows in the clone. | `branch-race-turn` |

B3 is a latent defect. `store::expand` fails only for a path that starts
with `~/` when the home directory is unknown. A backup file name cannot
contain `/`. For this reason no case shows a difference.

I found the extra defect while I prepared the proof for B2. The audit
does not name it. On `4932c2d` an in-turn race rejects the WAT candidate
`by-wat` in each run (3 of 3 without the daemon, 1 of 1 with the
daemon). The Python candidate `second` passes. The new build verifies
both.

### Round 2

Round 2 fixed the defects of this table. The proofs of round 1 showed
D1 to D13, new 2 and new 4. I found new 1 and new 3 in round 2. D4 is
intended behavior, and D13 is the group of the other observations.

| Id | Where | Defect on `4932c2d` | Change | Proof |
| --- | --- | --- | --- | --- |
| D1 | [`wasm/cpython.rs`](../src/wasm/cpython.rs) `install_cli` | A failed `install-cpython` destroyed a good runtime. | The install writes the new runtime to a staging directory. It validates the content. Then it stops the daemon and swaps the two directories. A failure puts the old runtime back. | `install-keeps-runtime`, `install-stops-daemon` |
| D2 | [`wasm/branch.rs`](../src/wasm/branch.rs) | A table with a key shape that the merge does not support made each branch commit fail, also when the branch did not change that table. | `commit` refuses only a changed table with the text `cannot merge table X: …`. It applies nothing in that case. | `branch-merge-unkeyed` |
| D3 | [`wasm/branch.rs`](../src/wasm/branch.rs) `merge_changes` | A commit failed with `no such table: ft_config` after the branch dropped an fts5 table. A new fts5 table gave `table 'ft_config' already exists`. An insert gave `UNIQUE constraint failed`. | The shadow tables of a virtual table follow their table in the diff and in the merge. | `branch-merge-virtual` |
| D4 | `walnut sql` | Workspace SQL can `UPDATE _log`. | Intended behavior. See below. | `guest-sql-protected`, `wasm-cli` |
| D5 | [`wasm/mod.rs`](../src/wasm/mod.rs) | A failed guest effect printed only the trap text without a cause. A compile error or an instantiate error had no cause. | Each error path prints the cause: `WASM trap: <cause>`, `WASM compile failed: failed to compile: …`, `WASM instantiation failed: …`. | `wasm-exec-errors`, `wasm-effect-refused` |
| D6 | [`wasm/cli.rs`](../src/wasm/cli.rs) `run` | `wasm run` of a skill without an artifact printed `Query returned no rows`. | The text names the module and the two solutions. | `wasm-cli` |
| D7 | [`wasm/cli.rs`](../src/wasm/cli.rs) `replay` | A replay of a failed `wasm exec` printed the trap text without a prefix. A different output gave no report. | The replay prints `replayed: error: <cause>` and `recorded: error: <cause>`. The exit code is 0 when they agree. A failure of the replay gives the cause and exit code 1. A different output prints both lines and then `replay output differed from recorded journal output`. | `wasm-cli`, `wasm-effect-refused`, `wasm-replay-failed` |
| D8 | [`wasm/cli.rs`](../src/wasm/cli.rs) `fs_command` | `fs rm -r` without a path printed `removed 0 entries`. | The command gives a usage error. | `fs-commands` |
| D9 | [`wasm/runtime.rs`](../src/wasm/runtime.rs) | A request with a length larger than its data was stored with trailing NUL bytes. | The journal stores the request without the NUL bytes. | `wasm-effect-refused` |
| D10 | [`wasm/runtime.rs`](../src/wasm/runtime.rs) | A denied guest effect left no row in `_wasm_effects`. A replay could not show the denial. | The denial writes a journal row with `ok=0`. The response is `{"error":…,"fatal":true}`. The guest stops. The replay shows the recorded denial. | `wasm-effect-refused`, `wasm-effects`, `branch-commit-turn` |
| D11 | [`wasm/branch.rs`](../src/wasm/branch.rs) `handle_effect` | In-turn branch effects were not in `_wasm_effects`. An offline replay could not reproduce them. | Each branch effect writes its journal row in the transaction of the effect. | `branch-effect-turn`, `branch-commit-turn` |
| D12 | [`wasm/runtime.rs`](../src/wasm/runtime.rs) | The effect ABI accepted two request shapes. A request with both forms ignored the top-level fields. | A request with `arguments` and other top-level fields is refused: `Send one form`. | `wasm-effect-refused` |
| D13 | different files | The other observations of round 1. | Fixed or intended. See the next section. | see below |
| new 1 | [`sandbox.rs`](../src/sandbox.rs) `allowed` | `DROP TABLE` and `ALTER TABLE … RENAME` failed on a table with undo triggers, also with the `destructive` grant. The authorizer saw the internal drop of the undo triggers. | The drop of the undo triggers of a dropped or renamed table is allowed. | `guest-sql-ddl`, `branch-commit-turn` |
| new 2 | [`wasm/cli.rs`](../src/wasm/cli.rs) `compile` | `wasm compile` used the `python` section or the `reads` section of a skill when both exist. The order was not defined. | The order is `wat`, then `python`, then `reads`. | `wasm-cli` |
| new 3 | [`wasm/vfs.rs`](../src/wasm/vfs.rs) `commit_diff` | An empty directory that a guest created was lost at the end of the run. A later run could not write a file in it: `FileNotFoundError: [Errno 44]`. | The commit summary has a `mkdirs` count. The directories stay in `fs_entries`. | `fs-guest-dir` |
| new 4 | [`wasm/branch.rs`](../src/wasm/branch.rs) `diff` | `wasm branch diff` listed a path only when its blob changed. A change of the mode or the size was not listed, also when the commit applied it. | The diff lists a path when the blob, the mode or the size changes. | `branch-commit-fs`, `branch-diff-mode` |

The journal has a row for each refused effect, also when a capability
policy refuses it. The driver of `cpython.rs` shows four new rows in the
journal query, for example
`{"error":"outbox emit requires --allow-delivery","fatal":true}`.

## Behavior that changed

Each item is a deliberate decision. A smoke case pins each item that a
case can reach.

### Round 1

| Area | Change on the new build | Case |
| --- | --- | --- |
| `wasm exec` with WAT | A trap error has the prefix `WASM trap: `. A negative `alloc` pointer gives `invalid alloc pointer`. A write or a read outside of memory gives `WASM memory write out of bounds` or `WASM output slice out of bounds`. | `wasm-exec-errors` |
| Compiled artifacts | The filter-agg and scalar modules are built from WAT text (Option B). A new Python skill gets a different stored digest and size: `value * 2 + 1` grows from 249 to 332 bytes. Stored artifacts keep their bytes. | Tier-2 probe |
| In-turn `cancel_task` | A task id that is not an integer gives `cancel only your own assignments`. The old build stored `Invalid column type Real at index: 0, name: json_extract(?1,?2)`. | `team-cancel-task` |
| Schedule tables | A read-only team command does not create the schedule tables. The first `schedule` or `worker` command, a chat, or `team schedule` creates them. | `team-lazy-schedule` |
| Schedule with a NULL agent | The other schedules of the tick run. The NULL-agent schedule starts a temporary agent `walnut-1`. The old build failed the complete tick with `Invalid column type Null at index: 7, name: agent`. Only direct SQL can set a NULL agent. | `schedule-null-agent` |
| `peers share` of a fact | SQLite builds the JSON text. A REAL value below 1e-4 or of 1e15 and more prints in exponent form: `0.00005` becomes `5.0e-05`. A negative zero prints as `0.0`. The peer stores the same value. | `peers-share-accept` |
| `peers` path | `~` resolves through the system user database when `HOME` is not set. The old build failed with `environment variable not found`. | none |
| `peers` checks | Invalid UTF-8 or a BLOB in shared data gives an error. Alias and recipient checks compare bytes. | none |
| `owner transcript` | The command reads all rows before it prints. A `_log` row with a NULL body prints nothing. The old build printed the rows before it. The error and the exit code are the same. | none |
| Chat `/attach` | An error when the file is written also clears the undo triggers. | none |
| Daemon flag | `WALNUT_CPYTHON_DAEMON=" 1 "` now starts the daemon. The old build compared without `trim()`. | cpython driver |
| Daemon wire | The client omits `input` when there is no input. The daemon omits `result` when there is no result. An old daemon works with a new client, and the opposite. | cpython driver |
| `mcp remove` | Only `_mcp_servers` is deleted. The foreign keys remove the child rows. | `mcp-stdio` |
| `mcp` session end | The header order in the session DELETE is custom headers, then `Mcp-Session-Id`, then `MCP-Protocol-Version`. | not observable |

A guest `dealloc(in_ptr, len)` is called two times when the module
exports it. The code ignores an error of `dealloc`.

### Round 2

| Area | Change on the new build | Case |
| --- | --- | --- |
| CPython install | A bad archive keeps the old runtime. The install stops a running daemon before the swap. | `install-keeps-runtime`, `install-stops-daemon` |
| Branch commit | A branch that does not change a table with an unsupported key shape can commit. | `branch-merge-unkeyed` |
| Branch merge | An fts5 table or an rtree table can be dropped, created or changed in a branch. A conflict gives `branch merge conflict on table ft`. | `branch-merge-virtual` |
| Branch diff | A change of the mode or the size lists the path. | `branch-commit-fs`, `branch-diff-mode` |
| Guest SQL | `DROP TABLE` and `ALTER TABLE … RENAME` work with the `destructive` grant. | `guest-sql-ddl` |
| Guest SQL denials | Each denial has a specific text: transaction control, a trigger, `ANALYZE` or `REINDEX`. | `guest-sql-ddl` |
| Effect journal | A refused effect has a row with `ok=0`. A denied effect has the same row, also in a turn. | `wasm-effect-refused`, `wasm-effects` |
| In-turn branch effects | The effects are in `_wasm_effects`. | `branch-effect-turn`, `branch-commit-turn` |
| `wasm replay` | A failed call prints `replayed: error: …` and `recorded: error: …`. A different output gives a report. | `wasm-cli`, `wasm-replay-failed` |
| Error texts | A failed guest effect, a compile error and an instantiate error show the cause. `fs_read` of `/` gives `path is a directory: /`. | `wasm-exec-errors`, `fs-commands` |
| `wasm run` | A skill without an artifact gives a clear text. | `wasm-cli` |
| `wasm compile` | A skill with a `wat` section, a `python` section and a `reads` section uses the `wat` section. | `wasm-cli` |
| `fs rm` | `fs rm -r` without a path is a usage error. | `fs-commands` |
| Guest directories | An empty directory of a guest stays in the workspace. The `wasi_fs_commit` effect has a `mkdirs` count. | `fs-guest-dir` |
| Source URL | An invalid URL gives `use a public HTTP or HTTPS URL`. The old texts named the cause of the parser. | `sources-url-errors` |
| Request shape | A request with `arguments` and top-level fields is refused. | `wasm-effect-refused` |
| Replay | A result that is JSON with an `operation` that is not text is a text reply. The old build wrote `error: replay cannot dispatch requests` to the journal. | `replay-non-text-operation` |
| JSON of `mcp` | The keys of `env` and `headers` are in sorted order. The parsed values are the same. | `mcp-http`, `mcp-stdio` |
| `_team_sources` index | An upgrade drops the index. New workspaces do not have it. A workspace at schema 20 keeps it until its next upgrade. | `walnut info` is 4,096 bytes smaller |

## Smoke suite

41 cases are new since `4932c2d`: 28 in round 1 and 13 in round 2.
Round 2 also changed six cases of round 1: `branch-commit-fs`,
`branch-effect-turn`, `fs-commands`, `wasm-cli`, `wasm-effects` and
`wasm-exec-errors`. They pin D5 to D8, D10, D11, new 2 and new 4. The
case `peers-share-accept` has a fourth fact with a negative zero.

- The runner [`smoke/run.py`](../smoke/run.py) has these new keys of a
  command: `excludes`, `error_contains` and `save`. `save` stores the
  last line of the output as a mark. `setup` accepts marks.
  `"python": "cache"` needs the CPython cache.
- The stub provider of the smoke suite,
  [`smoke/fake_provider.py`](../smoke/fake_provider.py), has an HTTP
  stub: `routes`, `gets` and `mask`. It records each visit
  without the secrets. The cases `mcp-http`, `mcp-oauth`,
  `mcp-oauth-metadata`, `mcp-oauth-refresh`, `sources-search`,
  `sources-url-errors` and `webhook-secrets` use it. The cases open
  connections to loopback addresses only.
- The cases with the CPython runtime have `"python": true`. The runner
  skips them when the runtime is not installed.

## Reductions

Round 1 implemented each reduction that saved lines. Round 2
implemented the other 35 items of the audit. Two items need no change.

| # | Item | Change | Proof |
| ---: | --- | --- | --- |
| 1 | `runtime.rs` `step`, `host_sql` | `run_sql_tx` is shared. | `fx_top`, `sbx_diff` |
| 2 | `decisions.rs` `groups` | `questions`, `extract` and `run` read through `db.tuples`. | `r2_sqlcheck`, review cases |
| 3 | `chat.rs` `work` | One `if waiting`. | `ws_diff`, chat cases |
| 4 | Six `session NOT GLOB` sites | The constant `store::CHAT_USER`. | `owner_diff`, `ws_diff` |
| 5 | Four `_runs` inserts | The constant `store::LEASE_UNTIL`. | `sched_diff`, `branch_diff` |
| 6 | `tools.rs`, `replay.rs` | `compiled.or(..)` is lazy. | Tier-2 probe |
| 7 | `tools.rs` `source` | The query helpers. `field` stays: it maps a column type error to `None`. | Tier-2 probe, tool cases |
| 8 | `chat.rs` `previous` | The query helpers. | `ws_diff`, chat cases |
| 9 | `replay.rs` `Candidate` | The code reads it one time. | `fx_top`, `wcr` |
| 10 | `team.rs` `arg_text` | One query. | team cases |
| 11 | `peers.rs` `deliver` | The closure `policy_current` holds the policy query. | `peers-share-accept` |
| 12 | `peers.rs` `sync` | `identity` runs one time. | `peers-share-accept` |
| 13 | `mcp.rs` `add` | `env` and `headers` go through `BTreeMap`. | `r2_mcpjson`, `benchmark/mcp.py` |
| 14 | `sql/schema.sql` | The index `_team_sources` is gone. | `owner_diff`, `branch_diff` |
| 15 | `sql/skills.sql` | `scored AS MATERIALIZED`. | `r2_sqlcheck`, ranking benchmark |
| 16 | `sql/finished.sql`, `sql/context-budget.sql` | The completed-turn filter and the compaction threshold are fragments. | `r2_sqlcheck`, compaction cases |
| 17 | `artifact.rs`, `workspace.rs` | One atomic write helper for export, save and backup. | `ws_diff`, `owner_diff` |
| 18 | `local.rs` `grants` | `db.column`. | `local_diff` |
| 19 | `sandbox.rs` | `guarded` is shared. | `sbx_diff` |
| 20 | `sandbox.rs` | `Policy::read_only`. | `sbx_diff` |
| 21 | `sandbox.rs` | One `sqlite_` check. | `sbx_diff`, `guest-sql-ddl` |
| 22 | `artifact.rs` `workbook` | The casts are shared. | `xlsx_diff` |
| 23 | `sources.rs` | The pinned agent builder is `pinned`. | `fetchsim`, `r2_fetchdiff` |
| 24 | `outbox.rs`, `sources.rs` | `http_uri` validates each URL. | `r2_b3diff`, `r2_fetchdiff` |
| 25 | `cpython.rs` | `run_kernel_python` is shared. | `cpython_diff` |
| 26 | `cpython.rs` | `finalize_bundle`, `ensure_sock_dir`. | `cpython_install`, `cpython_diff` |
| 27 | `branch.rs` | `TableSnap::populate`. | `branch_diff`, `r2_br2` |
| 28 | `branch.rs` `handle_effect` | One `branch_id`. | `branch_diff`, `r2_br` |
| 29 | `branch.rs` `merge_changes` | The two row-insert loops are one loop. | `branch_diff`, `r2_br2` |
| 30 | `tools.rs` `is_request_json` | `cpython.rs` and `tools.rs` share one predicate. | `replay-non-text-operation` |
| 31 | `wasm/mod.rs` `Cursor` | `fast_req.rs` and `compile.rs` share the cursor. | Tier-2 probe, `fast_req` corpus |
| 32 | `local.rs` `flat` | One whitespace flattening helper. | `local_diff`, chat cases |
| 33 | `store.rs` `cfg` | `team::cfg` is `store::cfg`. | `sched_diff`, team cases |
| 34 | `store.rs` `json_answer` | One `json_object('answer',?)` helper. | `r2_sqlcheck`, `sched_diff` |
| 35 | `team.rs` `parent_task` | One helper for the delegated parent task. | `team-cancel-task` |
| 36 | `_job_failures`, `_tool_times` | No change. The audit says that the tables stay. They hold existing data. | `sched_diff` |
| 37 | `decisions.rs` `questions`, `extract` | No change. The two functions share `question()`. Each one has one query. `load_module_bytes` is `load_module` now. | review cases |

### The `scored` CTE

`sql/skills.sql` computes `named` and `hits` one time, in the common
table expression `scored`. The old SQL computed them in `WHERE` and
again in `ORDER BY`. Round 1 did not accept the change. Without
`MATERIALIZED` the production query was slower: `eight-all` went from
8,260 µs to 12,332 µs. Round 2 accepts the CTE with `MATERIALIZED`.
The rows are the same and the latency is better.

| Measure | Result |
| --- | --- |
| Comparisons of the ranking query, old SQL against new SQL | 22,000, 0 differences |
| Time of the new SQL, divided by the time of the old SQL. In process, median of 1,500 catalogs. | 0.763 with `MATERIALIZED`: faster in 1,427 catalogs, slower in 73. 1.027 without `MATERIALIZED`: faster in 303, slower in 1,183. |
| The same measure with the roles reversed: time of the old SQL, divided by the time of the new SQL | 1.309 against the CTE with `MATERIALIZED`: slower in 1,405 catalogs, faster in 92. 1.342 against the CTE without `MATERIALIZED`. |
| Ranking benchmark on the final binary, table of offered targets | identical to round 1 |

The comparison program is `/tmp/wal-scratch/sqlbench`. It compares the
rows of the query on 4,000 random catalogs (16,000 comparisons) and on
1,500 other catalogs (6,000 comparisons). Each comparison runs the query
with the limits 12, 0, 3 and 40.

The ranking benchmark reads `sql/skills.sql` from the root of its source
tree and passes the text to the binary. To compare the two SQL texts, I
ran the benchmark of `4932c2d` from a copy of that commit, and the
benchmark of the working tree. Both ran with the `benchmark` feature.
The old benchmark ran 2 times on the base build and 2 times on the
final build. The new benchmark ran 3 times on the final build and 1
time on the base build. The 8 runs were from 08:23 to 08:27 UTC on
2026-12-18. The table shows the range of the 4 medians for each query,
in microseconds. `-12` is the query with the first 12 terms. `-all` is
the query with all terms.

| Query of the benchmark | Old SQL | New SQL |
| --- | ---: | ---: |
| `eight-all`. This is the order of `sql/skills.sql`. | 8,210 to 8,430 | 6,798 to 6,857 |
| `eight-12` | 3,921 to 4,062 | 2,618 to 2,665 |
| `matched-all` | 8,195 to 8,417 | 6,802 to 6,846 |
| `matched-12` | 3,925 to 4,069 | 2,620 to 2,679 |
| `alphabetical-all` | 2,490 to 2,555 | 6,813 to 6,876 |
| `alphabetical-12` | 1,884 to 1,940 | 2,625 to 2,674 |
| `bm25-all` | 869 to 891 | 868 to 915 |
| `bm25-12` | 539 to 543 | 541 to 584 |
| Index build of `bm25` | 592 to 603 | 576 to 584 |

The production query `eight-all` takes 18 percent less time. The query
with 12 terms takes 34 percent less time. `bm25` does not use the CTE.
`bm25-12` has the same time: 539 to 543 µs against 541 to 545 µs. The
median of `bm25-all` is 884 µs with the old SQL and 899 µs with the new
SQL.

`matched` and `alphabetical` are orders that the runtime used before
December 13, 2026. The benchmark replays them to compare the quality.
The runtime does not run them. `alphabetical` does not order by `hits`.
In the new benchmark, the two orders read the columns `named` and
`hits` of the CTE. The old SQL evaluated the terms of a row only until
one term matched. The CTE computes the complete count `hits` for each
row of the catalog. The cost grows with the terms. For this reason
`alphabetical-all` takes 2.7 times the time of the old SQL. I accept
this cost for a query that only the benchmark runs.

The two builds give the same time for the same SQL text. The base build
ran the new benchmark 3 times. Its run at 08:23 UTC agrees with the
final build within 0.3 percent for the 6 queries of `eight`, `matched`
and `alphabetical`. `bm25-all` is faster (868 against 899 µs) and
`bm25-12` is slower (584 against 541 to 545 µs). Its run at 09:44 UTC
agrees within 0.7 percent for each query. Its run at 09:43 UTC is
slower in 4 queries: `eight-all` takes 7,966 µs and `bm25-all` 1,011
µs. The final build ran 5 times, from 08:23 to 09:44 UTC. `bm25-12`
takes 541 to 545 µs in each run.

## Proofs

Every comparison uses the build of `4932c2d` as the old side. The final
binary has the sha256
`6285f7c7544b54838cf0755ecc0cd26a6b56150fee5c3bf4ee27c8bcbeb0a899`.

Three proofs of round 1 cover code that changed in round 2. I ran each
one again on the final source.

- The compiler differential (Option B) makes a plan for each of
  5,298 programs. For each plan it runs the kernel of the base
  parsers and the kernel of the final `compile.rs` on 270 arrays. It
  runs each scalar kernel on 33 scalars. It compares the output, the
  exit code and the text of a trap: 1,509,990 runs, 0 differences.
- The full Tier-2 differential has 44,284 records. 5,586 differ in the
  text of D6 only. Each other record is identical.
- The HTML extraction of `sources.rs` returns the same text for each of
  66,824 documents: 14,544,142 bytes on both builds. The 29 scripted
  scenarios of `sources::search` did not run again. `search` did not
  change in round 2.

Each driver compares the build of `4932c2d` with the final binary. The
log of the battery is `/tmp/wal-scratch/final4-all.log`. The battery ran
from 07:59 to 08:18 UTC on 2026-12-18 on the final binary. The binary
is from the build of 07:52 UTC. The last change of the source is from
07:49 UTC (`src/wasm/vfs.rs`).

| Driver | Compares | Result on the final binary |
| --- | --- | --- |
| `local_diff` | 18 scenarios of local files | 0 differences |
| `sbx_diff` | 8 sandbox scenarios | 0 differences |
| `owner_diff` | 55, 18 and 288 records of owner commands | 32 differences. 31 are rows of the dropped index `_team_sources`. 1 is a transcript that the old build printed before an error (round 1). |
| `ws_diff` | 17 workspace commands | 1 difference: `walnut info` reports 598,016 bytes instead of 602,112. |
| `xlsx_diff` | 8,540 serial values | 0 differences |
| `sched_diff` | 85 records, 8 states, 797 rows | 0 differences. The NULL-agent scenario differs as intended (`schedule-null-agent`). |
| `webhook_tls_diff` | local TLS webhooks | identical rows. Only the temporary path and the port differ. |
| `term_diff` | 62 records through a pty | 0 differences. The control against itself also has 0. |
| `branch_diff` | 11 scenarios | 39 differences, each one intended: 21 rows of the dropped index `_team_sources`, 2 rows of the diff listing, 4 grant-rule texts, 3 workspace sizes (630,784 → 626,688 two times and 602,112 → 598,016), 9 rows of a kept guest directory in the race scenario. |
| `cpython_diff` | 17 scenarios, 1,171 records | 31 records in 12 scenarios. 18 records in 6 scenarios are the journal rows of refused effects and the replay report (D7, D10). 13 records in 6 scenarios are the kept guest directories: the `mkdirs` count of `wasi_fs_commit`, the directory rows, and shifted `_undo` rows (new 3). |
| `cpython_install` | 24 install records and 32 error records | 5 differences. A bad archive keeps the old runtime (D1). The error records have 0 differences. |
| `r2_mcpjson` | 21 MCP cases | 4 differences in the stored text (key order of `env` and `headers`). 0 differences in parsed values and in errors. |
| `r2_b3diff` | 59 fetch URLs and 59 webhook URLs in 6 scenarios | 0 differences |
| `r2_fetchdiff` | 70 source URLs in a turn | 57 identical. 13 differ in the error text (`sources-url-errors`). |
| `fx_top` | 41 records of guest effects and their journal rows | 18 identical. 23 differ, each one intended: 15 traps show their cause (D5). `fx-outbox2.wat` exits with code 1 because its request has two shapes (D12). `sql_exec` of `DROP TABLE fx` works with the grant, then `CREATE TABLE fx` works (new 1, 2 records). `fs_read` of `/` answers `path is a directory: /`. The journal query has rows of refused effects and no NUL bytes (D9, D10). The `outbox` query has 1 row instead of 2 (D12). `fs_entries` and `_wasm_branches` differ in the time and the generated id only. |
| `wcr` | 43 records of `wasm compile`, `wasm run` and `wasm replay` | 6 differences: the size and the digest of two new artifacts (round 1), the text of D6, the cause of a trap (D5, 2 records), and the replay report (D7). |
| `bench_diff` | 11 cases of the benchmark mode, with the feature build on each side | 0 differences |
| `r2_br` | 10 branch scenarios of key shapes, collations and modes | The 10 scenarios differ. D2: the branch changes `t` only. The base build refuses the diff and the commit when a table with a NOCASE key (`d2a`), a REAL key (`d2c`) or a column named `rowid` (`d2d`) is also in the workspace. The final build commits, and `t` has 2 rows. In `d2b` the branch changes that table. The commit is refused on both builds. Only the diff differs. D3: the commit of a change to an fts5 table fails on the base build in `d3a`, `d3b`, `d3c` and `d3e`, and passes on the final build. `d3d` commits on both builds, with 5 and 8 SQL operations. new 4: the diff lists `/a.txt` in `fs_changed` on the final build only. |
| `r2_br2` | 31 branch scenarios with fts5, rtree and dropped tables | Each public table of the workspace has the expected state after the commit, in 31 of 31 scenarios on the final binary. On the base build, 16 scenarios differ (`f1` to `f11`, `f19`, `f20`, `u1`, `u7`, `u8`) and 15 are the same. |

The other proofs ran again on the final binary after the battery.

| Proof | Result on the final binary |
| --- | --- |
| `fetchsim`, 36 HTTP requests through a local shim | 28 URLs on the success path: 28 the same, 0 different. The order and the headers of the requests are the same. No connection to a public address. |
| `fact-rt`, 8 REAL values through `peers share` and `team accept` | The peer stores the same values on both builds: `0.00005`, `1e15`, `1e16`, `1.5e-7`, `-2.5e-20`, `123456789.125`, `1.0` and `-0.0`. The text of 4 values differs: the exponent form of 3 values, and `0.0` against `-0.0`. Python parses each text to the same float. |
| `r2_sqlcheck` | `budget`: 20,000 random workspaces, 0 differences. `learn`: 20,000 random workspaces, 0 differences, 32,929 results that are not empty. |
| `branch_keys` | 6 of 6 checks on the base build and on the final binary. |
| `mcp` | 33 of 33 checks, with the feature build of the final code. |
| Small Tier-2 probe of the audit, `tier2.py` | 616 records. 441 are identical. 132 traps show their cause now (D5): 117 `unreachable` and 15 `integer divide by zero`. 11 records have the text of D6. 32 records have another digest of a new artifact (round 1). The classes are the same on both builds: 461 pass and 155 fail. The control compares the base build with the record of the audit of 2026-12-17: 616 records, 0 differences. |
| Full Tier-2 differential, `tier2diff.py` | 44,284 records: 1,005 compiles and 43,279 runs. 925 kernels compile on both builds and 80 fail on both. 5,586 records differ in the text of D6 only. 23,083 records pass on both builds, 14,765 trap on both and 6,436 fail on both. |
| `fast_req` corpus | Two corpora with 62,088 and 40,000 generated HTTP requests. 9,995 and 661 parse on both builds. The outputs are identical. |
| `flat` corpus | 39,995 strings with Unicode whitespace. `local::flat` returns the same text as the old expression. |

## Observations of round 1: fixed or intended

| Observation of round 1 | Status | Reason or proof |
| --- | --- | --- |
| `DROP TABLE` fails in workspace SQL. `CREATE TRIGGER`, `SAVEPOINT`, `BEGIN` and `ANALYZE` are also denied. | Fixed and intended | `DROP TABLE` works with the grant. Transaction control and a trigger are documented denials ([`docs/index.html`](../docs/index.html), the section of workspace SQL). `ANALYZE` writes `sqlite_stat1` and changes the query plans of Walnut. The owner can run it with `walnut sql`. Each denial has its own text now. |
| An effect is journaled before the host writes the response into guest memory. | Intended | The effect and its row are one transaction. The replay repeats the same failure with a buffer that is too small. |
| The installed WASI Python has no `sqlite3` module. | Intended | Workspace SQL goes only through the sandboxed and journaled `sql` effect. |
| `fs rm` keeps the blobs. | Intended | An undo row can reference a blob. `reclaimable` of `fs gc` is the safety net for a blob without entry and without undo row. |
| `fs_write` and `fs_delete` are allowed in each kernel that is not a replay. | Intended | The README documents the operations. Each write is journaled and `walnut undo` undoes it. |
| A turn id is the `_log` row id of the user row. | Intended | The id is unique and monotonic. It is an identity, not a sequence. |
| Workspace SQL can `UPDATE _log`. | Intended | `walnut sql` is the direct access of the owner outside the sandbox. A turn and a guest are refused: `cannot write protected table _log`. An owner edit that changes a record makes the replay fail. That is the correct integrity check. `guest-sql-protected` pins the refusal of a guest and of a turn. |
| `readfile()` is not a Walnut SQL function. | Intended | `readfile()` is a function of the `sqlite3` shell. `walnut import PATH` and `fs import` load files. |
| `wasm run` of a skill without an artifact prints `Query returned no rows`. | Fixed | D6, `wasm-cli` |
| A replay of a failed `wasm exec` prints the trap text without a prefix. | Fixed | D7 |
| Each `wasm exec` writes 6 rows to `_log` in the session `wasm-cli`. | Intended | An exec is a complete journaled turn. The replay needs each row. |
| A branch commit fails with `no such table: ft2_config` when the branch drops an fts5 table. | Fixed | D3 |
| `wasm branch diff` lists a path in `fs_changed` only when its blob changes. | Fixed | new 4 |
| `os.symlink` gives `PermissionError: [Errno 63]`. A missing parent directory gives `FileNotFoundError: [Errno 44]`. | Intended | The file store is content-addressed and has no symbolic link. A link target can leave the sandbox. Python does not create a missing parent directory. |
| `wasm replay` of a call that changed state fails on the second run. | Intended | A replay runs with a read-only workspace. A call that creates or removes a file fails or differs. `wasm-replay-failed` pins the report. |
| A guest effect `host_call` with empty arguments writes a pending row and then fails. | Fixed | One row: `missing host_call operation`. `wasm-effects` |
| A request with a length larger than its data is stored with trailing NUL bytes. | Fixed | D9 |
| In a turn without grants, a denied guest effect leaves no row in `_wasm_effects`. | Fixed | D10 |
| `fs_list` of a missing path answers `[]`. `fs_read` of `/` answers `file not found: /`. | Partly fixed | `fs_list` is the same as `walnut fs ls /nope`: an empty table. `fs_read` of `/` gives `path is a directory: /`. `fs-commands` |
| `wasm exec wat` and `wasm run` accept `inf` and `nan`, then fail with `WASM returned non-finite float`. | Intended | SQLite has no `inf` or `nan`. The text names the cause. |
| A failed `install-cpython` destroys a good runtime. | Fixed | D1 |
| `fs rm -r` without a path prints `removed 0 entries`. | Fixed | D8 |
| The effect ABI has two request shapes. | Fixed | D12 |
| `wasm compile` uses the `python` section when a skill has a `python` section and a `reads` section. | Fixed | new 2 |
| `REINDEX`, `PRAGMA user_version=…` and `ATTACH` are denied. `CREATE TEMP TABLE` gives `cannot write protected table sqlite_temp_master`. `VACUUM` gives `cannot VACUUM from within a transaction`. | Intended | These statements change the schema or the files of the workspace. They are outside of the undo cover. |
| An effect with a sequence number above `MAX_EFFECTS` and an invalid-JSON request leave no row. | Intended | The kernel stops before the effect runs. There is no effect to journal. |
| The kernel records a `wasi_fs_commit` effect after a WASI run. | Intended | The record holds the diff of the file system: `writes`, `deletes` and `mkdirs`. The replay needs it. |
| A WASI path with a wrong length gives errno 28. | Intended | wasmtime-wasi reads the bytes at the pointer. A wrong length is an invalid path. |

## Incident with the default workspace

The [lesson of 2026-12-16](../learnings.md) says that each call of a
development build needs `WALNUT_DB` and `HOME`. I did not apply it.

On 2026-12-17 at 23:48:18 UTC I ran `branch-before wasm --help` and
five `wasm branch` commands without these variables. `wasm --help` is
not a help flag. The build opened `/home/agent/.walnut.db`. It upgraded
the workspace from schema 18 to 20. The installed build at
`~/.local/bin/walnut` does not know schema 20.

The upgrade added the column `_usage.cache_write_tokens`, 4 rows to
`skills` and 2 rows to `_skill_seeds`. No process had the file open. No
worker is scheduled.

I restored the managed backup that the upgrade wrote. The restored file
has the bytes before the command: schema 18, `integrity_check` is ok,
sha256 `d48f21673cc034ad1391258f4547448fdeecc5aa3e182d4ca68f2e9b7c0cae72`,
3,268,608 bytes. Only the modification time differs. I removed the
`-wal` and `-shm` side files and my temporary copy. The four older
backups in `~/.walnut.db.backups/` are there.

In round 2 I did not open this file. The sha256 is the same at the end
of round 2.

## Real model calls and network traffic from the proofs

The shell of this session has `OPENAI_API_KEY`. A build calls
`https://api.openai.com/v1` when `OPENAI_BASE_URL` is not set. Three
proof drivers of round 1 ran model turns with that key. I did not plan
these calls.

| Driver | Command | Runs | Requests |
| --- | --- | ---: | ---: |
| `sched_explore.sh` | `worker --once` with three due schedules | 1 | 14. 22,822 input tokens and 757 output tokens. |
| `ws_diff.py` | `chat hello` | 5 | 20. 10 route calls and 10 model calls. About 12,200 input tokens. |
| `xlsx_diff.py` | `run --attach` with three workbooks | 10 | 20 turns. The count of requests is not recorded. |

Each call sent the system prompt and the seeds of a new empty workspace.
It also sent my test prompts and three workbooks with generated data. No
workspace of the user was open. The calls used the key and the quota of
the user.

Round 2 had three more incidents.

- A command blocked on the standard input. I ran `walnut sources --help`
  with a scratch `WALNUT_DB` and `HOME`, but without input redirection.
  `sources` is not a command. The build read the text as a chat prompt
  and waited on the standard input for 120 seconds. I stopped it. It
  stopped before it opened a workspace. No model call was made.
- One connection to a public address. I chained a test of a network shim
  with `;` after a compile step that failed. The test ran without the
  shim. Python opened one TCP connection to `8.8.8.8:53` and closed it.
  It sent no data. It also made two lookups of reserved names:
  `name.invalid` and `probe.invalid`.
- One build command had no offline prefix. It was a `cargo build` and
  `cargo fmt`. No binary started. No network traffic was made.

The rest of round 2 had no incident. The harness of the compiler
differential was in `src/wasm/compile.rs` of the working tree for about
one minute. A build of the tree failed with `E0432` because the base
parsers need `wasm-encoder`. I removed the harness and ran it in a
scratch copy of the tree. The file has the content of the final source.

Each driver copied the environment and set `HOME` and `WALNUT_DB`.
`ws_diff.py` and `xlsx_diff.py` use the stub provider of the smoke suite
now. I set `OPENAI_API_KEY=offline` and
`OPENAI_BASE_URL=http://127.0.0.1:1` in each command that starts a
build or a binary. Each ad-hoc call reads its input from `/dev/null`.
The shim test checks that the shim exists and that the child process
loaded it. I checked each script in the scratch directory and each
recorded command of the session. Each one uses the stub or does not
start a turn.

## Final verification

I ran the four commands of `AGENTS.md` at 09:02 and 09:03 UTC on
2026-12-18. The last change of the source before them is the restore of
the content of `src/wasm/compile.rs` at 08:40 UTC. I also ran clippy for
the `benchmark` feature. The smoke suite ran from 09:25 to 09:28 UTC.
I ran the four commands again from 10:05 to 10:07 UTC. The result is
the same.

`target/ci` was built again completely from 20:39 to 20:41 UTC on
2026-12-18. This session did not start that build. No source, SQL or
case file changed. The new binary has the sha256
`f8f614ae758a2ae1b0f1f67f6a76f563806fa8f491af3077cae5188fc872f2cc`.
It is not the binary of the proofs. I ran the smoke suite on it on
2026-12-19 at 08:47 UTC: 93 of 93 cases pass. A copy of the binary of
the proofs is `/tmp/wal-scratch/final4`.

| Command | Result |
| --- | --- |
| `cargo fmt --check` | no output |
| `cargo clippy --profile ci --locked --all-features -- -D warnings` | no warning |
| `cargo clippy --profile ci --locked --features benchmark --target-dir /tmp/wal-scratch/target-bench2 -- -D warnings` | no warning |
| `cargo build --profile ci --locked` | `target/ci/walnut` has the sha256 `6285f7c7544b54838cf0755ecc0cd26a6b56150fee5c3bf4ee27c8bcbeb0a899`. It is the binary of each proof. |
| `python3 smoke/run.py --bin target/ci/walnut` | 93 of 93 cases pass |
| `python3 smoke/run.py --bin /tmp/wal-scratch/head-ref` | 67 of 93 cases pass |

`head-ref` is the build of `4932c2d` with the sha256
`e7857b237da65f8a488742453400e5d2130a9c9adfd8a2cae4193b200ce5dcb0`.
The 26 cases that fail on it are new or changed. Each one
fails for the defect or the change that it pins:

| Case | Why the base build fails |
| --- | --- |
| `branch-commit-fs` | new 4. The diff did not list a change of the size. |
| `branch-commit-turn` | D10, D11 and new 1. No journal row. `DROP TABLE` failed with the grant. |
| `branch-diff-mode` | D3 and new 4. The commit failed on an fts5 table. The diff did not list a change of the mode. |
| `branch-effect-turn` | D11. In-turn branch effects had no journal row. |
| `branch-exec-lease` | B2. The lease stayed active after an error. |
| `branch-merge-unkeyed` | D2. A commit failed when the branch did not change the table. |
| `branch-merge-virtual` | D3. The commit failed on an fts5 table of the branch. |
| `branch-race-turn` | extra. The clone inherited the lease row: `session busy`. |
| `fs-commands` | D8. `fs rm -r` without a path printed `removed 0 entries`. |
| `fs-guest-dir` | new 3. An empty directory of a guest was lost. |
| `guest-sql-ddl` | new 1. `DROP TABLE` failed with the grant. |
| `install-keeps-runtime` | D1. A bad archive destroyed the runtime. |
| `install-stops-daemon` | D1. The daemon stayed active and a bad archive destroyed the runtime. |
| `mcp-oauth` | B1. A second metadata GET. |
| `mcp-oauth-metadata` | B1. A second metadata GET. |
| `peers-share-accept` | Round 1. The format of a shared REAL value. |
| `replay-non-text-operation` | Item 30. The replay wrote `error: replay cannot dispatch requests`. |
| `schedule-null-agent` | Round 1. The NULL-agent schedule failed the tick. |
| `sources-url-errors` | Item 24. The old error texts of an invalid URL. |
| `team-cancel-task` | Round 1. The in-turn `cancel_task` error text. |
| `team-lazy-schedule` | Round 1. A read-only team command created the schedule tables. |
| `wasm-cli` | D6, D7 and new 2. `Query returned no rows`, the replay report, the order of `wasm compile`. |
| `wasm-effect-refused` | D5, D9, D10 and D12. No cause, NUL bytes, no journal row, two request shapes. |
| `wasm-effects` | D10. A denied effect left no row. |
| `wasm-exec-errors` | D5. A trap had no cause. |
| `wasm-replay-failed` | D7. The replay of a failed call had no prefix. |

## Open questions

- The owner has no `fs mkdir`. A directory is implied by a file, or a
  guest creates it.
- The installed build at `~/.local/bin/walnut` does not know schema 20.
  The working tree is newer than that build.
- The user workspace is at schema 18. A build of this tree upgrades it
  to schema 20 when it opens the workspace.
