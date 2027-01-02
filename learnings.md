# Walnut learnings

Current lessons, by topic. Add a lesson to its topic, and correct or
remove a lesson that is no longer true. The git history of this file holds
the dated log up to 2026-12-24. [Open work](notes/open-work.md) lists the
known defects and questions.

## Work on this repository

- Check both chat history and `walnut log` in prefilled Nuts. A completed
  turn with only an end record for the reply leaves a gap in the transcript.
- Run a development binary only with `--db PATH` or `WALNUT_DB`, a scratch
  `HOME`, and no key of a provider in the environment. Without them, a
  build opens `~/.walnut.db`.
- `walnut WORDS` starts a turn in the latest conversation. A command that
  Walnut does not know becomes a prompt. Redirect the input from
  `/dev/null` in each scripted call.
- A closed pipe stops `walnut` during a turn, and the turn stays open.
  Write the output to a file. Do not pipe a turn into `head`.
- Two sessions in one working tree mix their changes. Use a separate
  `git worktree` with its own target folder for each session. Two worktrees
  that share a target folder replace each other's binary.
- `git worktree remove` deletes ignored files. Read
  `git status --short --ignored` first.
- After a merge of parallel branches, search for each name that both sides
  add. `src/sandbox.rs` once merged without a conflict and had two
  definitions of `bind`.
- `pkill -f PATTERN` also matches the shell that runs it. Use
  `pgrep -f "name[.]py"`.
- Keep an old build as a link (`ln`), not as a copy. Eight copies used
  3.6 GB.

## Remove code

- Look for use in the data before you keep a feature. On 2026-12-24, the
  workspace of the owner and three backups held about 141 turns and no row
  from peers, team reviews, facts, ratings, or compiled skills. One person
  is a small sample.
- Remove the caller, the setting, the documentation, the smoke case, and
  the script in `benchmark/` together. The setting `wasm_rustc` stayed
  after its last reader was gone. Search each key of `sql/seeds.json` in
  `src/` and `sql/`.
- Two texts about one fact disagree after some time. Two manuals and 25
  notes had 600 KB on 2026-12-24, and each change needed an edit in up to
  five files. The git history holds them.
- After a cut, search for the name of each removed command in the lists of
  the chat and of the help. `/learn` stayed in the list after its code was
  gone.
- A menu can write a setting. `/providers` wrote `1` to three settings and
  would have undone a default of `0`. Search for writers of a setting
  before you change its default.
- rustfmt decides the line count. Run `cargo fmt`, then count. An estimate
  of a saving can have the wrong sign.
- The two typed SQL paths in `src/sandbox.rs` (`walnut.query` and Python
  `sqlite3`) look alike. They differ in error text, blob encoding, budgets,
  and journal rows. Replay reads old rows of both.

## Workspace and schema

- A collection can have only numeric fields. A text label is optional, even
  when a record links to a photo.

- Test a share before the first collection exists. SQLite can represent
  an empty database with zero bytes. A reference must remain distinct
  from that valid base.

- Test independent inserts on both sides of a fork. Both copies can assign
  the same integer key to different records. See [Nut
  reconciliation](notes/reconciliation.md).

- Walnut reads one schema. A change of `sql/schema.sql` or of a shipped
  skill in `sql/seeds.json` needs a new `SCHEMA_VERSION`, and each older
  workspace is then refused. There is no upgrade code. The owner decided
  this on 2026-12-25.
- `walnut config` accepts only the keys in `defaults` of `sql/seeds.json`.
  `store::cfg` has its own default in the code. Change both.
- Do not rebuild a parent table with `ON DELETE CASCADE` children while
  foreign keys are on. `DROP TABLE` deletes the child rows.
- Data that a person can copy is input from another person. Walnut
  compiles each workspace module from its WASM. Never store native code in
  a workspace, because it would run outside the sandbox.
- An install writes to a staging folder, checks the content, then renames.
- Never use a host path that a workspace stores. A received Nut named any
  file as its old branch, and the cleanup deleted that file. Walnut makes
  the path from its own folder and a checked ID. The test is `branch-paths`.
- Files of more than one workspace can share `.walnut-branches`. The end of
  a branch ID marks its workspace, so a cleanup removes only its own files.

## SQLite and rusqlite

- The binary has SQLite 3.55. The Python of the host has an older version.
  Test a statement with `walnut sql`, not only with Python.
- A scalar subquery loses its JSON type. Wrap it in `json()` inside
  `json_object` or `json_set`, or it becomes a string.
- `->>` gives integer `0` for a JSON `false`. Compare with
  `json_extract(x,'$.k') IN (0,'false','')`.
- `json_type(x,'$.k')='text'` gives `NULL` for a missing key. Use
  `IS 'text'`.
- `json()` rejects plain text. Use `json_quote()` for one text value.
- `AND` does not protect a JSON function from a malformed value. Use
  `CASE WHEN`.
- `scalar` fails with `Query returned no rows` when no row matches, also
  for `Option<T>`. Add `.optional()?`.
- `Batch::next()` prepares a statement and does not step it.
- `LIKE` ignores case and treats `_` as a wildcard. Compare a path by its
  literal prefix.
- A primary key can be replaced silently. `INSERT OR REPLACE` can delete a
  different row and can cascade.

## Permissions and undo

- Gate on the inverse, not on the name of a statement. The sandbox writes
  the inverse first and compares the plan of the statement with `_undo`.
  See [the gate](notes/undo.md).
- Use the SQLite authorizer, not a keyword test. Data such as "2 drops
  agave" contains keywords.
- The authorizer sees tables, not values. It does not report the delete of
  a `REPLACE` conflict or the body of a trigger. The guard triggers in
  `src/undo.rs` cover both.
- `pragma_table_list` reads each view at its first step, not at the
  prepare. SQLite ignores a denial there.
- An fts5 table accepts no trigger. The sandbox records its inserts by
  rowid and copies the table for each other change.
- A file has no transaction. `undo` restores files after all SQL, compares
  the digest, and keeps a file that changed later.
- Automatic approval needs the grant in the process and in the journal of
  the turn.
- Discard the keys that a person typed before an approval prompt appeared.
  Enter approves.

## Journal and recovery

- A Lua error can follow a committed effect. Check the effect journal
  before retrying. Test the stored rows as well as the reply.

- An import routine reads the original artifact bytes. An editable input
  table can change after the import. Keep the approved query and the
  file digest with each [run](notes/recurring-analyst.md).
- A question uses the wake queue. Save both the reply and the time to wake
  in one transaction so a second answer cannot resume the turn twice.

- Write the journal row of an effect in the transaction of the effect,
  also for a refused effect.
- Count a delivery attempt when you claim it. A crash during the send must
  use one attempt.
- An open turn has no `end` row. This does not show that it stopped.
  `runtime::running` also reads the leases.
- A named run has the session prefix `agent-`. Use `team::delegated` to
  find delegated work, not a prefix.
- A parent releases its lease while it waits for delegated tasks.
- An isolated worker has its own `_runs` table in its copy. It cannot see a
  takeover. The copy is then never merged, and its usage is recorded.
- A deadline stops a task in each phase. A token budget keeps a finished
  answer, because the tokens are spent.
- A verified skill name stays reserved after deletion. A new skill cannot
  replace it silently.
- Look in the journal before you add a table for a counter. The limit of
  failed wakeups counts `error` rows, so the schema did not change.
- A documented exit code needs a handler for its signal. Prove it with a
  process, not with journal rows.

## Python and Lua

- Lua is the default for small computation. CPython is for its standard
  library, wheels, and local files.
- `request(...)` returns a descriptor. Walnut runs it only as the final
  value of the code, and only without a `host()` call before it. Models
  write programs around it and lose calls. Show it as one separate line.
- SQL changes of a script stay when the script stops or fails. The files
  that it wrote do not stay.
- A loop that does nothing uses no fuel. Only the time limit stops it.
- Two calls with the same call ID in one turn are a replay. A different
  request then stops with `nondeterministic wasm replay mismatch`.
- `wasmtime` and `cranelift-codegen` pin each other; update them in one
  command. Wasmtime patches the two newest major versions. `cranelift-codegen`
  enables `isle-split-match` to cut optimized compile time by >3x, and
  `src/wasm/wasi.rs` implements synchronous WASI preview 1 directly instead of
  pulling in `wasmtime-wasi` (which dragged in `tokio`, `component-model`,
  `wiggle`, and `icu_*`).
- Walnut uses `deser` and `deser-json` by the choice of the owner.
- Write a cache file to a temporary name, then rename it. Two processes
  can compile `python.cwasm` at the same time.

## Prompts, skills, and Luna

- Keep release highlights in `src/whats-new.txt` when you bump the version.
  The banner, local help and model requests use the compiled version.
  Check the first and later requests in `smoke/cases/whats-new`. A
  scripted final answer alone cannot prove the model received the guide.

- The model copies the example. A shipped example must show the selection
  of fields and the limits.
- One wrong line in the system prompt costs more than an error message. A
  line about `fs_entries` led the model to the wrong table in 39 of 150
  trials.
- A message that names the next tool works. A search without a match must
  report what it searched.
- The description of a skill decides whether Luna selects it. A changed
  description also changes tasks that do not need it. Test the others.
- Ask Luna one question for each defect, with its own threshold. One
  question for two defects flagged 12 of 120 correct drafts.
- `gpt-6-luna` gives low confidence when a choice has many options.
- Fix the test set and the limits before a live run. The first set for
  `direct` chose the limits and gave zero errors. The second set gave 2
  wrong answers in 300, so `direct` is off by default.
- Verified programs answered 51.2% of the repeats in the
  [premise benchmark](benchmark/premise.py), and none was wrong. Without
  `direct`, each reuse still needs two model calls. See
  [learned skills](notes/skills.md).

## Requests and providers

- In the authorization benchmark, send a matching denial after a callback
  with the wrong state. The client must ignore the unrelated callback
  and keep listening. Set `WALNUT_GUIDE_MCP_PYTHON` to an interpreter
  that can import `mcp.server.mcpserver` for the calculator checks.

- Keep the start of a request stable. The provider does not cache the
  `instructions` field, so Walnut sends that text as the first message.
  This change cut the cost of 36 trials by 30%.
- The request time is in the second developer message. Everything after it
  is new in each turn.
- Keep recorded results until compaction. A rewrite of earlier history
  makes the provider read the complete request again.
- A change of the request layout needs a check of each path that builds a
  request. A compaction once failed because of a skipped SQL parameter.
- The word "quota" in an HTTP 429 reply does not show a used-up plan. A
  short wait in the reply shows a rate limit.
- Z.ai can return an error with HTTP 200 and `"success":false`. Check the
  body. See [the servers](notes/servers.md).
- A search result of an MCP server can have 31,000 characters, and
  `max_chars` is 8,000. Only code from the model can select fields before
  the cut.

## Teams

- Check the rendered result after a merge. A query can separate a claim
  from its evidence even when every row survives. See the
  [Fugue example](notes/teams.md#keep-independent-contributions-together-2027-01-01).

- Find the route row of a turn with `WHERE turn=? AND kind='route'`. Its
  own `id` is a later number.
- `max(team_workers, swarm.workers)` tasks run at the same time, from 1 to
  32.
- Reuse read connections in a swarm and let one thread write. Direct
  writes from many threads stop at about 300 to 380 workers per second.
  See [the measurement](notes/teams.md).
- A third agent that resolves disagreements doubled the time and the
  tokens of a review.

## Terminal

- `rustyline` edits one line. A menu needs its own key reader. Do not
  return `true` from `highlight_char`, or each key draws the full input.
- A line break or an indent cuts a long link. Mark the link with OSC 8.
- A terminal can report a height of zero rows.
- A process in a new session gets no SIGINT from Ctrl+C. Send the signal
  to the process group in a test.

## Schedules and reminders

- An open chat runs due schedules, so a person does not need a second
  terminal. `src/chat/attend.rs` starts `walnut worker --jobs` as a child
  process. A thread in the chat would share the permissions of the chat
  with the job.
- Only one prompt can own the terminal. Print from another thread through
  `terminal::announce`. It returns `false` while a menu is open, and the
  caller tries again.
- Give the model each action that it offers to the owner. In v0.7.1 it
  could set a reminder but not stop one. "Stop reminder" then took 11
  calls and 27,395 tokens, and it failed.
- Put text that changes between requests in the last message, after the
  clock. An earlier position makes the prompt cache miss the history.
- `_reminders` is created on first use. A new column in `_schedules` needs
  a new schema version, and then an older workspace does not open.

## Smoke cases and checks

- The runner gives each command an empty standard input. Without a
  terminal, `walnut` reads a prompt from an open standard input and waits.
- Run a new case on the build before the change. It must fail there for
  the reason of the defect. A check that passes everywhere proves nothing.
- Read the rows after `--update`. A query that returns `NULL` also passes.
  Never accept a check that changed from `1` to `0`.
- The runner stops a case at its first failure. Repair it, then run the
  case again.
- Give each reply its own `id` when a turn has two calls. Give each turn a
  different prompt, because the decision cache works across sessions.
- Put replies without `for` before the replies of the helpers. Each worker
  turn with routing takes one more `/decisions` reply.
- A case must not depend on the clock, the zone, the version of a tool, or
  the mode of a file. Subtract the developer messages from a request
  length. Run such a case with two values of `TZ`.
- A case with a Python reply needs `"python": true`. Without it, the
  binary downloads the runtime. CI has no runtime and skips these cases.
- A change of a message or a flow must also change the scripts in
  `benchmark/`.
- Do not rebuild a binary during a set of checks. Copy it first, and
  record its digest.
- Run at most four release checks at a time. Ten at a time made a terminal
  check fail.
- Compare builds in pairs, in a changing order. Read the answers next to
  the scorer. Three trials do not separate two builds.

## Releases

- Tag only from a clean tree, and run each check on the packaged binary.
  `benchmark/package.sh` gives the same digest for the same revision on
  one machine.
- A new version number changes four smoke cases: `version-flag`,
  `mcp-http`, `mcp-oauth`, and `mcp-oauth-refresh`.
- A mock that always succeeds hides the errors of a real server. Give it a
  mode that fails.
- Write the record of a release in the session of the release.

## Workspace portability
- Test independent inserts on both copies. The same integer key can refer
  to different records. See the [return experiment](notes/walnut-pocket.md#proposal-for-a-returned-copy-2027-01-01).
- Treat a full backup as sensitive. It can contain provider keys and
  executable modules. Test data transfer and execution separately.
  See [iPhone feasibility](notes/iphone.md). A simulator and the Mac CLI
  accepted the same Nut export with the same identity.
- SQLite can renumber implicit row IDs during `VACUUM`. A transfer
  test changed row 17 to row 1 in an unindexed table. Preserve those IDs
  because saved queries can refer to them.
- SQLite connections do not share their default page caches. Measure
  [draft preparation](notes/iphone.md#draft-preparation-2026-12-31)
  on the phone before attributing a speedup to file caching.
- A simulated typing delay gives an upper bound on the time a draft
  predictor can save in that test. Measure the actual local work that
  overlaps typing. See the [Pocket experiment](notes/walnut-pocket.md#draft-timing-experiment-2026-12-31).
- A provider can finish before the app polls for text. To test streaming,
  hold the final response until the client reads the first words.
  See [chat delivery checks](notes/iphone.md#chat-delivery-checks-2026-12-31).
- Keep sample prompts in tests. A special case for a benchmark prompt
  invalidates the latency comparison. Verify that paraphrases and the
  original prompt use the same path through the runtime.
- SQLite runs a table-specific `quick_check` when `ADD COLUMN` includes
  a `CHECK` constraint. Test this path with existing rows. A plain column
  can succeed even when the sandbox blocks a constrained column.
- A Lua probe can pass on a laptop and fail on a phone before Lua starts.
  Limit the address space in the Linux probe to catch large virtual
  memory reservations.
- For a light moving along a narrow field, check the opposite edge in
  the shortest layout. See the [composer preview](notes/iphone.md#composer-animation-2027-01-01).
- Check the first provider request in a fresh session. The last reply in
  an existing session can hide missing collection data. See the
  [fresh chat goal](notes/iphone.md#fresh-chat-goal-2027-01-01).
- Keep the original table layout in retrieval tests. Moving a field onto
  the parent before testing can hide a missing relationship. See
  [related records](notes/iphone.md#related-records-2027-01-01).
- SwiftUI ignores `scrollTo` while a list coasts, and a lazy list can
  stop short of its target. Test a jump during momentum and from far
  away, several times each. See
  [scrolling](notes/iphone-polish-plan.md#scrolling-as-measured-on-film).
- XCUITest waits for an app to be idle before it taps. A plain test
  cannot find a bug that occurs only while a list moves.
- SwiftUI can miss the last scroll position while an app is in the
  background. Send a message, leave the app, and return after the reply.
- Use a fixed rule when a request has one correct result, and a decision
  model when it needs judgment. Show the text first, so that a slow
  decision cannot delay it. See
  [reply layout](notes/iphone.md#reply-layout-2027-01-01).
- Run a failed interface test alone on fresh data, then on a build without
  the change. An earlier test can leave messages that break the next test.

## Security checks

- Compare the text that goes on the wire, not its normalized form. See
  [what can leave the workspace](notes/egress.md).
- A direct `request(...)` step and a call in a program reach an operation
  by different paths. Put a permission check where both paths meet.
- A loopback address tests a check before a request without the network.
  The error shows if the address passed the check.
- A tool list for the model is not a permission check. Refuse the operation in
  the runtime, and test it with a reply that ignores the list.

## iPhone UI tests

- An app bundle is read-only on a phone and writable in a simulator. A
  database in write-ahead mode does not open in a read-only folder. Copy a
  bundled Nut before you open it.
- Drawing code needs no simulator. Compile it for macOS with
  `xcrun --sdk macosx swiftc` and save an `ImageRenderer` picture. This
  takes seconds and shows each kind and mood on one sheet.
- Tests in one group run in alphabetical order and share the Nuts that
  they hatch. Do not expect a Nut to be next to another.
- Do not open the Mac microphone from a simulator. Core Audio hung in
  `inputNode` and stopped the app. `ios/uitest/speech.m` replaces the
  microphone with recorded speech, so the test also hears no one.
- Watch the recording of a UI test, not only its result. It showed an
  empty outline left behind by the composer and a cancel that never ended.
- An unstructured `Task` does not stop with the task that started it. A
  cancelled recording looked like a finished one until the upload stopped
  with an error.
- Measure a speech setting with several runs and with noise. One clean run
  hid the errors that `delay` and `languages` correct. See
  [voice input](notes/voice.md#languages-and-delay).
- Run generated interface code with a changed input, not only once. Reading
  the scripts hid that each slider failed. See
  [views](notes/views.md#evidence).
- Do not cancel a redraw when a slider moves. The view then waits until the
  finger stops. Finish the run, then draw the newest value.
- Measure the app on a physical iPhone with the library that ships. The app
  linked an unoptimized Rust library, and each Lua script took 40 times
  longer. See [the times](notes/views.md#time-on-a-physical-iphone).
- A lazy list that is completely off the screen guesses its height again.
  Everything below it then moves. Keep tall content inside the same lazy
  stack. See [scrolling](notes/iphone-polish-plan.md#scrolling-as-measured-on-film).
- A view that observes the store and also keeps a copy of a record can draw
  one pass with new state and the old record. Read both from the store.
- Test the current Nut and a different Nut from the collection. Selecting
  the current Nut does not change its ID, so a test that only switches
  Nuts can miss a stuck page.
