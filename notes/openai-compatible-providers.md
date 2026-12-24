# Providers with an OpenAI-compatible API

Research date: 2026-12-24. Status: named providers are in the runtime.
The owner ran live chat turns with `glm-5.4`.

## Sources

- [Z.ai supported tools and endpoints](https://docs.z.ai/devpack/tool/others)
- [Z.ai usage policy](https://docs.z.ai/devpack/usage-policy) and
  [subscription terms, section 4](https://docs.z.ai/legal-agreement/subscription-terms)
- [Z.ai API key management](https://docs.z.ai/devpack/notice/api-key-management)
- [Z.ai Codex guide](https://docs.z.ai/devpack/tool/codex): the Responses endpoint
- [GLM-5.3](https://docs.z.ai/guides/llm/glm-5.3): the protocol limit for subscribers
- [Z.ai Chat Completions](https://docs.z.ai/api-reference/llm/chat-completion)
  and [error codes](https://docs.z.ai/api-reference/api-code)
- [OpenRouter Responses API](https://openrouter.ai/docs/api/reference/responses/overview)
- [Ollama OpenAI compatibility](https://docs.ollama.com/api/openai-compatibility)

## Verified findings

- Z.ai documents a Responses endpoint at `https://api.z.ai/api/v1` and a
  Chat Completions endpoint at `https://api.z.ai/api/coding/paas/v4`.
- The terms limit the Coding Plan quota to a list of tools. The list has
  Codex, Pi and OpenCode. It does not have Walnut. The terms exclude
  calls from your own applications without a written agreement.
- A Standard key bills per use. A Coding Plan key uses the quota.
- The GLM-5.3 page says that an account with a present or past plan can
  use the model API only through Chat Completions. The Codex guide and the
  key guide do not state this limit.
- Probes with an invalid key: `/api/v1/responses` and `/api/v1/models`
  exist. `/api/v1/decisions` answers the same as an unknown path.
- `/api/v1` returned HTTP 200 for these errors, with a body such as
  `{"code":401,"msg":"...","success":false}`.
- The live `/api/v1/models` reply of about 3,100 characters has no `data`
  field. Codex uses `models` with `slug`. Walnut accepts the two formats.
  The names in the live reply are not yet confirmed.
- A live quota error on `/api/v1` had HTTP 429, the code
  `rate_limit_exceeded` and the text `Usage limit reached for 5 hour`. It did
  not have the documented code 1308. The reset time had no time zone. It
  agrees with UTC+8 only.
- A live Luna request on OpenAI passed in the same chat, with GLM as the
  main model.
- The [search server of the Coding Plan](https://docs.z.ai/devpack/mcp/search-mcp-server)
  is a remote MCP server. Past sessions on this machine show the tool
  `web_search_prime`, the argument `search_query`, and results with `title`,
  `link` and `content`. The documentation names the tool `webSearchPrime`.
  A spent plan returns the text `MCP error -429` with a JSON body. A search
  costs 1.2 credits in the plan table.
- Live searches through `web_search_prime` passed while the 5-hour limit
  blocked GLM on the same plan. One run had 89 searches. Nine results were
  empty, and one search had a server error.
- The live schema gives `cn` as the default `location`. It gives `us` for
  users outside China. The skill `zai-search`, which the Z.ai option of
  `/providers` saves, has a Lua example with `location = 'us'`. No live
  search has used this value.
- That run used five workers on `openai/gpt-6-luna` through `/responses`. All
  five finished. It used 2.97 million tokens, and 87% were cached.
- OpenRouter and Ollama have stateless Responses endpoints. Walnut sends
  `store: false` and the full history, so it does not need state.
- One live turn passed on `https://api.z.ai/api/v1` with `route`, `direct`
  and `luna_review` at `0`. It used 1,299 input and 16 output tokens in
  2.28 seconds. Z.ai did not reject the request fields of Walnut, which
  include `include`, `prompt_cache_key` and a `strict` tool. The output had
  one message and no reasoning item.
- A second live turn passed with one tool call and the replay of its result.
  The answer was correct. The reasoning item had plain text and
  `encrypted_content` was null. No request had cached tokens.
- The owner then confirmed a live test with a Coding Plan key. Thus the
  protocol limit on the GLM-5.3 page did not apply to that account.

## Gaps before named providers

- [The client](../src/model.rs) reads one key and one base address from the
  environment. Main calls, search, `consult` and Luna share them.
- An error with HTTP 200 becomes `missing model output`. It gets no retry.
- Z.ai quota codes 1113, 1308, 1309 and 1310 use HTTP 429. Walnut retries
  them. Code 1261, `Prompt too long`, does not start a compaction.
- [The model picker](../src/chat.rs) accepts `gpt-*` names only.
- Luna needs `/decisions`. Search needs the hosted `web_search` tool.
- History replays encrypted reasoning items. Another provider cannot be
  expected to read them.

## Decisions

- Walnut supports the Responses API only. Do not add a Chat Completions
  client. The owner made this decision on 2026-12-24.
- `_providers` holds the name, the base address and the name of a secret.
  Model SQL cannot read or write the table. The key stays in `_secrets`
  and goes only to a permitted host over HTTPS or loopback.
- A prefix such as `zai/glm-5.4` selects a registered provider. An unknown
  prefix is part of the model name, because OpenRouter names contain `/`.
- Each role selects its own provider: `model`, `luna`, `search_model` and
  `team_model`. An empty `search_model` uses the main model.
- After a change of provider in an open turn, the replayed history omits
  the reasoning items and the item IDs of that turn.
- An HTTP 200 body with `"success":false` is an error. `Prompt too long`
  starts a compaction.
- One formatter prints each API error: the provider, the first message in
  the JSON body, the HTTP status, and the code. It does not know the codes
  of a provider. For HTTP 402 and 429, a short list of words such as
  `quota` and `will reset` selects an immediate stop in place of a retry.
- `search_model` accepts `mcp:SERVER` for a server that has a search tool.
  The model reads the schema of the tool in `_mcp_tools` and writes the call
  in Lua. The Z.ai option registers `zai-search` with the key of the provider
  and saves the skill `zai-search`. The adapter of commit `c552736`, which
  built the arguments in the runtime, is removed. See
  [the MCP client note](mcp-client.md#the-model-writes-the-call-in-lua).
- [The `/providers` screen](../src/chat/providers.rs) edits the same tables and
  settings as the commands. It opens when the main model has no key. It
  checks a key with `/models` and a decision model with one `/decisions`
  request before it saves them.
- The workspace stores keys as plain text. A key from a command such as
  `pass` was rejected, because a workspace file could then run a command.

The proof is in the smoke cases `provider-turn`, `provider-errors`,
`provider-switch`, `provider-mix`, `provider-menu`,
`providers-first-run`, `providers-edit` and `providers-search`.

## Open questions

- Why did the live requests have no cached tokens?
- Does Z.ai obey the fields that it accepts, or ignore them?
- Does the Responses endpoint support the hosted `web_search` tool?
- Will Z.ai permit Walnut on the Coding Plan?
