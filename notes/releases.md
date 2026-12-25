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
