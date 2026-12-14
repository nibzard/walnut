# MCP client

Research date: 2026-12-14. Branches: `feat/mcp-client`, `feat/mcp-followups`.

Walnut acts as a Model Context Protocol (MCP) client. MCP is optional. The
owner registers servers once for the workspace. Each chat attaches only the
servers that it needs. Only attached servers add text to the model context.

## Sources

- [MCP specification 2025-06-18](https://modelcontextprotocol.io/specification/2025-06-18)
- [MCP stdio transport](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports#stdio)
- [MCP tool annotations](https://modelcontextprotocol.io/specification/2025-06-18/server/tools#tool-annotations)
- [MCP Streamable HTTP transport](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports#streamable-http)
- [MCP prompts](https://modelcontextprotocol.io/specification/2025-06-18/server/prompts)
- Python MCP SDK 1.x FastMCP as the Streamable HTTP test server. SDK 2.3.0
  renamed FastMCP to `MCPServer`, so the test pins `mcp<2`.
- Live probe of `ohya mcp` v0.10.0 on this device with a temporary database.

## Verified findings

- `ohya mcp --db /tmp/x.db --observe off` answers `initialize`, `tools/list`
  and `tools/call` over stdio in 89 ms in total, including the process start.
  A new process for each call is fast enough for the first version.
- Ohya marks `sql` with `readOnlyHint: true` and `annotate` with
  `readOnlyHint: false, idempotentHint: true`. Both tools return
  `structuredContent`.
- Ohya sends `instructions` in its `initialize` result and lists three
  resources under `ohya://guides/`.
- The existing WASM `host_call` path commits a pending effect row, releases
  the SQLite lock, calls `tools::run_subcall`, and saves the response. MCP
  calls use this path. Network and process work stay outside write
  transactions.
- After a crash, the WASM kernel runs a pending `host_call` again. That is
  not safe for MCP tools with side effects. The `approved` marker in `_log`
  and `recovery::may_start` give at-most-once behavior. MCP calls use them.
- `branch_race` candidates run with `replay: false`. They can make
  `host_call`s. MCP tools with side effects must not run in branches.
- Rust MCP SDKs depend on tokio. Walnut is synchronous. A small
  newline-delimited JSON-RPC client fits the code base better.
- Delegated agents run in worker threads of the chat process during the
  parent turn. `_team_budgets.scope` holds `turn:N`, where `N` is the parent
  chat turn. Walnut finds the parent chat from it.
- Ohya lists three prompts. When Walnut fills each required argument with a
  `{name}` placeholder, `prompts/get` returns a usable template.
- SQLite drops the JSON subtype of a scalar subquery. Wrap it in `json()`
  before you put it in `json_object`.

## Smoke checks on 2026-12-14

All checks used `ohya mcp --db /tmp/mcp-probe/hub.db --observe off` and a
temporary Walnut workspace.

- `walnut mcp add`, `list`, `tools`, `call`, `policy`, `auto` and `remove`
  work. A bad command or name fails with a clear message.
- A model turn found the tool in `_mcp_tools` and called it with
  `request("mcp_call")`. A second turn used Python `mcp()` and `mcp_read()`
  in one exec. Each call has an `approved` row and a `_wasm_effects` row.
- Gates: a server that is not attached is refused. `reads` runs `sql` and
  refuses `annotate` without an approver. `allow` runs `annotate`. A detach
  in a chat overrides `auto`. An MCP `isError` result reaches Python as data.
- In an interactive chat with policy `ask`, Walnut asked for approval and
  ran the call after `yes`.
- The `/mcp` picker and `/mcp NAME` work through a pseudo-terminal. The
  banner shows the attached servers.
- A snapshot of a real workspace moved to schema version 7 with all rows
  and passed `PRAGMA integrity_check`.
- Prompts: Ohya's three prompts became skills `mcp-ohya-*`. A refresh
  updated unedited skills, kept an edited skill, and did not recreate a
  deleted skill. `walnut mcp remove` deleted only unedited skills. A new
  import skipped a name that an existing skill used.
- Streamable HTTP: two FastMCP servers on loopback, one with SSE responses
  and one with JSON responses, both behind a bearer token. Without the
  header, `add` reports HTTP 401. A literal token in a credential header is
  refused. With `{{secret:demo_token}}`, discovery, prompt import, a
  read-only call and a write call work in both modes. Calls took 15 to 80 ms.
- Delegated agents: in a chat with `ohya` attached, a child agent called the
  `sql` tool. The chat showed the three choices. "Allow all agents" saved a
  `*` row and the child got 42. In a new chat, "Deny" saved a row for that
  agent with `allowed = 0`, and the parent reported the denial.

## Design

```text
Owner CLI                    Chat                      Model
walnut mcp add/refresh  ->   /mcp picker          ->   developer note lists
_mcp_servers, _mcp_tools     _mcp_chats(session)       attached servers only
                                                       |
                                     Python mcp(...) / request("mcp_call")
                                                       |
                             attached? policy? approval? at-most-once marker
                                                       |
                       stdio process, or Streamable HTTP (JSON or SSE)
```

### Tables

- `_mcp_servers(name, argv, url, env, headers, policy, auto, title, version,
  protocol, instructions, error, refreshed_at)`. A server has `argv` or
  `url`, never both. Only the owner writes this table. `env` maps
  environment names to secret names. `headers` holds header templates such
  as `Bearer {{secret:NAME}}`. A secret works only when its hosts list
  contains `mcp:NAME`, or the URL host for HTTP.
- `_mcp_tools(server, name, title, description, input_schema,
  output_schema, read_only, destructive, idempotent)`.
- `_mcp_resources(server, uri, name, description, mime_type)`.
- `_mcp_chats(session, server, attached)`. An explicit choice for a chat
  overrides `_mcp_servers.auto`.
- `_mcp_delegates(session, server, agent, allowed)`. The user's answer for a
  delegated agent. `agent` is the agent session, or `*` for all agents of
  the chat. Detaching the server from the chat deletes the rows.
- `_mcp_prompts(server, name, skill, section, upstream, imported)`. Tracks
  each imported prompt skill. `imported` is the text that Walnut wrote last.
  `upstream` is the newest text from the server.
- `_mcp_oauth(server, issuer, auth_url, token_url, client_id, client_secret,
  scope, access_token, refresh_token, expires_at)`. Stores OAuth 2.1 tokens
  for remote HTTP servers. Not exposed to the SQL sandbox.

The model can read these tables. The SQL sandbox blocks writes to every
table that starts with `_`.

### Configuration

1. `walnut mcp add NAME [--policy ask|reads|allow] [--auto] [--env KEY=SECRET] -- COMMAND ARGS...`
   or `walnut mcp add NAME [...] [--oauth] [--header 'Name=Value'] --url URL`
2. `walnut mcp auth NAME [--scope SCOPE] [--client-id ID] [--no-browser]` and `walnut mcp logout NAME`
3. `walnut mcp list`, `tools [NAME]`, `prompts [NAME]`, `refresh [NAME]`
4. `walnut mcp policy NAME ask|reads|allow`, `walnut mcp auto NAME on|off`
5. `walnut mcp remove NAME`
6. `walnut mcp call NAME TOOL [JSON]` runs one tool as the owner for a smoke check.
7. In chat, `/mcp` opens a picker that attaches and detaches servers. `/mcp NAME` toggles one server.

### Policy

| Policy | Read-only tools and resources | Other tools |
| --- | --- | --- |
| `ask` (default) | ask | ask |
| `reads` | run | ask |
| `allow` | run | run |

`--yolo` skips per-call approval prompts on attached servers (it still asks
before a delegated agent first uses a server). Branches cannot ask and run only
read-only tools. Replay checks never call MCP servers. See
[Replay-verified skills](#replay-verified-skills).

### Delegated agents

A delegated agent gets no MCP servers by default. Its developer message lists
the servers of the parent chat and its access status. On its first call to
one of them, the parent chat shows three choices:

1. Allow this agent and this call.
2. Allow all agents in this chat.
3. Deny this agent.

The answer counts as approval for that call. Later calls follow the server
policy. A lock lets only one agent prompt at a time. Isolated-branch tasks read
and persist delegate grants in the main workspace database as well as the branch
copy. If no user is present, for example in `walnut worker`, the call is
refused. YOLO does not skip this prompt.

### Prompts as skills

On refresh, Walnut calls `prompts/list` and `prompts/get` with a `{name}`
placeholder for each required argument. It saves each prompt as the text
skill `mcp-SERVER-PROMPT`. The section holds the description and the body
holds the arguments and messages. Walnut updates a skill only while it still
matches the text that Walnut wrote. It keeps edited skills, does not
recreate deleted skills, and skips names that other skills use.

### HTTP and OAuth 2.1

Walnut posts each JSON-RPC message with `Accept: application/json,
text/event-stream`. It reads a JSON body or an SSE stream, and stops reading
SSE after the response to its request. It sends `Mcp-Session-Id` and
`MCP-Protocol-Version` after `initialize`, and deletes the session at the
end. Secrets in headers and OAuth endpoints need HTTPS, except on loopback hosts.

For OAuth-protected remote servers (`walnut mcp add --oauth --url ...` or
`walnut mcp auth NAME`), Walnut discovers Protected Resource Metadata (RFC 9728)
and Authorization Server Metadata (RFC 8414 / OpenID Configuration), registers
a dynamic client (RFC 7591) when `--client-id` is omitted, runs Authorization
Code + PKCE (`S256`) with `resource` (RFC 8707) over a loopback callback, and
refreshes expiring tokens automatically via `refresh_token`. `walnut mcp logout NAME`
clears stored tokens.

### Warm stdio pool

When `mcp_pool` is `1` (default `0`), stdio server processes stay open across
calls in the same process for up to 60 seconds and close on `program_clear()`
or `walnut mcp remove`. Across 5 sequential Python `mcp()` calls to a mock
stdio server, `mcp_pool=0` ran 5 `initialize` handshakes in `0.233 s`, while
`mcp_pool=1` ran 1 `initialize` handshake in `0.135 s`.

Tool annotations come from the server, so they are hints. The owner trusts
the server when the owner adds it, and can tighten the policy at any time.

### Recovery

Before a call starts, Walnut commits an `approved` row to `_log` for the call
ID. If Walnut stops before it saves the result, a resumed turn refuses to run
a tool that is not read-only again. It tells the model to check the outcome.
Read-only tools and resource reads can run again.

### Large results

`request("mcp_call")` and `request("mcp_read")` return at most `max_chars`
characters to the model. When the text is longer, Walnut saves the full
JSON result as `/workspace/mcp/SERVER/tool-NAME-DIGEST.json` (or
`resource-...`) in `fs_entries` and `fs_blobs`. The output shows the start
of the text and the path. The file and the journal result commit in one
transaction, and `walnut undo` removes the file. Results larger than
`mcp_spill_bytes` (16 MiB), or results that would take the workspace over
48 MiB, are only clipped. The Python workspace limit is 64 MiB. Python
`mcp()` still returns the full result directly.

### Replay-verified skills

A Python skill can call `mcp()` and `mcp_read()` for read-only tools and
resources.

1. During verification, each MCP request gets the response that was
   recorded in `_wasm_effects` for the case's original exec. The match
   uses the operation and the arguments, independent of key order. No
   server runs. A request without a recorded response fails the check.
2. A tool that `_mcp_tools.read_only` does not mark read-only fails the
   check, in verification and in live runs.
3. A live run of the verified skill uses the normal gates: attached
   server, policy, approval, and the `approved` marker. Walnut ends the
   read transaction of the skill before the call, saves the response in
   `_wasm_effects` under the skill call ID, and starts a new read
   transaction.
4. Walnut does not compile or accept a WASM accelerator for a skill whose
   code mentions `mcp`. An accelerator cannot fetch live data.

Verified-skill live MCP calls pause both the Python worker `epoch_deadline`
and `replay::compute`'s 10-second deadline while the MCP RPC executes, so slow
servers (verified with a 10.5 s live MCP sleep completing in 10.64 s) do not
trigger `WASM timeout`.

### Context

The developer message lists only attached servers. It gives the tool names
when there are 12 tools or fewer, and the tool count otherwise. It points the
model at `_mcp_tools` and `_mcp_servers.instructions` for details. Servers
that are not attached add no text.

## Smoke checks for the follow-ups on 2026-12-14

All checks used a 40-line stdio MCP server in Python with tools `big`
(read-only, returns `n` characters), `price` (read-only, structured
content) and `poke` (not read-only). A stub Responses API server sent the
`exec` calls.

- `request("mcp_call")` for 20,000 characters returned 7,996 characters
  with the path. A later Python exec loaded the file and counted 20,000
  characters. A 50-character result was returned unchanged.
- `walnut undo` for the turn removed the saved file.
- A proposal `double-price` with cases from two turns that called
  `price` for AAA and BBB was saved. Verification on a later CCC turn
  passed. The server got no calls during either check. No WASM artifact
  was created.
- `skill double-price "BBB"` called the server once, wrote an `approved`
  row and a `_wasm_effects` row, and returned 50.
- A proposal that called `poke` failed with "verified skills call only
  read-only MCP tools". A proposal that changed the arguments failed
  with "replay has no recorded MCP result".
- `request("replay", {"result": N})` for an MCP exec returned the
  recorded value without a server call.
- A version 7 workspace moved to version 8. The seeded `specialize`
  skill got the MCP sentence. `PRAGMA integrity_check` returned `ok`.

## Open questions

- HTTP calls cannot be interrupted mid-socket-read with Ctrl+C; only
  `mcp_timeout` stops an in-flight blocking read (`runtime::interrupted()`
  is checked before each request and between SSE lines).
