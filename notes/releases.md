# Release records

The [checklist](../benchmark/README.md) names each check. The git history of
this file holds the full record of each release.

## The check with a real provider

The row Authorization has no passing result from a real provider yet.
Only a person can do the check, because a person must sign in and must
approve a call.

The kit is in `~/.cache/walnut/authorization-kit/`. Its script `check.sh`
runs `benchmark/authorization.py --url URL` with the packaged executable.
Against the mock provider it passes 9 of 9 checks.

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

The result of the tool call goes to the model provider, so use a dedicated
account. The record holds the digest of the executable and no token.

## v0.7.2, 2026-12-26

Tag `v0.7.2` points to commit `e6d8ad8`. The archive digest starts with
`b877c913c59bdbed` and the executable digest starts with `966a75e32cb453fb`.
A copy is in `~/.cache/walnut/release-v0.7.2/`. The schema stays at 35.

The packaged executable passed 194 of 194 smoke cases, all 232 guide
checks and the offline release checks. The 200-task premise benchmark
matched the baseline. `formal/` is unchanged since v0.7.0.

The cancel request passed with scripted model replies. Live authorization,
live search and redirects, and the live comparison remain unverified.

## v0.7.1, 2026-12-26

Tag `v0.7.1` points to commit `63b4e8e`. The archive digest starts with
`cddb64fa03d5b297` and the executable digest starts with `d6231dfbeab727b6`.
A copy is in `~/.cache/walnut/release-v0.7.1/`. The schema stays at 35.

The packaged executable passed 193 of 193 smoke cases, all 232 guide
checks and the offline release checks. The 200-task premise benchmark
matched the baseline. `formal/` is unchanged since v0.7.0. A copy of a
workspace from v0.7.0 opened.

The schedules benchmark expected that an open chat never runs a schedule.
It now checks that the chat runs the job, and 93 of 93 checks pass. The
guide checks for tool servers need `WALNUT_GUIDE_MCP_PYTHON`.

Live authorization, live search and redirects, and the live comparison
remain unverified.

## v0.7.0, 2026-12-26

Tag `v0.7.0` points to commit `b332dd5`. The archive digest starts with
`9fa2837bd0685013` and the executable digest starts with `2519a04ba0e7e4f0`.
A copy is in `~/.cache/walnut/release-v0.7.0/`. The schema stays at 35.

The build and the packaged executable each passed 189 of 189 smoke cases.
The 200-task premise benchmark matched the baseline. All eight formal
models passed. The two negative cases produced the expected violations.
The offline release checks passed on the packaged executable. The import
adapter passed with concurrent workers. A disposable workspace from the
previous local installation opened and processed the example once.

All 232 guide checks passed with the calculator's Python environment
for the tool server checks. The authorization
benchmark expected a wrong state to stop sign-in. The client now waits
for a matching response. The corrected benchmark checks that the client
rejects the wrong state and saves no token. All 30 checks passed.

The owner approved an offline release. Live authorization, live search
and redirects, and the live comparison remain unverified.

## v0.6.1, 2026-12-25

Tag `v0.6.1` is commit `d14c3c6`. The archive is `8561e42c2a62eb1e` and the
executable is `b13d66984e2ff9e4`. A copy is in
`~/.cache/walnut/release-v0.6.1/`. It fixes the help requests that opened or
changed a workspace.

All offline checks passed on the packaged executable, and 173 of 173 smoke
cases passed from a clean clone. `formal/` is unchanged since v0.6.0. On the
installed file, help created no file, and a search at the MCP server of
Parallel passed. It opened a copy of a workspace of v0.6.0.

The missing results of v0.6.0 are still missing, with one exception. The
owner had one short chat turn with `gpt-6.2-sol` on v0.6.0, and it worked.

Lesson: the defect list named 5 commands, and a loop over all commands found
21. Test each command when the defect is in a shared rule.

## v0.6.0, 2026-12-25

Tag `v0.6.0` is commit `a107b63`. The archive is `e645c71b896e545f` and the
executable is `a99793e2dbdd72c5`. A copy is in
`~/.cache/walnut/release-v0.6.0/`. It reads only schema 35.

All offline checks passed on the packaged executable. The smoke suite passed
173 of 173 on the installed file. These live checks passed on the installed
file, without a model: a search at the MCP server of Parallel, the download
of CPython and a Python program, a backup and a restore, and a chat in a
terminal. It refused a workspace of schema 31 and left the file unchanged.

These required results are missing:

- **Every live turn of a model.** OpenAI returned `credit_balance_exhausted`.
  Z.ai returned a limit that resets on 2026-12-30. In place of it, a local
  server captured the requests of v0.5.5 and v0.6.0. The paths, headers, and
  keys were identical. The content differed only in session IDs, times, one
  example name, and the count of skills.
- The live comparison of two builds, for the same reason.
- The sign-in at a real provider.

Lesson: two smoke cases passed in the worktree that made them and failed in
another one. `.gitignore` hid their `.db` files. Run the suite from a clean
clone before you tag.

## v0.5.5, 2026-12-24

Tag `v0.5.5` is commit `5395f57`. The archive is `01a9be0aa47809e9` and the
executable is `b536cb6c066b344e`. A copy is in
`~/.cache/walnut/release-v0.5.5/`. It reads a workspace up to schema 33 and
upgrades older ones. **Keep it to open an old workspace**, because later
builds have no upgrade code.

All offline checks passed on the packaged executable. The live checks used
`zai/glm-5.4`: a cited web search (6 calls, 46 seconds, 19,328 tokens) and a
redirect with a saved page (5 calls, 25 seconds, 12,005 tokens).

Two required results are missing, by a decision of the owner: the sign-in at
a real provider, and the live comparison of two builds.

Lessons:

- Two smoke cases passed here and failed in CI. They printed the version of
  bash and the mode of a file.
- Seven scripts in `benchmark/` expected old messages. Change them with the
  message.

## v0.5.0, 2026-12-23

Tag `v0.5.0` is commit `a59c21a`. The archive is `287be5e2ab23be2b` and the
executable is `eb5ab724308ffed8`. All offline checks passed. The same two
results are missing.
