# Tool servers and model providers

The code is in `src/mcp.rs` and `src/provider.rs`. This file holds the
decisions and what the servers do.

## The MCP client (2026-12-14)

Specification: [2025-06-18](https://modelcontextprotocol.io/specification/2025-06-18).

- The Rust SDKs need tokio, and Walnut is synchronous. A small JSON-RPC
  client fits better. A new process for each call took 89 ms, which is fast
  enough. `mcp_pool` cut three calls from 2.31 to 0.69 seconds.
- A server decides which of its tools are read-only. The owner trusts it by
  adding it, so the default policy is `ask`.
- Only attached servers add text to the context: the names of up to 12
  tools, or their number. The model reads the schemas in `_mcp_tools`.
- A call that is not read-only writes an `approved` row before it starts. A
  resumed turn does not repeat that call ID.
- Losing access revokes a grant of an agent but keeps a denial, so a later
  wildcard cannot widen it.
- The check of a skill uses the recorded answers of a server and never
  calls it.
- The Python SDK 2.3.0 renamed `FastMCP` to `MCPServer`.

**Sign-in (2026-12-25).** The metadata of an issuer with a path is at the
well-known name between the host and the path
([RFC 8414, section 3.1](https://www.rfc-editor.org/rfc/rfc8414#section-3.1)).
Walnut tries that address first. A browser or a scanner can send other
requests to the callback port, so the sign-in ignores a request without the
correct `state`. The main workspace holds the tokens, because a refreshed
token in the copy of an isolated worker is lost with the copy.

**The model writes the search call.** A runtime adapter that built the
arguments for any search tool was removed on 2026-12-24. It put the query in
the wrong field of the Parallel server, and the model could not repair it.
Now `search_model` names a server, and the model writes the call in Lua.

## What the servers do

**Parallel** (`https://mcp.parallel.ai/mcp`): 6 tools without a key, 11 with
one. `web_research` is marked read-only and can cost money. A search result
has about 31,000 characters as a table, because the text is in two keys, so
a program must select fields. A header `x-parallel-mcp-config` needs a
sign-in. `?tools=web_search,web_fetch` in the URL reduces the list.

**Z.ai search** (`web_search_prime`): the argument is `search_query`. The
default `location` is `cn`. Use `us` outside China. A search costs 1.2
credits. A spent plan returns the text `MCP error -429`. It has no
resources.

Seven live turns with `glm-5.4` gave correct answers in 3 to 9 model calls.
The model copies the example of a skill. When it did not read the skill
first, it sent a wrong argument in 2 of 6 calls and returned complete
results in the other 4.

## Providers (2026-12-24)

Walnut supports the Responses API only. The owner decided this. OpenRouter
and Ollama have stateless Responses endpoints, which is enough, because
Walnut sends the full history with `store: false`.

A command that prints a key, such as `pass`, was rejected as a source,
because a workspace file could then run a command.

**Z.ai**, from its [endpoints](https://docs.z.ai/devpack/tool/others),
[usage policy](https://docs.z.ai/devpack/usage-policy), and live turns:

- The terms limit the quota of the Coding Plan to a list of tools. **The
  list does not have Walnut.** A Standard key bills for each use.
- The GLM-5.3 page says that a plan account can use only Chat Completions.
  A live turn with a plan key on `/api/v1` passed.
- An error can have HTTP 200 and `"success":false` in the body.
- A quota error has HTTP 429 and no documented code. Its reset time has no
  zone and agrees with UTC+8.
- `/api/v1/decisions` does not exist, so Luna needs another provider.
- Reasoning items have plain text and no encrypted content. After a change
  of the provider, Walnut drops the reasoning items of the open turn.

## Open questions

- Two processes can refresh the same token. The one that fails reads the
  row again. No case covers this.
- Will Z.ai permit Walnut on the Coding Plan?
- What does one Parallel call with a key cost?
- No sign-in at a real provider has been checked. See
  [the procedure](releases.md#the-check-with-a-real-provider).
