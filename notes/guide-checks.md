# Release and guide records

The [release checklist](../benchmark/README.md#checks-before-a-release)
names each check. This file holds the method of the guide checks, the check
that needs a person, and the record of the current releases. The records
before `v0.5.0` are in the git history of this file.

## Method

Seven scripts in `benchmark/guide/` check the statements of the
[HTML guide](../docs/index.html). Run
`python3 benchmark/guide/all.py BINARY` from the repository root to run
all seven. Each script takes the path of the binary as its first
argument, so one script runs on each build. Each script has these parts:

- A loopback HTTP server for the model. It answers the decisions route
  and the responses route of the provider. A plan gives each reply: a
  final text, or one `exec` call with a language and code. For a slow
  reply, the server takes the reply from the plan, then waits.
- A private home folder, a private temporary folder, and a new workspace
  file for each script. The scripts copy the example files of the
  repository into each working folder.
- A server for the Model Context Protocol (MCP) in pure Python on
  loopback, for the calls of the model.
- A pseudo-terminal with 40 lines and 100 columns for the four scripts
  that drive a conversation. Read the output until a pattern appears and
  the output is quiet. Answer a pending question before you type a
  command.
- A real signal for Ctrl+C and for a crash. The child runs in a new
  session, so byte `0x03` on the terminal sends it no signal. Send
  `SIGINT` and `SIGKILL` to the child process. Else the turn runs to its
  end, and the test shows nothing.

No Walnut executable opened the local workspace. The scripts used
invented inputs. The provider reported scripted usage, so the checks
show no cost, latency, or quality of a live model.

| Script | Chapters of the guide |
| --- | --- |
| `s1.py` | Where your data lives, spreadsheets, saved files, files for scripts, undo and backup, model and effort, schedules, webhooks, teams, sessions |
| `s2.py` | `walnut run`, its options and exit codes, permissions, webhooks |
| `s3.py` | Connect tool servers with MCP |
| `s4.py` | A conversation: start, commands, an answer, the first read of a local file |
| `s5.py` | A conversation: attach an MCP server and approve a call |
| `s6.py` | An interrupt, a crash, the lease, `/resume`, and local files in a resumed turn |
| `s7.py` | The question for a command and for a file edit, `r`, Enter, and `--review` |

## The check with a real provider

The row Authorization has no passing result from a real provider yet.
Only a person can do the check, because a person must sign in and must
approve a call.

The kit for the person is in `~/.cache/walnut/authorization-kit/`. It
holds `7e0528ab…` and the copies of `benchmark/authorization.py`,
`benchmark/mcp.py`, and `smoke/fake_provider.py`. The three copies are
identical to the files of `927e86f`. The script `check.sh` runs
`authorization.py` with `--url` and that executable. The runtime of
CPython is at `~/.cache/walnut/cpython-wasi`. I run the kit against the
mock provider in a pseudo-terminal. No browser reaches Walnut. A typed
address completes the sign-in. The record shows `9/9 checks passed`.

1. Create a dedicated account at Notion `https://mcp.notion.com/mcp`,
   Linear `https://mcp.linear.app/mcp`, or Sentry
   `https://mcp.sentry.dev/mcp`. The account must hold no data of value.
2. Open a terminal on this computer. Run
   `~/.cache/walnut/authorization-kit/check.sh URL` with the address of
   that provider. Put no period at the end. The shell must hold
   `OPENAI_API_KEY`, because step 2 of the script needs the model.
3. Open the link in a browser on any computer. Sign in with the
   dedicated account and approve the access. The last page of the
   sign-in does not open in the browser. Copy its full address from the
   address bar.
4. Paste the address into the terminal and press Enter. The script
   then calls one read-only tool and opens a chat. When the chat asks
   about the agent, type `1` and press Enter. The answer `2` fails the
   check. When the script says that the turn ended, type `/exit` and
   press Enter. Send no other message in that chat. If no read-only tool
   takes no arguments, the script lists the tools and asks for one name
   and its arguments.
5. Tell the agent when the script ends. The last line of the record
   `~/.cache/walnut/authorization/result.txt` must be
   `9/9 checks passed`.

The result of the tool call goes to the model provider. That is the
behavior that the check approves. Use a dedicated account for that
reason. The record holds the digest of the executable and no token. Step
3 of the script signs out. At the start, the script moves the old folder
beside it and adds the time to its name.

## The release v0.5.0

Date: 2026-12-23. The tag `v0.5.0` is commit `a59c21a`. The version 0.4.0
has no tag and no release. The archive is `287be5e2ab23be2b` and the executable
is `eb5ab724308ffed8`. The
[release](https://github.com/nibzard/walnut/releases/tag/v0.5.0) has the
archive and its checksum. A copy is in `~/.cache/walnut/release-v0.5.0/`.

The checks ran on the package of `3226880`. That commit differs from
`a59c21a` only in three expected files of smoke cases, which had the old
version number. The two packages have the same executable.

| Check | Result |
| --- | --- |
| Upgrade | 243 of 243 checks, once with an old copy and once with a current copy of the real workspace. |
| Guide | 240 of 240 checks. |
| Smoke cases | 151 of 151 cases. Three MCP cases passed after the change of the expected files. |
| Backup, team, faults | 84 of 84, 32 of 32, and 31 of 31 checks. |
| Permissions, schedules, input | 50 of 50, 91 of 91, and 56 of 56 checks. |
| Tool servers, skills | 33 of 33 and 34 of 34 checks. |
| Messages, request layout, merge by key | 34 of 34, 67 of 67, and 6 of 6. |
| Search and imports | 45 of 45 checks offline. |
| Authorization | 28 of 28 checks against the mock provider. |
| Recovery, WebAssembly, `cargo deny check advisories` | Pass. |
| Formal models | Not run again. The folder `formal/` did not change after `20d4460`. |

The user asked for the release on 2026-12-23. These required results are
missing, so the release is an exception to the rule of the checklist:

1. Authorization at a real provider.
2. The live parts of Search and imports and of Redirects and artifacts.
3. The live comparison.

## The release v0.5.5

Date: 2026-12-24. The tag `v0.5.5` is commit `5395f57`. The archive is
`01a9be0aa47809e9` and the executable is `b536cb6c066b344e`. The
[release](https://github.com/nibzard/walnut/releases/tag/v0.5.5) has the
archive and its checksum. The archive downloaded from the release page
has the same digest as the archive that passed the checks. A copy is in
`~/.cache/walnut/release-v0.5.5/`.
The host has Linux 6.8.0, an Intel i9-12900HK, Rust 1.98.1, and bash
5.2.21. A file that git checks out has mode `664` here and `644` on the
runner of GitHub.

The releases `v0.5.1` to `v0.5.4` have no record here. The tags `v0.5.3`
and `v0.5.4` have no release page. This is the first record for the
changes of `main` from 2026-12-17 to 2026-12-24.

`main` received two merges for this release: `feat/mcp-search-skill` in
`2aa2cbb` and `exp/swarm-harness` in `b1469ff`. The session of
`exp/swarm-harness` stopped at a usage limit of the model provider and
left no report. The branch `feat/make-it-personal` is not merged. That
session brought a curated part to `main` in `080a134`. Of the 70 changed
files of the branch, 30 are on `main` with the same content, 25 are not
on `main`, and 15 differ.

The checks of the merged tree found two defects of the release process.
Two commits repair them before the tag:

- `81a5287` registers the old bodies of the skills `lua`, `local_files`,
  and `research` in `sql/previous-defaults.json`. The commits `9134429`,
  `0d32771`, and `1cc76ae` replaced each body without a registration and
  without a new workspace version. The upgrade check gave 148 of 153
  checks. The smoke case `upgrade-previous-body` holds the repair. A
  workspace at version 33 with the `research` body of `164e32b` gets the
  current body at the next version only.
- `b35a0f7` updates seven scripts in `benchmark/`. They expected the
  messages and the behavior from before the changes of `main`: the form
  of an HTTP error, the text of a chat with an open turn, the third
  question of the route, and the bytes of an export.

The checks ran on the packaged executable.

| Check | Result |
| --- | --- |
| Upgrade | 205 of 205 checks, with four old builds (`v0.5.0`, `v0.5.1`, `v0.5.4`, and `3ec64af`), each plain and edited, and with a copy of the real workspace at version 31. The history of `sql/seeds.json` has 43 commits. |
| Guide | 240 of 240 checks. |
| Smoke cases | 186 of 186 cases. |
| Backup, team, faults | 84 of 84, 32 of 32, and 31 of 31 checks. |
| Permissions, schedules, input | 50 of 50, 91 of 91, and 56 of 56 checks. |
| Tool servers, skills | 33 of 33 and 34 of 34 checks. |
| Messages, request layout, merge by key | 34 of 34, 67 of 67, and 6 of 6. |
| Search and imports | 45 of 45 checks offline. One check is skipped, because Walnut refuses a private address. |
| Authorization | 28 of 28 checks against the mock provider. |
| Recovery, WebAssembly, `cargo deny check advisories` | Pass. |
| Formal models | Not run again. The folder `formal/` did not change after `a59c21a`. |
| Continuous integration | Pass on `f05320a` in the run `51660803848`: format, lint, build, the smoke cases, and the audit of the dependencies. 134 cases ran and passed there. The runner skips 52 cases, because it has no CPython runtime. |

The smoke step of CI was red on `0d32771`. Two cases depend on the host.
`edit-syntax` keeps the full message of bash, and a newer bash adds the
name of the construct. `edit-undo` printed the mode of a file that git
checks out. The commit `f05320a` repairs both after the tag, with no
change of Walnut. The suite then passed here twice: in the repository and
in a tree laid out as on the runner, with each file at `644`, umask `022`,
and a stand-in for the newer bash.

### Live checks

The live checks used `zai/glm-5.4` for the model. Each turn had a private
home folder and a new workspace.

- **Web search.** I asked for the current stable version of Rust. The
  search went through the tool server of Z.ai. The answer names `1.101.0`
  and cites `https://blog.rust-lang.org/2026/12/24/Rust-1.101.0`. The API
  of GitHub gives the tag `1.101.0` with the same date. The turn made 6
  calls in 46.1 seconds and used 19,328 tokens. The server rejected two
  calls that sent the argument `query`. The model did not read the schema
  of the tool first.
- **Redirect.** I asked for the final address of the page
  `https://github.com/rust-lang/rust/releases/latest` through
  `fetch_source`. The answer names
  `https://github.com/rust-lang/rust/releases/tag/1.101.0`. Walnut saved
  the page as `Source artifact 1`. `curl -L` gave the same address, and
  the exported page has the digest of the saved file. The turn made 5
  calls in 25.3 seconds and used 12,005 tokens. The model lost three calls
  on programs around `request()`, although the first result had the note.
- **Redirect without a named operation.** The model used `curl` through
  `command` and gave the same answer. The turn made 8 calls in 31.0
  seconds and used 19,348 tokens.

The kit for the person holds the packaged executable. It passes 9 of 9
checks against a mock provider in a pseudo-terminal with a typed address,
also when the tool returns an error. No token stays in the workspace.

The checks found one defect in Walnut on this executable. A help request
for some commands creates and opens the default workspace:
`mcp add --help`, `config --help`, `sql --help`, `skill --help`, and
`chat --help` do so. The last two also ask the model provider for the
Luna route. `walnut --help` and `provider --help` create no workspace.
The defect does not block the release. See [open work](open-work.md).

The user asked for the release on 2026-12-24. These required results are
missing, so the release is an exception to the rule of the checklist:

1. Authorization at a real provider.
2. The live comparison.
