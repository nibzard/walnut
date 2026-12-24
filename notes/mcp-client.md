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
  the chat. Losing access revokes allow rows and keeps denials, so a
  wildcard cannot broaden access later. Detaching the server from the chat
  revokes that chat's allow rows. `walnut mcp auto NAME off` revokes allow
  rows in chats that only inherited the server. Explicitly attached chats
  keep theirs. Turning `auto` on again restores no grant. A grant saves an
  allow row only while the root chat still has the server attached.
  Decided on 2026-12-15 ([state machines](state-machines.md)).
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
ID. If Walnut stops before it saves the result, a resumed turn refuses a call
with the same call ID. It tells the model to check the outcome. A new call of
the same tool has a new call ID and can run again after the approval. That is
the limitation of the model `McpCallRetry` in `formal/README.md`. Read-only
tools and resource reads can run again. Checked on 2026-12-16.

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

The functions `mcp()` in Python and `walnut.mcp()` in Lua return the full
result to the script. `mcp::shown` does not run for them. The step result of
the script goes through `tools::record`. That function cuts a result at
`max_chars` and adds the note `[Cut: N of M characters. Narrow the output.]`.
Walnut saves no copy of a cut step result. The model must call the tool
again with a narrower return value. Checked on 2026-12-24.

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

When a skill has the name of a server, the line of the server ends with
`; notes in skill NAME`. The note then tells the model to read that skill
before the first call. The `USE` text names the Lua functions
`walnut.mcp` and `walnut.mcp_read`, the Python functions `mcp` and
`mcp_read`, and the `request(...)` form. It says that each function returns
the raw result, and that the model must return only the fields that it
needs. Checked on 2026-12-24.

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

## Guide checks on the release binary

Research date: 2026-12-14. Binary: `walnut` from the release archive
`walnut-v0.2.0-x86_64-unknown-linux-gnu.tar.gz` (binary SHA-256
`25aa0782…4c3041`), not `target/release`, because another session rebuilt
that file from `main` after the tag. The checks support the chapter
[Connect tool servers with MCP](../docs/index.html#mcp) in the HTML guide.
The method was the same as above: a stub Responses API server that sends
scripted `exec` calls, a pseudo-terminal with `pyte`, and mock servers on
loopback.

Verified findings:

- Shell: `walnut mcp add` prints `NAME: N tools, N resources, N prompts as
  skills`. `list` shows the columns `Name Command Policy Auto Tools Prompts
  Refreshed`. `tools` shows the kind `read`, `write`, or `destructive`. A
  tool without annotations is `destructive`.
- A conversation: the banner shows `MCP · none attached · /mcp to choose`
  and `MCP · calculator` after `/mcp calculator`. Policy `ask` shows the
  question with `Walnut asks to use MCP server NAME: call TOOL with …`.
- Without a person: policy `ask` refuses a read-only tool with
  `MCP server NAME needs approval … walnut mcp policy NAME reads`, and
  another tool with `… policy NAME allow`. Policy `reads` runs read-only
  tools. `--yolo` skips the question, but it does not attach a server.
- `mcp_timeout 2` with a 6 s tool returns `MCP checks timed out. Raise
  walnut config mcp_timeout`. `mcp_timeout 0` is accepted and acts as 1 s.
- `mcp_pool 1`: one script with three `mcp()` calls starts one server
  process in 0.69 s. The default starts three in 2.31 s. Any value above
  `0` turns the pool on.
- A result of 9,013 characters returns 8,000 characters and saves the file
  under `/workspace/mcp/checks/`. `walnut undo` removes it. With
  `mcp_spill_bytes 1000`, the result is only cut.
- Recovery: a kill during a call of a tool that is not read-only leaves one
  `approved` row and no result. The resume refuses a call with the same call
  ID with `interrupted during an MCP call`. A new call of the tool runs
  again, so the server can get a second call. A read-only tool runs again
  (7 of 7 checks). Checked again on 2026-12-16 with `benchmark/mcp.py`.
- A branch (`branch_race`) does not run a tool that is not read-only.
- HTTP on loopback: `walnut secret NAME mcp:SERVER` stores a key for one
  server. A secret of another server fails with `secret NAME is not allowed
  for mcp:SERVER`. `--env KEY=SECRET` passes a stored secret to the server
  command. A secret off loopback fails with `MCP credentials require HTTPS`.
- OAuth 2.1 against the mock authorization server: 27 of 27 checks, as
  before the release. A sign-in at a real provider was not exercised.
- A failed `add` keeps the row. A second `add` then fails with
  `NAME exists. Run walnut mcp remove NAME first`. `walnut mcp refresh`
  retries every failed server, so do not register a test server at a public
  address.
- Learned skill: two computations that call `mcp()` become replay examples.
  The proposal and its check make no server call. A run of the skill calls
  the server once and writes an `approved` row.
- Formal checks on `main` at `a0e8d19`: all eight TLA+ configurations pass
  (McpCall: 4,557 distinct states) and all four Lean files check cleanly.

Defects that the checks found:

- `walnut undo TURN` fails with `FOREIGN KEY constraint failed` when a
  later turn saved a file with the same content. `fs_entries.blob_sha256`
  references `fs_blobs(sha256)`, and two files with one digest share one
  blob. The undo runs the statements of the turn from the last to the
  first. It deletes the blob while the later entry still uses it, so the
  transaction stops and changes nothing. To reproduce: `walnut fs write
  /a.txt same`, `walnut fs write /b.txt same`, `walnut undo 1`. The exit
  code is 1. The result was the same in 46 runs. The same failure occurs
  after `walnut fs import FILE /src/a.csv` and `walnut import FILE`. The
  undo of the later turn first works in each case. When the later turn
  only updates the entry, the undo works in each order.

Verified after the first draft of this section:

- `walnut import`, `walnut fs write`, `walnut fs rm` and `walnut fs
  import` record their changes under the id of their row in `_log`
  (`undo::owner_turn`). A later command gets a later id. `walnut undo`
  without an argument undoes the turn with the highest id that still has
  changes. An undo that fails changes no row of `_undo`.

Open questions:

- Resolved on 2026-12-15: the undo keeps a blob that another entry
  uses. `owner::undo` runs the blob deletes after the other statements
  and deletes only blobs with no entry. The blob stays when both turns
  are undone, earlier turn first. Should a later pass remove it?
- One run printed `undid turn 3: 3 changes` for `walnut undo 1` after
  `walnut fs import FILE /y.csv` and `walnut import FILE`. The code in
  `owner::undo` prints the number that the command receives, so the
  output does not agree with the code. 44 later runs of the same steps
  printed `undid turn 1: 3 changes`. The cause is not known.
- `main` (`a0e8d19`) changed the reopen banner after the tag. The guide
  keeps the 0.2.0 text. With an open turn, `main` prints
  `Unfinished turn · /resume to continue` and then
  `Unfinished work · /resume to continue`. Is one line enough?

## Live check against a public server on 2026-12-24

Research date: 2026-12-24. Binary: `target/ci/walnut` from `main` at
`a64ea4e`. Server: the Parallel MCP server at `https://mcp.parallel.ai/mcp`,
with no key. The workspace was a temporary file. Each scripted turn used the
stub Responses API of `smoke/fake_provider.py`. The first checks made seven
tool calls without a key. The checks of the search adapter made three more.
None returned a rate-limit error.

Verified findings:

- `walnut mcp add parallel --url https://mcp.parallel.ai/mcp` finds 6 tools
  in 1.3 s: `find_verticals`, `image_search`, `search_vertical`,
  `web_decisions`, `web_fetch`, and `web_search`. The server marks each tool
  with `readOnlyHint`, so `walnut mcp tools` shows the kind `read` for all
  six. The server offers no resources and no prompts.
- The server answers `initialize` and `tools/call` with an SSE stream. A
  call takes about 1 s.
- The result holds `structuredContent`. Python `mcp()` returns a dictionary
  with the keys `content`, `isError`, and `structuredContent`.
  `request("mcp_call")` shows the JSON of `structuredContent`.
- The text of one `web_search` result had 11,342 characters.
  `request("mcp_call")` gave the model 8,000 characters and saved the full
  result as `/workspace/mcp/parallel/tool-web_search-<digest>.json`.
- Walnut sends a URL with its query string in each POST. `--url
  'https://mcp.parallel.ai/mcp?tools=web_search,web_fetch'` gave 2 tools.
- With policy `reads` and `--auto`, a turn of `walnut run` called a tool
  with no person present. Without `--auto`, the call failed with "MCP server
  parallel is not attached to this chat". With policy `ask`, the call failed
  with "MCP server parallel needs approval".
- The note for the attached server adds 706 characters to the developer
  message.
- `walnut mcp add` accepts the header `x-parallel-mcp-config` with a literal
  JSON value. The server then answered HTTP 401 with "Connection settings
  (x-parallel-mcp-config) need sign-in". The failed `add` kept the row. A
  literal value in a header with a key is refused before the insert.
- `POST {}` to `https://mcp.parallel.ai/mcp?login` returns HTTP 401 with
  `WWW-Authenticate: Bearer resource_metadata=...`. The Protected Resource
  Metadata names the authorization server
  `https://platform.parallel.ai/getServiceKeys`, an issuer with a path. Its
  `.well-known/oauth-authorization-server` answers HTTP 307 to a sign-in
  page. Its `.well-known/openid-configuration` answers HTTP 200 with the
  endpoints. In the source of ureq 3.6.0, a limit of 0 redirects returns
  the 307 response without an error. Walnut then tries the second address.
  The metadata lists a `registration_endpoint`, the method `S256`, and the
  method `none`. Only `curl` made these requests; `walnut mcp auth` was not
  run.
- The site search for agents at
  `https://docs.parallel.ai/.well-known/search?q=...` answers HTTP 200 with
  `text/markdown`. `request("fetch_source", {"url": ...})` saved the result
  as a source artifact.

### The search adapter against the same server

Research date: 2026-12-24. Binary: `target/ci/walnut`, built from the
working tree before commit `622bbc7`, which holds the setting `search_args`.
The same server, with no key. The query was "SQLite window functions".

Commit `c552736` lets `search_model` name an MCP tool. Then `mcp::search`
in [src/mcp.rs](../src/mcp.rs) builds the arguments and reads the result.
Verified findings:

- `walnut config search_model mcp:parallel/web_search` fails. The turn
  returns `error: parallel: Missing required argument: search_queries. ...
  Retry: keep your objective and add search_queries.` The adapter puts the
  query in the first property of type string, `objective`. The type of
  `search_queries` is an array, so the adapter does not send it. The runtime
  builds the arguments, so the model cannot apply the advice of the server.
- With `search_args={"search_queries": ["SQLite window functions"]}` the
  call succeeds in 0.99 s. The model gets 10 rows of a URL and a title, in
  1,196 characters. Each row has an empty body. The adapter reads the body
  from `content`, `snippet`, `description`, or `text`. This server uses
  `excerpts`. `search_args` is one setting, so each later query reuses the
  same `search_queries` value.
- `search_model=mcp:parallel` with no tool name selects `image_search`,
  the first tool with a name that has "search".
- Python `mcp('parallel', 'web_search', {'objective': ..., 'search_queries':
  [...]})` succeeds in 0.95 s. The result has 28,344 characters and 10
  results with 11,688 characters of excerpts.
- `src/` has no line that names this server. The lines with "parallel" are
  `std::thread::available_parallelism` and the description of `exec`.
- For this server, `_mcp_tools.description` has 3,270 characters in total,
  `input_schema` has 10,124 characters, and `_mcp_servers.instructions` has
  2,587 characters. The note for the attached server lists only the tool
  names.

Open questions:

- The sign-in with `--oauth` was not run. It needs a browser and an account.
  The value of `read_only` for `web_research` is not known. If the server
  does not mark the tool read-only, policy `reads` asks for each call.
- The rate limit of calls without a key is not known. The response headers
  show no limit.
- The scripted turns had the arguments in their code. It is not known if a
  live model writes the correct arguments when only the tool names are in
  its context.

### The model writes the call in Lua

Research date: 2026-12-24. Binary: `target/ci/walnut` from the branch
`feat/mcp-search-skill`, built from the tree of commit `164e32b`. The
same server, with no key.

The adapter could not build the arguments of a tool that it does not know.
Commit `164e32b` removes `mcp::search`, `search_tools`, and the setting
`search_args`. The model reads the schema in `_mcp_tools` and writes the
call. For that, the Lua guest has three functions: `walnut.mcp(server, tool,
arguments)`, `walnut.mcp_read(server, uri)`, and `walnut.host(operation,
arguments)`.

Verified findings:

- `walnut.mcp('parallel', 'web_search', {...})` passed in Lua, with no
  CPython runtime. The turn took 1.09 s, and the call took 1.05 s.
- The result table has the keys `content`, `isError`, and
  `structuredContent`. `content` has one text of 15,227 characters, which is
  JSON of the same object as `structuredContent`. That object has
  `results` (10 items with `url`, `title`, `publish_date`, and `excerpts`),
  `search_id`, `session_id`, `warnings`, and `metadata`. The table has
  31,463 characters as JSON, because the data is in two keys.
- `return r` returns more than `max_chars`. The model gets the first 7,948
  characters and the cut note. `return r.structuredContent.results` is also
  longer than `max_chars`. The model must select fields in Lua.
- A result with `isError: true` is data. `walnut.mcp` raises an error only
  when the call fails. Examples are a server that is not attached and an
  unknown tool. `pcall(walnut.mcp, ...)` catches the error and returns the
  message.
- `walnut.mcp_read` and `walnut.host('mcp_read', ...)` return the same
  resource envelope: `contents` with `uri`, `mimeType`, and `text`.
- Walnut refuses an unknown tool before it connects to the server. The
  error is `unknown tool NAME on SERVER. Check _mcp_tools or ask the owner
  to run walnut mcp refresh SERVER`.
- `walnut.host` for an operation that does not start with `mcp_` needs the
  grant `local` or `ask`. A Python line that is only `request(...)` needs
  no grant and starts no CPython.
- The smoke case `mcp-lua` runs with no CPython runtime. It covers a tool
  call, a tool error, a caught error, a resource read, a call from a chat
  that is not attached, and the cut note.

Design of the **Web search** role:

- The menu lists each registered server that has a tool with "search" in
  its name. `search_model` is then `mcp:SERVER`.
- The selection attaches the server to the chat and sets `auto` to 1, so
  that each new chat gets the server. A policy `ask` becomes `reads`.
- `request("search_sources")` with that value returns an error that tells
  the model to call the tool in code.
- The Z.ai option registers `zai-search` with policy `allow`. It also
  saves the skill `zai-search` in one row: the description is in
  `section`, and the text is in `body`. Thus `exec skill zai-search`
  returns the error that tells how to read a skill. The description
  names the argument `search_query`, because the context note shows the
  description of each matching skill. The text has a Lua example that
  sets `location` to `us` and keeps three fields of each page. The text
  also says that the server has no fetch tool and no resources, and it
  shows the Python step that fetches a page.

Open questions:

- A live model ran on 2026-12-24. It selects the fields when it reads
  the skill of the server first. See
  [live turns with a model](#live-turns-with-a-model).
- A cut step result has no saved copy. A spill for each cut result, or a
  Lua return value in the form of `request(...)`, would prevent a second
  call. The second option also gives Lua the path that needs no grant.
  Neither is built.
- `walnut provider remove zai` does not warn about `zai-search`, which uses
  the key of that provider.

### The same server with an API key

Research date: 2026-12-24. Binary: `target/ci/walnut` from the tree of
commit `164e32b` on the branch `feat/mcp-search-skill`. The key came
from `pass`. It stayed in a temporary workspace, which was overwritten
after the check. The check made one call of `web_search`.

```sh
pass show dotfiles/api-keys/parallel | \
  walnut --db WS.db secret parallel_key mcp:parallel
walnut --db WS.db mcp add parallel --url https://mcp.parallel.ai/mcp \
  --header 'Authorization=Bearer {{secret:parallel_key}}' --policy reads --auto
```

Verified findings:

- `walnut secret` reads one line from standard input. `walnut mcp add`
  stores the header as the template `{{secret:parallel_key}}` and prints
  no header.
- With the key, the server lists 11 tools in place of 6. The key adds
  `web_research`, `web_monitor_cancel`, `web_monitor_create`,
  `web_monitor_events`, and `web_monitor_list`.
- The server marks `web_monitor_create` and `web_monitor_cancel` as tools
  that are not read-only. Policy `reads` blocks these two. The policy
  permits `web_research`. Walnut has one policy for each server and no
  policy for one tool.
- One call of `web_search` from Lua succeeded: 1.09 s, 10 results, and
  31,100 characters for the table. The table also has the key `_meta`.
  The first result was `http://sqlite.org/releaselog/3_50_0.html`.

Open questions:

- The cost of one call with a key is not known. Confirm the cost of
  `web_research` before a turn calls it with no approval.

### Live turns with a model

Research date: 2026-12-24. Model: `zai/glm-5.4`, with `route`, `direct`,
and `luna_review` set to 0. Seven turns ran in `walnut run`, with no
person present. The binary for turns 1 to 4 was a copy of the build of
commit `26782b9`. For turns 5 to 7, the binary and the two skill rows
came from the tree of commit `1cc76ae`. Turn 7 was after the change of
the description. The workspace was a temporary file, which was
overwritten after the check.

The Z.ai setup:

```sh
pass show dotfiles/api-keys/zai | \
  walnut --db WS.db secret zai_key api.z.ai
walnut --db WS.db provider add zai --url https://api.z.ai/api/v1 \
  --secret zai_key
walnut --db WS.db config model zai/glm-5.4
walnut --db WS.db mcp add zai-search \
  --url https://api.z.ai/api/mcp/web_search_prime/mcp \
  --header 'Authorization=Bearer {{secret:zai_key}}' --policy allow --auto
walnut --db WS.db config search_model mcp:zai-search
```

The skill `zai-search` held the text of `ZAI_NOTES` in
[src/chat/providers.rs](../src/chat/providers.rs). That is the text that
the Z.ai option of `walnut provider` saves. The server lists one tool
and no resources. The Parallel server used the setup of
[the same server with an API key](#the-same-server-with-an-api-key),
with `?tools=web_search,web_fetch` in its URL. It had no skill.

| Turn | Server and skill text | Model calls | Searches | Tokens | Time | First call | Page fetched |
|---|---|---|---|---|---|---|---|
| 1 | Z.ai, text of `164e32b` | 9 | 2 | 32,394 | 43.3 s | correct | no |
| 2 | Z.ai, text of `164e32b` | 6 | 1 | 21,707 | 28.9 s | correct | no |
| 3 | Parallel, no skill | 3 | 1 | 12,718 | 12.4 s | correct | yes |
| 4 | Parallel, second turn of the same session | 6 | 1 | 23,840 | 24.0 s | correct | yes |
| 5 | Z.ai, text of `1cc76ae` | 7 | 1 | 32,678 | 41.7 s | rejected | yes |
| 6 | Z.ai, text of `1cc76ae` | 4 | 1 | 9,408 | 16.6 s | rejected | not tried |
| 7 | Z.ai, text and description of `1cc76ae` | 7 | 2 | 25,188 | 37.1 s | correct | no |

"Searches" counts the calls that returned a list. "First call" is the
first call of the search tool in that turn. "Tokens" adds input and
output.

Verified findings:

- Each turn ended with status `ok`. Each answer agreed with the public
  page of the project: SQLite 3.55.0 of 2026-12-07, Lua 5.5.1 of
  2026-08-03, CPython 3.15.3 of 2026-12-08, and Rust 1.101.0 of
  2026-12-24. `curl` confirmed the four versions and the four dates.
- The model copies the example of the skill of the server. In turns 1,
  2, and 7 it read the skill before its first call. It then returned
  `title`, `link`, and the first 350 to 700 characters of `content` for
  each page. Those five results had 2,016 to 3,997 characters.
- When the model did not read the skill of the server first, it
  returned the full result in six search calls. Four of them returned a
  list, one in each of the turns 3, 4, 5, and 6. The server rejected
  the other two. Walnut cut three of the four results of Parallel:
  `[Cut: 7948 of 20323 characters. Narrow the output.]` (20,323,
  23,566, and 12,313 characters). The cut note did not cause a second
  call of a search tool. In turn 4, the model narrowed `web_fetch` to
  the first 1,500 characters.
- The full table of a Z.ai result is small. `return r` gave 4,131 and
  4,986 characters, so Walnut did not cut it.
- In turns 5 and 6, the model called `web_search_prime` before it read
  the skill or the schema. It sent the argument `query`. The server
  answered `MCP error -400: search_query cannot be empty` in a result
  with `isError`. The model then read `_mcp_tools` or the skill, and its
  next call was correct. In turn 6, the wrong call was alone in its
  step, so it cost one model call. In turn 5, it was in the step that
  also ran `skill zai-search`, so it cost no extra model call.
- Four turns tried to fetch a page: 1, 2, 5, and 7. Each one first wrote
  a Python program around `request("fetch_source", ...)`. In CPython,
  `request` returns the operation and the arguments, and it runs
  nothing. The model lost three or four calls. Then:
  - Turn 1 called `walnut.mcp_read`. It failed with `MCP zai-search:
    Method not found: resources/read`. The model then made a second
    search.
  - Turn 2 stopped. The answer used only the extracts of the list.
  - Turn 5 used two steps with only the line `request("fetch_source",
    {"url": ...})`. Each step returned `Source artifact N`, the URL, and
    the page text: 4,579 and 6,059 characters, in 1.3 s and 3.7 s. The
    answer quoted two changes from the release notes.
  - Turn 7 tried `urllib.request`. It failed with `unknown url type:
    https`. The model then made a second search.
- The model wrote 42 steps in four languages: 20 Lua, 10 Python, 9 SQL,
  and 3 `skill`. One model call can hold two steps. Lua had one syntax
  error and one type error in 20 steps. The type error was
  `for row in walnut.sql_query(...)`. The result is a table, not an
  iterator. Each `skill` step ran a skill with text only, and got the
  error that tells how to read it.
- Time: a Z.ai search took 2.2 to 3.9 s. A Parallel call took 0.85 to
  1.31 s. A model call took 1.7 to 7.4 s. A turn took 12 to 43 s.
- Cost: seven Z.ai searches (8.4 credits), two calls that the server
  rejected, and two calls of `resources/read`. Parallel made two
  searches and two fetches. Its result reports `cost_usd: 0` for
  `sku_search` and `sku_extract_excerpts`.
- `_usage.cached` shows 4,224 to 9,664 input tokens in turns 2, 4, 5,
  and 7. It shows 0 in the other turns.

Open questions:

- `request` in a program. The skill text of `1cc76ae` asks for one
  step with only the line. The two later turns that tried to fetch also
  wrote the program first. A note in the result of a Python step can
  teach the model at the point of failure: the step called `request`,
  and it did not end with it. That note is not built.
- The description of the skill now names the argument. Turn 7 was the
  only turn after that change. It read the skill first, so the change
  has no live result.
- A cut result in Lua has no saved copy, as above. Of the 11 search
  calls of the live model, 4 returned a list in full and 5 returned
  selected fields. The server rejected the other 2.
- Three of seven turns began with `skill NAME` for a skill with text
  only. The error costs one model call.
- The cost of a call that the Z.ai server rejects is not known.
- The paths of the model changed from one turn to the next with the
  same text. Each count is one sample of seven turns, not a rate.

## Open questions

- HTTP calls cannot be interrupted mid-socket-read with Ctrl+C; only
  `mcp_timeout` stops an in-flight blocking read (`runtime::interrupted()`
  is checked before each request and between SSE lines).
