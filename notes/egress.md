# What can leave the workspace

Decision of 2027-01-01. Simon Willison describes the
[lethal trifecta](https://simonwillison.net/2025/Jun/16/the-lethal-trifecta/):
private data, untrusted content, and a way to send data out. Walnut has all
three. A page can tell the model to put a private row in an address, and a
GET request has no inverse. Before this date, a test without a grant sent a
marked row to `example.com` with `fetch_source`.

**The model follows addresses and does not write them.** A fetch needs an
address that the user typed or that a search returned. Another address needs
an approval in chat. Without a chat, Walnut refuses it. YOLO skips the check.

## Why the rule has this form

- The prompt of a helper does not count, because the model writes it. The
  prompt of a schedule counts, because the owner approves the full text.
- An address in a fetched page does not count. A page with one link for
  each letter could make the model spell a secret.
- A result of an MCP server counts only for the server in `search_model`.
  An address that is also in the arguments does not count, because a server
  can repeat its input.
- The check comes before the name lookup, because a host name can carry data.
- The check compares the text that Walnut sends. `url::Url` changes
  `/SECRET/../page` to `/page`, but the request contains `SECRET`.
- The search service can open an address that is in a query. Walnut refuses
  a query with an unknown address, and the model must use words only. A name
  with two labels, such as `sqlite.org`, passes. A longer name does not,
  because a subdomain can carry data. A module name such as `os.path.join`
  is refused too.

**The iPhone build has no web access.** Its tool list had no Python, but a
saved Python skill ran and opened an address. A tool list is not a lock. The
build now refuses Python, search, fetch, and MCP servers in the runtime. The
test is `phone-web`. Run it with `--phone` on a build with the `pulley`
feature, which Linux and iOS share.

## Known limits

- The choice between known addresses can carry a few bits.
- Text that the user pastes counts as typed by the user.
- A redirect can go to an unknown address. The server selects it, so it
  carries no workspace data that the server does not have.
- The arguments of an MCP tool leave without a check when the policy is
  `reads` or `allow`.
- `--allow-delivery` permits each public host for the turn.
- A turn that read a page can write `soul`, `skills`, and `walnut_memory`
  without an approval. The text of `soul` is in the next system prompt.
- The search service receives the words of each query.
- The model provider receives all that the model reads.

## Open questions

- How often does a real model ask for an address that it remembers?
- Is an approval for the trusted tables after an untrusted read acceptable
  in daily use? See the information flow test in the [Walnut OS proposal](walnut-os.md).
