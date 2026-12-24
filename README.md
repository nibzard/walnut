<p align="center">
  <img src="logo.svg" alt="Walnut, a smiling round walnut with a leaf" width="180">
</p>

# Walnut

One binary, one database. Take your personal AI agent with you, or hand the
file to someone else.

Walnut is a command-line agent that stores everything in a single SQLite file:
conversations, imported data, saved skills, and undo history. Copy the `.db`
file to another machine, back it up like a spreadsheet, or share it with a
teammate. No cloud account or Docker required.

[Quick start](#quick-start) · [What you can do](#what-you-can-do) ·
[Why this stack](#the-church-of-the-bitter-walnut-lesson) ·
[Privacy](#privacy-and-control) · [Full manual](docs/manual.md)

## Quick start

On Linux, install Rust 1.97 or later, Cargo, and a C compiler. Build the
single binary from this repository:

```sh
cargo build --release --locked
export PATH="$PWD/target/release:$PATH"
```

Set your API key and run your first check against two sample files:

```sh
export OPENAI_API_KEY="sk-..."

walnut --db ./reminders.db run --text \
  --attach examples/meeting-notes.txt --attach examples/invoices.json \
  "Check the payment reminder against the invoices. What should I verify before contacting anyone? Do not send anything."
```

The meeting note asks Sophie to chase Atlas Logistics for invoice `2026-008`.
The invoice export assigns `2026-008` (€1,300) to Lumen Books and `2026-009`
(€700) to Atlas Logistics. Walnut catches the mismatch before an awkward email
leaves your outbox.

Open the same workspace to keep going:

```sh
walnut --db ./reminders.db
```

Your conversation, imported data, and saved skills are already there. Use
`/overview` to see what is inside, `/attach PATH` to add another file, and
`/exit` to leave.

## What you can do

Walnut is built for anyone who works with messy files, recurring questions,
and data that disagrees with itself.

| Try a question | Sample files | What Walnut catches |
| --- | --- | --- |
| Can I send this payment reminder? | [examples/work/](examples/work/) | Wrong customer on the invoice number. |
| Why did my sleep drop last week? | [examples/health/](examples/health/) | Two missing nights skew the average from 7h to 5h. |
| Why did June spending jump? | [examples/finance/](examples/finance/) | A duplicate row and a savings transfer hide an €8 drop. |
| Which opening date should we publish? | [examples/research/](examples/research/) | A newer draft copied an outdated proposal. |
| Which topic needs practice? | [examples/learning/](examples/learning/) | Unweighted averages hide a 66.7% score on fractions. |

Or test it on a spreadsheet:

```sh
walnut --db ./expenses.db run --text --attach examples/expenses.csv \
  "Count the rows and total the Amount (EUR) column."
```

The sample has 47 expenses totaling €10,195.15. Every file in `examples/` is
fictional so you can test safely before touching real records.

### Everyday chat commands

Run `walnut` with no arguments to open your default workspace (`~/.walnut.db`),
or pass `--db ./project.db` for a separate one.

| Command | Action |
| --- | --- |
| `/overview` | See workspace counts, recent skill runs, and saved files |
| `/attach PATH` | Import one file without granting folder-wide access |
| `/model` | Pick the main model and reasoning effort |
| `/team` | Configure worker models, concurrency, and branch isolation |
| `/board` | Read the shared team board (posts, task results, evidence) |
| `/skills`, `/drafts` | Inspect saved procedures and candidate skills |
| `/undo` | Reverse tracked SQLite and workspace file changes |
| `/help all` | List every command |

## The Church of the Bitter Walnut Lesson

Hand-wired agent workflows break as soon as models improve or your files
change. Walnut gives the model general tools, enforces permissions in Rust,
and turns repeated work into checked code.

<a name="learn-from-repeated-reads"></a>
When you ask the same kind of question twice, Walnut notices. It can turn a
repeated calculation into a checked SQL, Lua, or Python skill, verify it on
past and unseen inputs, and run it directly next time. Ask once, check the
work, and stop paying the model to rediscover the same math on Tuesday.

<a name="python-in-the-sandbox"></a>
### Why this stack

- **One Rust binary.** Fast startup, zero external runtime to configure, and
  permission checks enforced outside the model.
- **One SQLite file.** The name starts with WAL, SQLite's write-ahead log.
  Messages, tables, files, skills, schedules, and undo history live in one
  portable database. Each step commits with its journal entry, so a crash or
  a `429` error resumes cleanly with `/resume`.
- **Sandboxed compute built in.** SQLite, Wasmtime, and Lua 5.4 ship inside
  the binary. CPython in WebAssembly downloads on first Python use. Workers
  can run in isolated copies of your workspace (`isolate=True`), pass a SQL
  check, and 3-way merge back with full undo.
- **Swarms without ceremony.** Delegate parallel explorers, mix cheaper worker
  models with a stronger verifier via `/team`, continue a worker in its
  existing session, and follow everything on `/board`.

The plumbing stays out of your way: you get an agent that remembers its work,
checks its math, and fits in one file you own.

## Privacy and control

**Local storage is not local inference.** Prompts, imported values, file
excerpts, and tool results go to your configured model provider. Read the
[data flow](docs/privacy.md) before attaching sensitive files.

- Use a separate `.db` file per project. `/new` starts a new conversation in
  the same database, not a privacy boundary.
- Run `walnut --db ./project.db backup copy.db` for a consistent snapshot.
  Undo reverses changes; it does not erase history
  ([data lifecycle](docs/data-lifecycle.md)).
- Use [synthetic health records](examples/health/) only. The health sample
  tests record checks, not diagnosis or treatment
  ([health boundaries](docs/health-safety.md)).

## Go deeper

<a name="call-walnut-from-another-agent"></a>
- **Scripting & other agents:** `walnut run` runs one turn and returns JSON
  by default (add `--text` for plain output). See the
  [caller contract](docs/manual.md#call-walnut-from-another-agent).
- **Schedules & background workers:** Queue recurring checks in chat and run
  `walnut worker` in another terminal ([automate](docs/manual.md#automate)).
- **Teams & multi-model swarms:** Permissions, budgets, DAGs, and branch
  isolation ([knowledge/teams.md](knowledge/teams.md)).
- **Full command and runtime manual:** [docs/manual.md](docs/manual.md) ·
  [HTML guide](https://nibzard.github.io/walnut/) ·
  [Architecture](knowledge/architecture.md) ·
  [Knowledge index](knowledge/index.md).

## Development

Read [AGENTS.md](AGENTS.md) before changing the runtime. Run the verification
checks before committing:

```sh
cargo fmt --check
cargo clippy --profile ci --locked --all-features -- -D warnings
cargo build --profile ci --locked
python3 smoke/run.py --bin target/ci/walnut
```

See [formal checks](formal/README.md) and [implementation learnings](learnings.md).

## License

Walnut uses the [MIT License](LICENSE).
