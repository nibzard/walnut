<p align="center">
  <img src="logo.svg" alt="Walnut, a smiling round walnut with a leaf" width="180">
</p>

# Walnut

**A personal AI agent that learns how you work.**

Give Walnut files and a goal. Ask what changed, check the evidence and
reuse the calculation next time. Your conversations, data and procedures
stay together in a SQLite workspace you can inspect from the command line.

[Get started](#quick-start) · [Try the examples](#try-the-examples) ·
[Privacy](#privacy-and-control) · [Manual](docs/manual.md) ·
[HTML guide](https://nibzard.github.io/walnut/)

## What can you check?

| Start with a question | See the evidence |
| --- | --- |
| [Work](examples/work/) · Can I send this payment reminder? | The invoice belongs to a different customer. |
| [Health](examples/health/) · Did my sleep get worse? | Two missing nights change the comparison. |
| [Finance](examples/finance/) · Why did spending jump in June? | A transfer and a repeated row hide a decrease. |
| [Research](examples/research/) · Which opening date should we publish? | A recent draft repeats an outdated proposal. |
| [Learning](examples/learning/) · Which topic needs practice? | The two quizzes have different numbers of questions. |

These are fictional records with checkable answers in [examples/](examples/).
You can inspect the CSV/JSON files directly or attach them to a Walnut workspace. Chat can send file
contents to model providers. **Use the samples, not personal health data.**

## Build Walnut

On Linux, install Rust 1.97 or later, Cargo and a C compiler. From this
repository's root:

```sh
cargo build --release --locked
export PATH="$PWD/target/release:$PATH"
walnut --help
```

## Quick start

A meeting note asks Sophie to remind Atlas Logistics about invoice
2026-008. Before sending anything, check who owes the money.

| Invoice | Customer | EUR | Due |
| --- | --- | ---: | --- |
| 2026-008 | Lumen Books d.o.o. | 1,300 | 2026-11-29 |
| 2026-009 | Atlas Logistics d.o.o. | 700 | 2026-12-31 |

**Confirm the recipient and invoice number first.** Compare the
[action item](examples/meeting-notes.txt) with the [invoice export](examples/invoices.json).
The files disagree. Neither file proves what the author meant.

### Ask the agent

Set `OPENAI_API_KEY` in your environment. Choose an unused database path.
The following command attaches just the two sample files. A live answer
uses tokens and can differ from the local check.

```sh
walnut --db ./reminders.db run --text \
  --attach examples/meeting-notes.txt --attach examples/invoices.json \
  "Check the payment reminder against the invoices. What should I verify before contacting anyone? Do not send anything."
```

To follow up, open `walnut --db ./reminders.db`. Use `/sessions` and
`/switch ID` to select the run. Ask for a draft clarification to Sophie.
Use `/history` and `/show TURN` to inspect the work. Type `/exit` to leave.

## Try the examples

Import any sample folder into a fresh workspace and ask a question:

```sh
walnut --db ./health.db run --text --attach examples/health/sleep.csv \
  "Why did my sleep get worse last week? Check for missing nights."
```

### Health: compare like with like

> Why did my sleep get worse last week?

| Week starting | Recorded nights | Recorded hours | Hours per recorded night |
| --- | ---: | ---: | ---: |
| June 22 | 7 | 49 | 7 |
| June 29 | 5 | 35 | 7 |

The tracker has no records for July 1 and 4. Counting those nights as zero
would give five hours a night. The data cannot tell us what happened on
those nights. [Inspect the dates and prepare an appointment summary](examples/health/).

### Finance: check the monthly total

> Did I overspend in June? Which subscriptions changed?

Net spending fell from €115 to €107. The Cloud fee still rose by €3 a
month, or €36 if the change lasts a year. [Review the reconciliation](examples/finance/).

### Continue in the same workspace

```sh
walnut --db ./health.db
```

Open the same workspace to ask for a report, check its sources, then decide
whether to save a procedure. [All examples and follow-ups](examples/README.md).

## Everyday use

Run `walnut` to chat. Use `walnut --db ./project.db` for a separate
workspace. The default path is `~/.walnut.db` unless `WALNUT_DB` is set.

| In chat | What you can do |
| --- | --- |
| `/overview` | Review counts, recent skill runs by version and saved files. |
| `/attach PATH` | Import a file without granting broad folder access. |
| `/skills`, `/skill NAME` | Check the procedures in this workspace. |
| `/history`, `/show TURN` | Inspect a question, tool calls and results. |
| `/tasks`, `/result JOB` | Inspect schedules and answers. |
| `/undo` | Review a reversal of tracked changes. |
| `/help all` | See all commands. |

### Try a spreadsheet

```sh
walnut run --text --attach examples/expenses.csv "Count the rows and total the Amount (EUR) column."
```

The [sample](examples/expenses.csv) contains 47 expenses totaling €10,195.15.
For a minimal model check, run `walnut run --text "What is 16 + 17?"`.
Both calls save their work in the selected database.

## Teach Walnut

Ask Walnut to apply the receipt policy, show the calculation and explain
which records it excluded. Compare the answer against [examples/work/](examples/work/).
When the calculation repeats, inspect `/drafts` and review the rule before
saving it. Use `/overview` to see recorded runs. A completed run is not
evidence that a calculation is right.

### Learn from repeated reads

Walnut can turn repeated queries into reusable skills. It can check a
procedure against earlier and unseen inputs. A changed schema or rule
can make reuse inappropriate. [Read about verification and reuse](docs/manual.md#learn-from-repeated-reads).

## Automate

In chat, request a weekly summary only when you want one. Specify which
records to use and which changes matter. A schedule does not refresh a
static CSV. Start `walnut --db ./project.db worker` in another terminal
with the same workspace. Check `/tasks` and use `/cancel ID` to stop a
schedule. [Schedule options and recovery](docs/manual.md#automate).

## Work with other Walnuts

Ask for independent reviews of different files, then ask the team to
reconcile conflicting findings. Check `/tree`, `/results` and `/evidence`.
[Team permissions, budgets and isolation](knowledge/teams.md).

## Call Walnut from another agent

Use `walnut run` for a single turn with structured output. Omit `--text`
for JSON. [Attachments, session handling and error codes](docs/manual.md#call-walnut-from-another-agent).

## Privacy and control

**Local storage is not local inference.** Prompts, imported values,
file excerpts, tool results and earlier context can go to model providers.
Read the [data flow](docs/privacy.md) before using sensitive information.

- Use a different database per project. `/new` starts a conversation,
  not a data boundary. Review local access and attached tools separately.
- Keep the database, sidecar files, backups and exports private. Undo is
  not erasure. `--fresh` saves a backup. [Data lifecycle](docs/data-lifecycle.md).
- Use [synthetic health records](docs/health-safety.md) only. The example
  demonstrates record checks, not diagnosis, treatment or monitoring.
- Use `walnut --db ./project.db info` to check a workspace and
  `walnut --db ./project.db backup snapshot.db` to save a snapshot.
  [Recovery and limits of undo](docs/manual.md#undo-and-back-up).

## How it works

**Every recurring task is an opportunity to turn inference into computation.**

The Rust runtime keeps a journal in SQLite. The model plans work, Luna
helps select context and check decisions, and the runtime enforces
permissions. Repeated calculations can run as SQL or WebAssembly. This
changes the workspace, not the model weights.

The name starts with WAL, the SQLite write-ahead log. Walnut commits each
tracked change with its journal entry so work can resume after a crash.
[Architecture](knowledge/architecture.md) · [Effect journal](docs/manual.md#the-effect-journal).

### Python in the sandbox

Walnut bundles SQLite, Wasmtime and Lua. It downloads the CPython WASM
interpreter on first Python use. The optional offline demo launcher uses
system Python separately. [Sandbox setup](docs/manual.md#python-in-the-sandbox).

### Luna decisions

[How Walnut selects context, routes requests and checks answers](docs/manual.md#luna-decisions).

## Reference

The [command and runtime manual](docs/manual.md) contains the full guide.

### Manual topics

- <a name="upgrade-a-workspace"></a>[Upgrade a workspace](docs/manual.md#upgrade-a-workspace)
- <a name="chat"></a>[Chat](docs/manual.md#chat)
- <a name="time-and-dates"></a>[Time and dates](docs/manual.md#time-and-dates)
- <a name="remember-preferences-and-find-earlier-work"></a>[Remember preferences and find earlier work](docs/manual.md#remember-preferences-and-find-earlier-work)
- <a name="work-with-files"></a>[Work with files](docs/manual.md#work-with-files)
- <a name="paste-a-file"></a>[Paste a file](docs/manual.md#paste-a-file)
- <a name="undo-and-back-up"></a>[Undo and back up](docs/manual.md#undo-and-back-up)
- <a name="start-over-or-restore-a-workspace"></a>[Start over or restore a workspace](docs/manual.md#start-over-or-restore-a-workspace)
- <a name="give-extra-permissions"></a>[Give extra permissions](docs/manual.md#give-extra-permissions)
- <a name="skip-approvals-for-trusted-work"></a>[Skip approvals for trusted work](docs/manual.md#skip-approvals-for-trusted-work)
- <a name="learn-a-general-calculation"></a>[Learn a general calculation](docs/manual.md#learn-a-general-calculation)
- <a name="answer-with-a-verified-skill-directly"></a>[Answer with a verified skill directly](docs/manual.md#answer-with-a-verified-skill-directly)
- <a name="adjust-learning-in-one-workspace"></a>[Adjust learning in one workspace](docs/manual.md#adjust-learning-in-one-workspace)
- <a name="review-learning"></a>[Review learning](docs/manual.md#review-learning)
- <a name="skills"></a>[Skills](docs/manual.md#skills)
- <a name="executable-skills"></a>[Executable skills](docs/manual.md#executable-skills)
- <a name="schedules"></a>[Schedules](docs/manual.md#schedules)
- <a name="run-due-work"></a>[Run due work](docs/manual.md#run-due-work)
- <a name="webhooks-and-secrets"></a>[Webhooks and secrets](docs/manual.md#webhooks-and-secrets)
- <a name="the-exec-tool"></a>[The `exec` tool](docs/manual.md#the-exec-tool)
- <a name="inspect-a-turn-and-recover-evidence"></a>[Inspect a turn and recover evidence](docs/manual.md#inspect-a-turn-and-recover-evidence)
- <a name="lua-in-the-sandbox"></a>[Lua in the sandbox](docs/manual.md#lua-in-the-sandbox)
- <a name="webassembly-modules"></a>[WebAssembly modules](docs/manual.md#webassembly-modules)
- <a name="workspace-files"></a>[/workspace files](docs/manual.md#workspace-files)
- <a name="try-a-change-in-a-copy"></a>[Try a change in a copy](docs/manual.md#try-a-change-in-a-copy)
- <a name="compiled-skills"></a>[Compiled skills](docs/manual.md#compiled-skills)
- <a name="the-effect-journal"></a>[The effect journal](docs/manual.md#the-effect-journal)
- <a name="permissions"></a>[Permissions](docs/manual.md#permissions)
- <a name="recovery"></a>[Recovery](docs/manual.md#recovery)
- <a name="context-and-caching"></a>[Context and caching](docs/manual.md#context-and-caching)
- <a name="commands"></a>[Commands](docs/manual.md#commands)
- <a name="settings"></a>[Settings](docs/manual.md#settings)
- <a name="environment-variables"></a>[Environment variables](docs/manual.md#environment-variables)
- <a name="exit-codes-for-walnut-run"></a>[Exit codes for `walnut run`](docs/manual.md#exit-codes-for-walnut-run)
- <a name="learn-more"></a>[Learn more](docs/manual.md#learn-more)

[Product and architecture spec](walnut-spec.html) · [Knowledge index](knowledge/index.md)

## Development

Read [AGENTS.md](AGENTS.md) before changing the runtime. Run the
the smoke suite (`python3 smoke/run.py --bin target/ci/walnut`).
See [formal checks](formal/README.md) and [implementation learnings](learnings.md).

## License

Walnut uses the [MIT License](LICENSE).
