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
