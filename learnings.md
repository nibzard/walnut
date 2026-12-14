# Walnut learnings

- 2026-12-14. Fixed the 15 findings in `walnut-codebase-review.md`.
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
  Schema version 11 adds the `_soul_v2` claim. It replaces the soul only
  when the table holds exactly the old default text, so edited souls stay.
- 2026-12-14. The [artifacts skill](sql/seeds.json) told the model to give
  only the saved ID, so Walnut suggested `walnut export 3` without a path.
  The command failed with "invalid artifact arguments". The skill now names
  `walnut export ID PATH`, and [artifact.rs](src/artifact.rs) prints usage.
  Schema version 10 replaces the unedited old skill body by its hash.
  Seeds run only when `user_version` rises, so a seed edit without a bump
  does not reach existing workspaces. Saving and exporting one report took
  23 calls and about 250k tokens. That procedure is a candidate for a skill.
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
- 2026-12-11. SQLite can hold Walnut's work, helper definitions, and pending
  jobs. Use a host timer for wakeups and keep network calls outside write
  transactions. Add checked lease renewal and claim generations before
  running competing workers.
  [SQLite runtime research](notes/sqlite-runtime.md)
- 2026-12-11. The scheduler coalesces missed fixed intervals and reuses the
  existing session lease. A stopped scheduled turn resumed with one committed
  SQL effect in a local smoke run with a stub model.
  [Systemd adapter](adapters/systemd/README.md)
- 2026-12-11. Live OpenAI runs saved a cited brief with source IDs and
  produced spreadsheet totals of 92, a versioned SQL helper, a chart, and an
  exported Markdown artifact. A single routing comparison produced the same
  totals both ways, so it does not establish a general latency benefit.
- 2026-12-11. A reopened database retained an agent's paused turn and resumed
  it once. Weekly 09:00 scheduling in Europe/Zagreb kept its local time
  through the spring offset change. A SQLite backup passed an integrity check.
- 2026-12-12. Adopted OAK for project memory. Start at the
  [knowledge index](knowledge/index.md). The root agent instructions are
  pending user approval.
- 2026-12-12. The user approved the project agent instructions. See
  [AGENTS.md](AGENTS.md) for the OAK entry.
- 2026-12-12. The CLI continues the latest interactive conversation in the
  same database. Start a separate conversation with `--new`. The model receives
  one `exec` tool. SQL runs in the workspace, and Lua runs in a bounded subprocess.
- 2026-12-12. [Agent SQL](walnut/agent.py) runs a batch under one savepoint.
  Refresh undo triggers between schema changes and later writes. Reopening a
  temporary database preserved the final result and trigger writes. A denied
  update rolled back a preceding insert. A failed deferred constraint at commit
  now leaves the [store](walnut/db.py) outside the transaction.
- 2026-12-12. [Starter skills](walnut/skills.py) use the existing skills
  table and recall index. The [store](walnut/db.py) tracks installation
  separately so edits and deletions survive reopening. A scripted model
  discovered a helper skill, ran its Lua examples, saved a new skill, and
  found it through recall. Live model selection remains unmeasured.
- 2026-12-12. [Luna decisions](walnut/decisions.py) reuse matching answers.
  A live agent found the skill and classified two rows. A simulated crash
  and reopen preserved the input snapshot and skipped the completed row.
  One arithmetic comparison favored fixed effort for latency. See the
  [measurements](notes/sqlite-runtime.md#luna-and-sqlite-on-2026-12-12).
- 2026-12-12. New workspaces omit the dedicated memory, user, task, recall,
  and helper schemas. Automatic reflection is retired. Existing tables
  remain. Verified that migration preserved an edited skill, a task and
  an old helper query. See [the diagrams](knowledge/architecture.md).
- 2026-12-12. In a synthetic single turn with 50 results of 8,000 characters,
  [compaction](walnut/agent.py) kept all results and added the summary.
  [Batch decisions](walnut/decisions.py) took 2.54 seconds for 100 simulated
  25 ms calls. Twelve workers took 0.23 seconds for calls alone. Actual
  provider limits and end-to-end speedup remain unmeasured.
- 2026-12-12. [Parallel decisions and prompt caching](notes/sqlite-runtime.md#parallel-decisions-skills-and-caching-on-2026-12-12)
  measured 2.55 s versus 0.24 s on simulated calls and about 95% cached
  input on two long live follow-ups. Keep the session prefix stable. Wait
  for a group of Luna calls before committing answers. Routing now reuses
  matching decisions across sessions.
- 2026-12-12. Compaction retains the request and a summary across completed
  tool calls. Keep full results in the journal. Executable skills pin their
  source in _skill_runs. Distinguish execution success from task quality
  with explicit checks in SQL.
- 2026-12-12. [Terminal chat](walnut/terminal.py) uses a separate completion
  binding for libedit. Verified Tab completion, multiline input, session
  switching, and narrow tables in a terminal. [Agent mode](walnut/run.py)
  returned one JSON line per invocation. A live subprocess recovered the
  same turn after a missing key, retained follow-up context, and returned
  an artifact ID. Checked exit codes 0 through 4. Agent conversations
  share workspace data unless the caller selects another database.
- 2026-12-12. [Journal indexes](walnut/db.py) speed up two reads in the
  [agent loop](walnut/agent.py). On a temporary database with 10,000 rows
  in one session, reading five rows for the latest turn took 25 µs versus
  1,284 µs. A missing summary took 1.5 µs versus 2,361 µs. These are medians
  of five batches of 30 reads. The indexes added 32 pages. Reopening the
  database preserved results. The effect on write latency is unknown.
- 2026-12-12. Rewrote the [README](README.md) from a quick start to a
  reference. Subcommands other than `run` and `schedule` do not parse
  `--help`. `secret --help` and `undo --help` fail, `import --help` looks
  for a file named `--help`, and `deliver --help` sends queued webhooks.
- 2026-12-12. [Local reads](walnut/local.py) use the existing Lua
  request path. [The agent](walnut/agent.py) checks both the journal and
  the turn it started. A new process can have a different working folder.
  A temporary workspace check confirmed that a resumed turn cannot read
  files, even when the new process has `--allow-local`.
- 2026-12-12. Added `examples/` with CSV, XLSX, Markdown, text, and JSON
  files for manual tests. All five import into a temporary database, and
  the two expense tables hold the same 47 rows and 10,195.15 EUR total.
  The [workspace](walnut/workspace.py) reads an XLSX formula result only
  from the cached value, so a workbook from openpyxl loads NULL there.
  Date cells load as text with a midnight time. An empty cell loads as
  empty text from CSV and as NULL from XLSX. A sheet that starts with a
  title row narrower than its data fails the full workbook import. Model
  answers on these files are not checked.
- 2026-12-12. [Chat recall](walnut/recall.py) indexes completed human
  chats in SQLite FTS5. A live run saved a report preference and skill.
  Another chat found the preference and an earlier source lookup. A later
  chat read the skill and produced three bullets. The first three turns
  used 10 model calls, 7,872 input tokens, 421 output tokens, and 11.87
  seconds of model time. Luna used three calls and 1.16 seconds. This
  sample cannot establish a speed or quality improvement.
- 2026-12-12. The [worker](walnut/cli.py) ran a recurring job twice.
  The second job received the first answer. A separate queued job counted
  15 skills, matching the database query. [Reviewed actions](walnut/agent.py)
  record approval before execution. If interrupted, inspect the outcome
  because SQLite cannot roll back a local command or edit.
- 2026-12-12. [Plain chat](walnut/terminal.py) previously required a
  restart for local access. A live chat now lists examples and summarizes
  meeting notes after one read approval. Git required a separate approval.
  A new chat asked again. Declining left local reads off.
- 2026-12-12. [Chat completion](walnut/terminal.py) uses the command
  list for both help and live suggestions. A terminal check completed
  `/per` and `/skill prog`. [Turn permissions](walnut/agent.py) derive
  destructive access from `--yolo` only for newly started turns. A second
  agent could not resume that access in a temporary workspace.
- 2026-12-12. The [clock](walnut/clock.py) refreshes for each main
  model call. Request timestamps in the journal anchor delays and date
  lookups across pauses. A live 15-minute schedule had a due time 900
  seconds after the request to whole-second precision. Zagreb checks for
  March 29 and October 25, 2026 covered 23 and 25 hours respectively.
- 2026-12-12. [Luna routing and batching](notes/luna-routing.md) compared
  six requests on fresh databases. The final routed pass needed eight
  main calls and seven Luna calls. Fixed low effort finished faster with
  nine main calls. Both returned the six expected answers. The main model
  can send several questions to Luna together. The runtime keeps approval
  checks independent of model judgments.
- 2026-12-12. [Team measurements](notes/team-benchmark.md) confirmed
  overlapping workers and a verifier that waited for both. One agent
  solved the sample expense task faster. Use the same SQLite file for
  trusted collaborators. [Local peers](walnut/peers.py) pull only through
  reciprocal links. Each receiver records an origin before applying an
  item in the same transaction. An acknowledgment can arrive later.
- 2026-12-12. The [team queue](walnut/team.py) must settle dependent
  tasks even when all workers fail. A shared limit from a skill example
  stopped three expense workers and left the verifier queued. Replayed
  recovery in memory with a simulated parent and reproduced exhaustion
  in a temporary database. Both cleared the pending waits. The
  [team skill](walnut/skills.py) now uses configured limits by default.
- 2026-12-12. [Team limits](knowledge/teams.md) apply across child
  requests. The live expense analysis and independent verification
  finished with four completed tasks and 60,110 child tokens. New teams
  default to no cumulative token or time limit. The configured model
  endpoint returned no context size. Verified [compaction](walnut/agent.py)
  with simulated overflow and a configured threshold. A single estimated
  rate converts an optional cost limit into a token limit.
- 2026-12-12. The [roadmap audit](notes/roadmap-audit.md) measured its
  usage before generating the final reply. A runtime footer can include
  that call and distinguish cached input from other tokens.
- 2026-12-12. [Team research](knowledge/teams.md) now records direct
  read grants against the directory identity. A simulated team without
  permission captured no sources. The approved offline team read sources
  independently. A 42-column chat displayed assignments and a footer
  including the final model call. Two completed turns with the same
  eligible query produced a reusable read-only skill.
- 2026-12-12. The [roadmap experiment](notes/roadmap-audit.md) uses a
  fresh process and database per arm. Synthetic runs check isolation and
  reporting. Score actual answers separately from successful execution.
- 2026-12-12. In the [live roadmap pair](notes/roadmap-audit.md),
  four completed assignments did not guarantee a final team answer.
  The broker hit its 100-request limit during parent synthesis. The
  final failed trial JSON lacked the usage visible during execution.
- 2026-12-12. [Eight live coordination trials](notes/coordination-benchmark.md)
  showed that natural delegation stayed solo on a two-file audit. Both
  requested teams hit the benchmark call limit. A separate batch read
  exposed a continuation offset that skips text after truncation.
- 2026-12-12. [Team research](notes/team-research.md) found no first-call
  worker cache hits in the short parallel case. Keep session keys separate.
  Journal new source references before appending the live clock. A simulated
  provider interruption preserved pending mail across resume. The live
  consultation smoke check recorded one tool-free call.
- 2026-12-12. [File pagination](walnut/local.py) now measures the encoded
  output before assigning a byte offset. Two 24,003-byte UTF-8 files with
  escapes round-tripped exactly in one series of batched reads.
- 2026-12-12. A [scheduling query check](notes/simplification-review.md)
  matched the current per-turn checks for a fixed snapshot. Check all tasks
  for the turn. One finished task can coexist with a running task.
- 2026-12-12. [Dispatch checks](notes/simplification-review.md) confirmed
  that preparation errors can skip the savepoint. Keep the transaction
  that checks the lease and records the result.
- 2026-12-12. The [audit review](notes/audit-performance.md) found that
  a worker counted earlier teams. Scope usage to the budget and parent
  turn. Check when tasks enter the queue before estimating scheduler gains.
- 2026-12-12. The chat selector needs `prompt_toolkit.shortcuts.choice`.
  Version 3.0.50 lacks it. Version 3.0.53 passed the terminal check.
  A local server verified that the next reply uses the selected model
  and fixed effort. Resolve slash prefixes after submission so Enter
  works before the completion menu opens.
- 2026-12-12. The configured models endpoint returned 94 IDs. Filtering
  for general GPT variants before sorting by numeric version left three
  choices across versions 6.3 and 6.2. Luna handles decisions separately.
- 2026-12-12. A global version cutoff hid Terra and Luna. Keeping two
  versions per family yielded 16 choices from the live list. Listing a
  model does not verify its support for chat tools or reasoning effort.
- 2026-12-12. The [Decisions review](notes/sqlite-runtime.md) confirmed
  mixed question types work. Check each answer for refusal before reading
  its fields so a refusal cannot discard other answers.
- 2026-12-12. [Luna checks](notes/sqlite-runtime.md) found that a wrong
  value can distract from a missing deliverable. Ask about presence and
  correctness separately. Keep shared evidence identical across questions.
  The live endpoint reused 1,523 tokens without an explicit cache key.

- 2026-12-12. Use the current outbox row to preserve success and check
  the retry limit when attempts overlap. The [bounded checks](notes/formal-verification.md)
  reproduce both old failures. Receivers still need to deduplicate retries.
- 2026-12-12. [Startup and audit measurements](notes/audit-performance.md)
  show that deferred imports cut about 58 ms from help and piped SQL.
  Four focused searches took fewer calls in one batch. The editable
  `performance_audit` skill reduced solo errors in one comparison, but
  the solo audit took longer. Use a distinct skill name for each seed.
- 2026-12-12. [Everyday evaluation](notes/everyday-evaluation.md) found
  that file-only context guidance eliminated errors on the multi-file
  lookup in three runs. Tool output still grew across the five tasks.
  Count verification as one delegate when explaining team size.
- 2026-12-12. For a single session, filter the journal before aggregating
  open turns. The existing index supports this query. The [general review](notes/simplification-review.md#general-review-on-2026-12-12)
  records the comparison and repeated schema checks during agent retirement.
- 2026-12-12. [45 output trials](notes/tool-output.md) preserved the
  requested facts. Optional read controls cut output by 26.1% but saved
  only 3.0% of uncached input. Keep the variants in the benchmark.
  Check calls and uncached input before adopting smaller tool responses.
- 2026-12-12. [Session and team simplifications](notes/simplification-review.md#implementation-checks-on-2026-12-12)
  share the open turn query and reuse one schedule store during retirement.
  SQLite applied the session filter through the grouped subquery.
- 2026-12-12. Removed all code comments and docstrings. Nothing read
  `__doc__`. Names now carry intent (`NAME_ARGS`, `crash_point`,
  `harness_trigger`). The [runtime invariants](knowledge/topics/sqlite-runtime.md#runtime-invariants)
  keep the design rules. Tests import `fake` and `walnut` without
  `sys.path` changes when pytest runs in the project environment.
- 2026-12-12. [Ruff settings](pyproject.toml) use the project's Python
  minimum and a 120-character line length. The first [repository checks](README.md#check-python-code)
  reported 34 lint findings and 23 files with formatting differences.
- 2026-12-12. The benchmark worker must restrict access before importing
  Walnut. Keep its late import exception local to that file. The
  [cleanup comparison](notes/simplification-review.md#python-cleanup-on-2026-12-12)
  records the offline runs and nine existing test failures.
- 2026-12-12. Turn 671 took 123 seconds. The expense totals matched the
  [claims](examples/expenses.csv). The orchestrator used 95.9 seconds of
  model time and 218,520 input tokens, including 186,411 cached tokens.
  Five workers used 12,844 uncached input tokens. Workers 13, 15, and 16
  queried workbook data. Worker 14 received invoice facts. Worker 17
  proposed report checks and placed two separate [follow-ups](examples/meeting-notes.txt)
  together. The final report correctly flagged the [invoice](examples/invoices.json)
  conflict. A matched solo run is needed to measure the benefit of delegation.
  The single-call task-list turn had no cache hits on 16,145 input tokens.
- 2026-12-12. `Agent._recent` shortens the previous answer to 1,500
  characters only for the Luna route question. The main model reads the
  full session through `Agent._history`. The usage line now shows the
  orchestrator's share of team tokens and hides a zero artifact count.
  Files that shell commands write outside the workspace are not tracked.
- 2026-12-12. The [finance case](benchmark/README.md#score-the-finance-case)
  compares solo and team runs on `examples/`. It scores 11 facts and one
  known false claim. The saved reports of turn 671 score 11. Worker 17's
  answer triggers the false-claim pattern. The sandbox cannot read
  `expenses.xlsx`, because `read_local` accepts UTF-8 text only.
- 2026-12-12. The README uses `logo.svg` at 180 pixels. Use `icon.svg` at 16 or 32
  pixels to keep the face and shell line clear. The terminal uses `◐`.
- 2026-12-12. The [Rust prototype](notes/rust-recovery.md) uses an immediate
  transaction to check the request key before writing a fact. Concurrent
  retries return the original receipt. Lean checks the decision model only.
- 2026-12-12. The [Rust parity checklist](notes/rust-parity.md) tracks the full
  command surface separately from the first recovery prototype.
- 2026-12-12. [Workspace checks](notes/rust-parity.md#workspace-checks-on-2026-12-12)
  confirmed that both runtimes can open the same SQLite database. Preserve
  skill seed markers so deleted skills stay deleted.
- 2026-12-12. [SQL recovery](notes/rust-parity.md#sql-recovery-on-2026-12-12)
  must check the journal insert count. SQLite can ignore a write without
  returning an error. Print results only after commit.
- 2026-12-12. The [model loop checks](notes/rust-parity.md#model-loop-on-2026-12-12)
  used a second SQLite connection during each model request. This checks
  writer availability and lets the fixture simulate a change of lease owner.
- 2026-12-12. [Concurrent delivery](notes/rust-parity.md#automation-on-2026-12-12)
  can send two requests for one row. Both carried the same key. Use the
  current row status when recording each response so a late failure cannot
  erase success.
- 2026-12-12. [File comparisons](notes/rust-parity.md#files-and-lua-on-2026-12-12)
  showed that csv-core skips blank records. Preserve blank rows at record
  boundaries so row positions match Python imports.
- 2026-12-12. [Decision recovery](notes/rust-parity.md#luna-and-conversation-summaries-on-2026-12-12)
  can save completed answers while slower requests are pending. A channel
  lets the SQLite owner record each response as it arrives.
- 2026-12-12. [Local tools](notes/rust-parity.md#local-tools-on-2026-12-12)
  keep approval state in the process, not in SQLite. Grant local access
  only for turns that the process started, so `resume` cannot reuse an
  earlier `--yolo`. Python trims search results with a second encoding
  that does not escape non-ASCII text. Match it when comparing outputs.
- 2026-12-12. [Public sources](notes/rust-parity.md#public-sources-on-2026-12-12)
  pin each connection to the checked address with a ureq `Resolver`. Set
  `proxy(None)`, because ureq otherwise reads proxy settings from the
  environment and resolves the proxy host. Live pages showed that named
  entities need the full HTML5 table to match Python text.
- 2026-12-12. [Team parity checks](notes/rust-parity.md#teams-on-2026-12-12)
  need one worker for exact comparisons. Parallel children change turn
  IDs, message order and which sibling evidence a child sees. SQLite
  subquery results lose their JSON type, so wrap them in `json()` inside
  `json_object`. Context values can be plain strings, so build context
  objects by JSON type.
- 2026-12-12. [Peer sync](notes/rust-parity.md#peers-on-2026-12-12)
  needs mixed-runtime runs, not only Rust against Rust. Shared bodies use
  Python JSON formatting, so a Rust peer must write `", "` separators and
  ASCII escapes for a Python peer to accept the same items.
- 2026-12-12. [Terminal checks](notes/rust-parity.md#terminal-on-2026-12-12)
  need a screen emulator. Raw PTY bytes hide what the user sees, because
  spinners redraw lines. Run the driver with `uv run --with pyte`. Count
  marker occurrences across the whole screen, not only the last lines.
  `pkill -f PATTERN` can match the shell that runs it, so stop helper
  servers by process ID.
- 2026-12-12. [Request comparisons](notes/rust-parity.md#behavior-latency-and-usage-on-2026-12-12)
  find defects that table comparisons miss. Log every model request,
  parse the JSON, normalize session IDs and times, and diff field by
  field. A quiet child session can hide a failing Luna call, because
  progress lines for `agent-` sessions go nowhere. In SQLite, an outer
  `ORDER BY` after an aggregate does not order the aggregate input.
- 2026-12-12. [Packaging checks](notes/rust-parity.md#packaging-on-2026-12-12)
  can prove that no Python is needed with `bwrap`. Bind only `/lib`,
  `/lib64`, the system library folder, time zone data and the
  executable. Rust panics on a closed stdout pipe unless the program
  restores the default `SIGPIPE` action.
- 2026-12-12. [Grants.lean](formal/lean/Grants.lean) checks the permission
  rules of `local::grants`. Anneal Profile v1 refuses string and set code
  in a complete application. See the [dependency list](notes/rust-parity.md#lean-anneal-and-trusted-dependencies-on-2026-12-12).
- 2026-12-12. A full SQLite rollback removes the savepoint and the outer
  transaction. [Recheck ownership](notes/rust-parity.md#recovery-and-compatibility-review-on-2026-12-12)
  before journaling the error. Save executable skill versions first.
- 2026-12-12. The published Anneal toolchain verified the
  [automatic approval function](formal/README.md#verify-the-automatic-approval-decision)
  without Nix. Removing the process check failed the proof.
- 2026-12-12. A [Monty suspension](notes/monty.md) resumed in another
  process using the committed host result. Verify snapshot origin and
  compatibility before restoring interpreter state.
- 2026-12-12. Compare parsed error responses and exit codes for
  [noninteractive runs](notes/rust-parity.md#release-follow-up-on-2026-12-12).
  Keep permission flags before the option delimiter. A prompt after
  `--` can contain an option name.
- 2026-12-12. [Monty](notes/monty.md) runs the native Python tool in
  the same executable. Check both the base prompt and the tool schema
  when changing the language. Run the model probe without Python on
  the worker filesystem. Use the saved source for interrupted skills.
- 2026-12-12. Preserve embedded zero bytes in [undo statements](src/undo.rs).
  SQLite's quote function truncates such text. Both runtimes can execute
  the blob literal cast to text.
- 2026-12-12. [Interruption](notes/formal-verification.md#native-interruption-model)
  has two recovery paths. Roll back interrupted SQLite work. Keep the
  approval and result for an interrupted local command to prevent replay.
- 2026-12-12. [Workbook comparisons](notes/rust-parity.md#files-and-lua-on-2026-12-12)
  showed that elapsed time needs separate handling from date serials.
  A negative duration requires floor division for its day count.
- 2026-12-12. The [HTTPS probe](notes/rust-parity.md#authenticated-https-on-2026-12-12)
  checked the host permission and the certificate name separately.
  The delivery path kept the original idempotency key.
- 2026-12-13. Compare assignment results, usage and source hashes when
  checking [native benchmark parity](benchmark/README.md#compare-the-native-and-python-runtimes).
  Concurrent workers can record the same calls in different orders.
  SQLite turn identifiers can also differ between runs.
- 2026-12-13. Save the [Monty suspension](notes/monty.md#native-suspension-checks-on-2026-12-13)
  before dispatch. Commit each SQLite effect with its host result.
  A restart can then continue the script without repeating the effect.
  An authenticated snapshot still contains readable program data.
- 2026-12-13. [Anneal](formal/README.md#verify-four-runtime-decisions)
  checked all eight inputs to each of four compiled decisions. Keep
  checking the SQLite inputs separately. A failed offline outbox item
  stayed pending through four attempts and stopped at five.
- 2026-12-13. A [private workspace trial](notes/rust-parity.md#private-workspace-trial-on-2026-12-13)
  retained all 780 existing journal entries. Compare each changed skill
  against its shipped hash when checking migration.
- 2026-12-13. All four [live finance runs](notes/finance-live.md)
  reported training totals but missed both budget differences.
  Delegation changed the number of calls and did not recover those facts.
- 2026-12-13. A [local computation probe](notes/monty.md#local-computation-and-history-on-2026-12-13)
  ran two dependent queries in one Monty call and reused the same logic
  through a SQLite skill. Preview old tool outputs only after the turn
  finishes. Include the journal query so the model can recover evidence.
- 2026-12-13. The [three-turn benchmark](notes/local-benchmark.md)
  separated computation from history size. A single SQL query and one
  Monty script each saved one model call. A follow-up that needed a
  missing reference added one call with previews. Measure retrieval
  as part of the task.
- 2026-12-13. In [two live Rust pairs](notes/finance-live.md#live-rust-prompt-comparison-on-2026-12-13)
  neither model run strategy used direct host calls. The candidate used
  more uncached input in both pairs. Check whether the runtime can read
  the required evidence. Match whole amounts to avoid awarding credit
  for a substring of a different financial value.
- 2026-12-13. A [live skill transfer](notes/monty.md#live-transfer-experiment)
  reused a model-written decoder on two fresh files with only the saved
  SQLite skill carried over. Both warm runs used fewer output tokens
  and more total tokens. Count skill lookup and training separately.
- 2026-12-13. [Skill discovery](notes/skill-discovery.md) now works with
  chat recall off. Luna selected the target twice without a name hint.
  Both times the main model wrote new code. Measure candidate retrieval,
  selection, execution and answer quality separately.
- 2026-12-13. `main` now holds both runtimes. The merge changed no file in
  `walnut/`, `tests/`, `pyproject.toml` or `uv.lock`.
- 2026-12-13. The [Python tests](tests/test_walnut.py) had 9 failures.
  One never ended: `tests/fake.py` picked the next script step by counting
  tool outputs in the model input, and compaction removes them. The fake
  now also remembers the steps it issued. Seven tests expected removed
  behavior: no `decision` row, single-statement SQL, the Luna delete guard,
  the `memory` table, and delivery without `--allow-delivery`. The Luna
  reflection test was deleted with its feature. All 29 tests pass in 5
  seconds.
- 2026-12-13. Both runtimes read `sql_timeout` as whole seconds. Python
  cast each setting to the type of its default, so `0.2` became `0` and
  every SQL call failed with `SQL timeout`. Rust cast it to an integer.
  Python now defaults to `10.0`. Rust reads the value as REAL through
  `sandbox::sql_timeout`. A fake model server at `OPENAI_BASE_URL`
  confirmed that Rust interrupts a runaway query after 0.3 seconds and
  then runs `SELECT 1`. Settings of 0 still time out every SQL call.
- 2026-12-13. Opening a workspace with `walnut-rs` rewrites each
  translatable Lua skill as a `python` section and keeps the Lua body in
  `_legacy_skills`. The Python runtime could not run those skills after
  that. It now falls back to the Lua body in `_legacy_skills`.
- 2026-12-13. `walnut config` in Python stored any text for a numeric
  setting, and every later command then failed in `Store.config()`. The
  Rust `config` command rejected fractional `sql_timeout` values. Both
  now accept only nonnegative finite numbers for numeric settings.
- 2026-12-13. Both runtimes track repeated reads by query text. In a
  Python check, thresholds of 30, 60, then 30 produced one skill fixed
  at 30. [Specializing repeated reads](notes/futamura.md)
- 2026-12-13. Rust is the only product runtime. Keep benchmark scripts
  independent of the retired Python package. Monty still runs Python
  snippets inside the Rust product.
- 2026-12-13. A learned filter must keep the changing value separate
  from its code. Record both for recovery. Check the source table before
  reuse. Matching a literal query verifies the transformation. Check task
  correctness separately. [Offline findings](notes/futamura.md)
- 2026-12-13. The Cargo package and executable are now `walnut`, not
  `walnut-rs`. Rebuild to get `target/release/walnut`. Reinstall with
  `cargo install --locked --path . --root "$HOME/.local"` and remove the
  old `~/.local/bin/walnut-rs` by hand. Older dated entries keep the old
  name.
- 2026-12-13. An end-to-end review with synthetic replies found that
  `CREATE TRIGGER` on a public table needs no grant. The trigger body
  runs without the authorizer when a later turn saves a learned skill.
  A planted trigger copied a `_secrets` row to a public table.
- 2026-12-13. Deleting the saved rows of a learned filter leaves its
  record active. Four later completed turns with new thresholds saved
  no filter and no exact skill.
  [Specializing repeated reads](notes/futamura.md)
- 2026-12-13. One due team schedule that cannot spawn ends each tick
  before normal jobs are queued. An empty prompt, a prompt over 12,000
  characters, and `team_max_agents 0` each caused this in offline runs.
- 2026-12-13. Five debug builds in scratch directories under `/tmp`
  used 9.5 GB and filled the root disk. Remove each scratch build
  directory after an offline check.
- 2026-12-13. [Internal writes](src/store.rs) now disable persistent
  triggers. A disposable workspace confirmed that owner inserts still
  ran an audit trigger and automatic learning skipped it.
  [Filter recovery checks](notes/futamura.md)
- 2026-12-13. A [savepoint per team schedule](src/schedule.rs) lets
  other jobs run when a team cannot start. With `team_max_agents 0`,
  the normal job completed and the team schedule stayed due.
- 2026-12-13. A running Linux process can launch Monty through
  `/proc/self/exe` after a rebuild replaces its executable. A synthetic
  [Python call](src/script.rs) returned 4 after replacement.
- 2026-12-13. [Tool writes](src/tools.rs) can share one savepoint
  procedure. A pending delegation commits its tasks and waits to record
  the result. A failed operation rolls back its changes and records the
  error. [Offline checks](notes/runtime-guarantees.md) covered both paths
  and a session takeover during a model request.
- 2026-12-13. After the transaction cleanup, Lean 4.36.0 checked all
  four standalone models. Anneal 0.2.0-alpha.18 verified all four
  [Rust decisions](formal/README.md). Each receipt matched the current
  source hash and listed no taint reasons. The proofs cover the isolated
  decisions. The [transaction checks](notes/runtime-guarantees.md)
  exercise their surrounding runtime separately.
- 2026-12-13. The [general evaluator](src/replay.rs) rejected a
  procedure that fit two training cases and missed a later result.
  Three live proposals passed all 36 reuse checks after a data change.
  The original filter used fewer calls in the scripted comparison.
  Keep it enabled alongside the [editable procedure](sql/seeds.json).
  See [measurements and limits](notes/futamura.md).
- 2026-12-13. An [editable policy](sql/seeds.json) and a shared
  [evaluator](src/replay.rs) preserved reuse counts and training costs
  in the [offline comparison](notes/futamura.md). Keep Walnut-specific
  functions out of views that SQLite must validate during schema changes.
- 2026-12-13. [Skill discovery](sql/skills.sql) now orders its five slots
  by matched request terms, after exact names, and compares all terms.
  The alphabetical order offered 2 of 44 designed targets at 130 catalog
  rows. Term counts over all terms offered 42 and bm25 over all terms
  offered 44. The old 12-term cap removed each late request. Two lookups
  keep the first 12 terms: the past-chat search and the rule that offers
  `specialize`. Without that bound, the sixth large paste took 8.2 s. With
  all terms, a paste of 10,000 terms takes 0.63 s at 130 catalog rows,
  against 0.05 s before. A journal of 40 real prompts with 28 starter
  skills changed four skill sets. The gap appears as a catalog grows. Skip
  prompts without terms. An empty FTS5 `MATCH` string raises a syntax
  error. See the [note](notes/skill-discovery.md).
- 2026-12-13. The [Rust simplification review](notes/simplification-review.md)
  found two different reasons for repeated reads. A team operation can
  reuse the parent within one transaction. A worker must check the lease
  again after it runs the model and opens another transaction.
- 2026-12-13. [Team delegation](src/team.rs) can pass the numeric task ID
  directly to waiters. Formatting an assignment is only necessary for
  the model and command line. The [comparison](notes/simplification-review.md)
  also verified first-occurrence order for repeated task IDs.
- 2026-12-13. [Terminal tables](src/terminal.rs) can cap column widths
  before shrinking the widest column. The [release comparison](notes/simplification-review.md)
  matched all 80 displays and reduced median time for a long cell.
- 2026-12-13. The existing [SQLite query helper](src/store.rs) can read
  consecutive fields with tuple conversion. Keep explicit field handling
  when a conversion failure has a special meaning. The [comparison](notes/simplification-review.md)
  covers failed calls, rollback and usage links.
- 2026-12-13. SQLite aliases let [terminal output](src/terminal.rs)
  borrow headings directly. Fourteen query pairs produced identical
  SQLite instructions in the [comparison](notes/simplification-review.md).
  The [team report](src/team.rs) can encode each column name once.
- 2026-12-13. The [user documentation](docs/index.html) is one HTML page
  with plain CSS and JavaScript. A script builds its table of contents
  from the headings, so a page without a script needs a static list.
  Chrome breaks a line after a hyphen in a flag such as `--allow-local`,
  and no CSS rule stops it. Wrap each flag in a span that does not wrap.
  A keep-together print rule on a tall block leaves a large gap. Apply it
  only to tables with up to four rows. `agent-browser set media` has no
  print mode, so measure the print layout through the Chrome debugging
  port. Serve edited files with `Cache-Control: no-store` during checks.
  A second session changed the source during the work. Compare each
  command, setting, and message with the source again before a release.
  [GitHub Pages](https://nibzard.github.io/walnut/) publishes the `docs/`
  folder from the `main` branch without a workflow file. It serves only
  that folder, so links to other repository files need full GitHub URLs.
  With `docs/.nojekyll`, the live page shows `{{secret:SLACK_TOKEN}}`
  unchanged.
- 2026-12-13. The documentation page uses a sticky top bar, a neutral
  zinc palette with one orange accent, and system sans and mono fonts.
  The sidebar shows the sections of the current part, so the page has no
  "In this part" boxes. Press `/` to focus the contents filter. In a
  container, start the browser with `agent-browser --args "--no-sandbox"`.
  A heading anchor inside `.jump` takes the link-row style unless the
  rule targets `.jump ol a` only.
- 2026-12-13. A [code review](notes/formal-verification.md#claims-heartbeats-and-job-limits-on-2026-12-13)
  of the Rust runtime found that a lease of 120 seconds expired during
  a model call of up to 600 seconds. A second process then repeated the
  call. A heartbeat thread in [drive](src/runtime.rs) now renews the
  lease, and `config` refuses a lease under 10 seconds. A fake provider
  that waited 25 seconds with `lease 10` showed one call and
  `session busy` for the second process.
- 2026-12-13. [Delivery](src/outbox.rs) now claims each row before the
  network call. Two concurrent `walnut deliver` processes sent three rows
  three times in total. Webhooks to private addresses need
  `config webhook_private 1`. The check pins the resolved address.
- 2026-12-13. A scheduled job that failed stayed pending and retried
  every ten seconds. [Jobs](src/schedule.rs) now stop after three
  attempts and close the turn. A schedule whose next time fails is
  disabled with an error, so other schedules still run.
- 2026-12-13. [Undo](src/undo.rs) installed triggers on every public
  table for each SQL call. The [sandbox](src/sandbox.rs) now prepares
  each statement once with an authorizer that lists written tables,
  including trigger bodies, and covers only those. Ten calls with 150
  tables took 0.22 s instead of 0.63 s. Undo and the delete guard,
  also for `INSERT OR REPLACE`, gave the same results.
- 2026-12-13. Queries on `_log` by turn and kind scanned the table.
  The index `_log_turn_kind` fixes the plan. The [Python helpers](src/script.rs)
  add 11 lines, so errors now subtract them. Terminal output removes
  control characters. Piped output keeps the exact bytes.
- 2026-12-13. Rust is the only runtime, so two Python parity rules no
  longer apply. [Page text](src/sources.rs) breaks lines at `<br>` and
  block tags, and separates table cells. `search_local` keeps one
  encoding when it trims results. CSV blank rows stay for row positions.
- 2026-12-13. A second session committed the shared working tree while
  this work was in progress. Check `git log` before a commit, and
  compare the diff with the intended change.
- 2026-12-13. WAL `PRAGMA synchronous=FULL`, read-only `BEGIN IMMEDIATE`
  dispatches, and per-host-call Monty subprocess respawns dominated local
  runtime latency. Switching [store](src/store.rs) to `PRAGMA synchronous=NORMAL`
  with `user_version`-gated schema setup and a sub-millisecond busy handler,
  removing read-only write transactions in [runtime](src/runtime.rs),
  [model](src/model.rs), and [team](src/team.rs), keeping one persistent
  [Monty worker](src/script.rs) over a Unix socket pair per script with a
  cached HMAC key in [suspension](src/suspension.rs), pooling HTTP/TLS agents
  in [tls](src/tls.rs), using a continuous worker pool in `team::drain`,
  using read-only MVCC snapshots in [replay](src/replay.rs), and scanning
  directory entries in place in [local](src/local.rs) cut local benchmark
  medians on disk by 2.7×–9.3× (15-host-call Monty 253.8 ms to 27.4 ms,
  3-worker team 320.4 ms to 52.4 ms, 6-repeat `benchmark/longitudinal.py`
  5.55 s to 1.22 s with identical outputs and usage). Live provider latency
  is unaffected where model calls dominate, and `synchronous=NORMAL` remains
  process-crash durable and corruption-safe while allowing uncheckpointed
  WAL commits to roll back on sudden OS power loss.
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
  - Monty (`python`) remains worthwhile alongside CPython-WASI: Monty starts
    in ~2 ms for zero-dependency `request(...)` dispatch and tiny arithmetic,
    while CPython-WASI (`~0.51 s` with `.cwasm` cache) covers full Python
    stdlib and `/workspace` file work.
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
    to `51.5–74.5 ms` (`~0.13 ms` per extra `walnut.reads` RPC) and put
    Tier-2 Futamura WASM skills on par with Monty (`13.8 ms` vs `14.0 ms`
    CLI turn) while running warm in-SQLite UDFs at `~1.5 µs/call`.
  - Removed Monty (`monty`, `monty-types`, `hmac`, `src/script.rs`,
    `src/suspension.rs`) and unified `python` execution onto
    [CPython-WASI](src/wasm/cpython.rs) plus an offline native parser
    ([fast_req](src/wasm/fast_req.rs)) for literal `request(...)` /
    `[request(...), ...]` dispatch. Smoke checks on `target/release/walnut`
    verified `request(...)` dispatch offline (`WALNUT_CPYTHON_WASM=/nonexistent`,
    `cpython_auto_install=0`), CPython stdlib + `ast.parse` final-expr JSON +
    `host('reads', ...)` + `walnut.sql(...)` + `/workspace` mutations, VFS
    discard on uncaught exceptions, and `walnut undo <turn>` cleanup.
    Updated `SCHEMA_VERSION` to 5 with unified seeded `python` skill;
    `wasm_os.py` (all 4 suites: 432 B Tier-2 WASM `0.0132 s` vs CPython-WASI
    `0.078 s`, 6/6 parity reuses, CPython-WASI `0.0838 s` + `undo 0.0115 s`),
    all 10 cases of `longitudinal.py --repeats 6`, all 5 Lean proofs
    (`formal/lean/*.lean`), and all 6 TLA+ TLC checks (`WasmReplay`,
    `WasmReplayStall`, `Outbox`, `Runtime`, `RuntimeStall`, `Scheduler`)
    passed cleanly.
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
    conflict-checked branch-per-worker isolated teams (`_team_branches` at
    `SCHEMA_VERSION = 6`, [branch](src/wasm/branch.rs), [team](src/team.rs)).
    Verified end-to-end on `target/release/walnut`, `wasm_os.py`, all 10 cases
    of `longitudinal.py --repeats 6`, all 5 Lean proofs, and all 6 TLC models.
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
    of `longitudinal.py --repeats 6`, all 5 Lean proofs, and all 7 TLC configs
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
  - `src/PROMPT.md` still says "Python with Monty". `benchmark/wasm_os.py`
    reports CPython timings as `monty_*`. `benchmark/learning.py` asks the
    model for `read()`.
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
  - `src/PROMPT.md` names CPython in WASM. `benchmark/wasm_os.py` reports
    `python_avg_turn_seconds`. The `_monty_v1` migration key in
    [store](src/store.rs) stays, so that old workspaces migrate once.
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
  - A seeded skill text reaches existing workspaces only through a new
    claim key, the old body digest, and a `SCHEMA_VERSION` bump.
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
    with `_wasm_branches.path` (schema v9), `walnut wasm branch list|exec`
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
    later turn first. Open: keep a blob that another entry uses.
  - `main` (`a0e8d19`) changed the reopen banner after the tag. The guide
    keeps the 0.2.0 text, which both revisions print.
  [Guide checks](notes/mcp-client.md#guide-checks-on-the-release-binary)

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
