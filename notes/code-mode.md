# Code Mode for agents

Research date 2026-12-16

**Walnut already supports Code Mode.** Test when to use it before adding
another runtime. The first experiment should compare direct requests with
one Python program on the same read-only tasks.

## What changes

In Code Mode, the model writes a program that calls tools. The program can
use one result to construct the next call. The model sees the output that
the program selects. Two separate choices affect the cost.

- **Discovery** determines how many tool definitions the model reads.
  An agent can look up a schema on demand even for a direct call.
- **Execution** determines how often the model must intervene. A loop can
  fetch ten pages and return one total. It still makes ten service calls.

For example, suppose a user asks which customers have overdue invoices
across three accounts. Fetch each page, check the page status, deduplicate
by account and invoice ID, then group by customer and currency. Return
totals and evidence references. If a page fails, report the missing account
and page. A partial total can look correct. If the rows already exist in
SQLite, one grouped query can do the work.

## What the evidence shows

- [CodeAct](https://arxiv.org/abs/2402.01030) uses Python to express
  actions and lets the model revise them after execution. Across 17 models,
  the authors report up to 20% higher success on their tests. This is a
  best case, with no estimate for Walnut.
- [Cloudflare](https://blog.cloudflare.com/code-mode-mcp/) runs JavaScript
  on the server. Its Model Context Protocol (MCP) interface exposes
  `search` for the OpenAPI specification and `execute` for authenticated
  requests. The roughly 1,000 tokens cover the two tool definitions.
  Search results, generated code and responses cost extra.
- [Anthropic's MCP example](https://www.anthropic.com/engineering/code-execution-with-mcp)
  discovers tool files on demand. Its 98.7% reduction illustrates a large
  catalog. A [separate evaluation](https://www.anthropic.com/engineering/advanced-tool-use)
  reports 37% fewer tokens on average for complex research tasks with
  programmatic calls. These figures measure different workloads.
- [Reischl and Feurer](https://arxiv.org/abs/2612.15434) compared six
  models across two task suites. Two models showed reproducible savings
  on the second suite only. Cache pricing can reverse a cost comparison.
  This preprint studies coding agents. Test general knowledge work separately.

## What Walnut already does

1. [Server summaries](../src/mcp.rs) list tool names for up to 12 tools
   per attached server. Above 12, the summary gives a count. The model
   can query `_mcp_tools` for descriptions and input schemas. The full
   catalog is already absent from the initial prompt.
2. [Python in WebAssembly](../src/wasm/cpython.rs) exposes
   `mcp(server, tool, arguments)` and `mcp_read(server, uri)`. The second
   reads a resource. Use the first to call a tool, including a read-only
   tool. The program runs in Walnut and can combine several servers.
3. [Host calls](../src/tools.rs) check access and policy for individual
   operations. Keep these checks inside loops. Treat results as untrusted
   data. A sandbox cannot prevent misuse of an authorized tool. If a
   later call fails, earlier external writes can persist. Check their
   status before retrying.
4. [Replay](../src/replay.rs) can check a reusable procedure against
   recorded results. Check the original answer independently first.
   Reproducing an incorrect total would also pass an equality check.

## Lua or Python

Research date: 2026-12-24. Binary: `target/ci/walnut` from the tree of
commit `164e32b` on the branch `feat/mcp-search-skill`. The model was
the stub of the smoke suite. Each step time is the median of 9 turns in
`_tool_times`. Each CLI time is the median of 15 runs of `walnut wasm
exec`. The scratch scripts are not in the repository.

Walnut has two runtimes for code mode: Lua 5.4.7 and CPython 3.15. The
question was if code mode must use Lua only.

| Property | Lua | CPython |
|---|---|---|
| Size | 259,662 bytes, in the binary | 156 MB on disk, a download on first use |
| Step start, daemon off | 3.7 ms | 80.9 ms |
| Step start, daemon on | 3.6 ms | 5.3 ms, maximum 26.6 ms |
| Library | `base`, `string`, `table`, `math`, `utf8` | `csv`, `json`, `re`, `decimal`, `statistics`, `datetime`, `xml`, `html`, `difflib` |
| Settings | none | `cpython_daemon`, `cpython_fuel`, `cpython_memory` |

Lua has no `os`, `io`, `package`, `debug`, or `coroutine`. It has no
regular expressions and no date functions.

Step time in a turn, with an MCP server on stdio (the stub of `mcp-lua`):

| Step | Daemon off | Daemon on |
|---|---|---|
| SQL `SELECT 1` | 0.1 ms | 0.1 ms |
| Lua `return 1` | 3.7 ms | 3.6 ms |
| Python `1` | 80.9 ms | 5.3 ms |
| Lua `walnut.mcp('stub', 'add', ...)` | 24.5 ms | 24.8 ms |
| Python `mcp('stub', 'add', ...)` | 102.9 ms | 25.9 ms |
| Python line `request('mcp_call', ...)` | 21.4 ms | 22.0 ms |

- The stdio server costs about 20 ms of each MCP step. The
  `request(...)` line starts no runtime, so it costs only that.
- The five workloads of `benchmark/lua_vs_cpython.py` took 9.2 to 11.5 ms
  in Lua through the CLI. Python took 89 to 93 ms with the daemon off and
  27 to 30 ms with the daemon on.
- The Lua source of each workload has 7 to 64 more characters than the
  Python source.
- One model call in a real turn took 1.5 to 17 s on `zai/glm-5.4`. The
  77 ms of a cold Python step are 0.5 to 5 percent of one call.

The 33 seeded skills on that branch use Python in two ways:

- No skill has a `python` section. Four have `reads`, three have `sql`,
  and 26 are text.
- 15 text skills show a `request(...)` line. The line has the syntax of
  Python, but it starts no Python.
- Four text skills (`local_files`, `specialize`, `python`, `report`) name
  a Python function such as `mcp()` or `host()`. Only `lua` and `research`
  show Lua code.

Decision: keep Python, and make Lua complete for MCP calls. Lua is the
better runtime for a call of an MCP tool: it starts in 3.7 ms and needs no
download. Python stays for these reasons:

1. The `request(...)` line is the common form in the skills. It has the
   same cost as a host call. A move to Lua must change 15 skill texts.
2. Python supplies `re`, `datetime`, `csv`, and `sqlite3`. Lua cannot do
   that work.
3. Python starts in about 81 ms. That is 0.5 to 5 percent of one model
   call. For this reason, Walnut has no daemon since 2026-12-24.

A move of the `request(...)` line to Lua needs a Lua return value that
Walnut dispatches like `request(...)`, with no grant and with the saved
copy of a large result.

Seven live turns with `zai/glm-5.4` on 2026-12-24 wrote 20 Lua steps and
10 Python steps for a web search. Lua had one syntax error and one type
error in 20 steps. Python had no language error, but 7 of its 10 steps
used `request(...)` inside a program, which runs nothing. The two steps
with only the `request(...)` line fetched a page. See
[live turns with a model](mcp-client.md#live-turns-with-a-model).

## Proposed experiment and open questions

Use the [benchmark harness](../benchmark/README.md) with a fixed set of
service responses. Keep discovery, model, permissions and data identical.
Compare direct `request("mcp_call", ...)` steps with Python `mcp()` calls.
Alternate run order and repeat each pair.

- Does Python add latency for a single small lookup?
- At what page count does a loop help? Try 1, 5 and 20 pages. Include
  duplicate records, an empty page with a continuation token and a failed page.
- Can the model find the right tool when the catalog grows from 12 to 13?
  Test this separately with the same target tool and one extra distractor.

Check exact totals, evidence and missing pages against a known answer.
Count unauthorized attempts and duplicate calls. Record model turns, service
calls, retries, elapsed time, cached and uncached input tokens, output tokens
and actual cost per correct answer. Include failed runs in the cost.
Keep direct calls for simple tasks unless the measurements favor a change.
