# Walnut learnings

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
