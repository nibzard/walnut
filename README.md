<p align="center">
  <img src="logo.svg" alt="Walnut, a smiling round walnut with a leaf" width="180">
</p>

# Walnut

Walnut is a personal AI agent you can carry around in a SQLite file.

Run the same binary against two different files and you can meet two very
different Walnuts. One knows the history of your research and argues with
your conclusions. The other runs a tiny museum of things you found on the
street. It takes its job very seriously.

You shape Walnut by talking to it. It can remember how you like to work,
build tables for what it learns, and write little programs it can use again.
The conversations, memories, and code travel together.

That's the idea behind Walnut. **The software you use every day should be
yours to reshape.**

[Quick start](#quick-start) · [Take it with you](#take-it-with-you) ·
[How it works](#how-it-works) · [Manual](docs/manual.md)

## Quick start

On Linux, install Rust 1.97 or later, Cargo, and a C compiler.
Set `OPENAI_API_KEY` in your shell, or add a provider in the first chat. Model calls can cost money. Your provider
can receive messages, file excerpts, and tool results.
See [what leaves your machine](docs/privacy.md).

From the repository root, build Walnut and open a fresh workspace.

```sh
cargo build --release --locked
export PATH="$PWD/target/release:$PATH"
walnut --db museum.db
```

### Give it a personality

Enter these lines one at a time in chat.

```text
/remember You curate the Museum of Things Found on the Street. Write like a natural historian. Never break character.
/remember I collect things in Zagreb. Leave unknown dates and origins blank.
Our first acquisition is a single brass key found at the last tram stop in Dubrava. Start a catalog in SQLite and write the exhibit label.
```

Walnut decides how to organize the collection. Use `/history` and
`/show TURN` to see the code it ran. Then give it a rule of your own.

```text
Save a skill called accession. For each find, check the catalog for a possible match before adding it. Give each object a number and a label of at most 25 words.
/skill accession
```

### Change your mind

Start a fresh conversation in the same workspace.

```text
/new
Use accession. I found another brass key at the last tram stop in Dubrava. What do you need to know before you add it?
```

Look for the first key in Walnut's answer. Now tell it how the two differ.

```text
This one has a red thread tied through it. Add it as a separate object.
Update accession so we always record distinguishing marks. Add that field to the catalog and fill in what we know about both keys.
```

Inspect `/memory` and `/skill accession`. You can change the curator's voice
without touching the catalog. You can also change the catalog without
rebuilding Walnut.

## Take it with you

Type `/exit`, then save a consistent snapshot. SQLite can keep recent
writes in a separate log, so use the backup command to get one file.

```sh
walnut --db museum.db backup pocket.db
```

Copy `pocket.db` to another machine with Walnut installed and model access
configured. Run `walnut --db pocket.db` and ask for a guided tour.
Then try hiring a different curator in the copy.

```text
/remember Give tours from the point of view of the first object we cataloged.
Give me the tour again.
```

The original curator is still at work in `museum.db`.

Keep snapshots private. They include other conversations in the same
workspace and a [history of changes](docs/privacy.md#a-record-has-more-than-one-copy), even after
undo. Use a separate database when you want a separate Walnut.

## How it works

The model gets one general tool, `exec`, and decides how to solve the problem. It can query SQLite,
write Lua or Python, run WebAssembly, or call a skill.

SQLite is the workspace. The model can create tables, inspect its own
procedures, and edit them. Rust checks permissions and records the results
of each step. A skill can tell Walnut how to do something. It can't grant
permission to do it.

<a name="python-in-the-sandbox"></a>
The Rust binary includes SQLite, Lua 5.4, and Wasmtime. Python runs in a
[WebAssembly sandbox](docs/manual.md#python-in-the-sandbox). Walnut downloads
CPython on first use. The model runs separately.

### Turn repeated work into code

Some skills start with a request like "save this procedure." Others come
from the work itself. Ask for the objects found in the last 30 days, then
in the last 90. Walnut can propose one program with the number of days as
its input. It keeps the program only if it gives the same answers as the
original work, also for an input that it did not see before.

You still get to decide whether the program makes sense. For the museum,
the date you found a key and the date you cataloged it could be years apart.
[How Walnut checks a program](docs/manual.md#learn-a-calculation).

## Work in chat

Run `walnut --db museum.db` to return to the museum. Without `--db`,
Walnut uses `WALNUT_DB` or defaults to `~/.walnut.db`.

| Command | Action |
| --- | --- |
| `/history`, `/show TURN` | Inspect the question, tool calls, and results. |
| `/memory`, `/remember TEXT` | Inspect or save preferences. |
| `/overview` | Review saved files and recent skill runs. |
| `/attach PATH` | Import one file. |
| `/skills` | Browse saved procedures. |
| `/providers` | Add providers and keys, and choose the model of each role. |
| `/model`, `/team` | Choose the main model and configure workers. |
| `/board` | Read the team's findings. |
| `/resume` | Continue an unfinished turn from the last recorded step. |
| `/undo` | Review and reverse tracked changes. |
| `/whatsnew` | Read release highlights and try an example without a model call. |
| `/help all`, `/exit` | List all commands or leave chat. |

## Try the examples

[Teach the recurring analyst](examples/recurring/README.md) to flag traffic losses on each import.

Explore the [fictional datasets](examples/README.md) with worked answers.
Trace a [claim through conflicting sources](examples/research/), build a
[study plan](examples/learning/), or check [missing nights in a sleep log](examples/health/).
Use only [synthetic health records](docs/privacy.md#health-and-other-sensitive-records).

## Go deeper

- [Run a team](knowledge/teams.md) to review files in parallel and compare findings.
- [Schedule a check](docs/manual.md#automate) with `walnut worker`. A schedule reads the data you supply. It cannot refresh a static file on its own.
- <a name="call-walnut-from-another-agent"></a>[Call Walnut from another agent](docs/manual.md#call-walnut-from-a-program). Omit `--text` for JSON output.
- Read the [design principles](knowledge/projects/walnut/intent.md) and the [research notes](knowledge/index.md).

## Development

[AGENTS.md](AGENTS.md) has the rules and the checks to run before a commit.

## License

Walnut uses the [MIT License](LICENSE).
