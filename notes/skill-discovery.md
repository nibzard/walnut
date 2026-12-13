# Skill discovery on 2026-12-13

The native [context builder](../src/chat.rs) handles chat recall and
skill suggestions independently. The [candidate query](../sql/skills.sql)
compares all request terms with each skill and keeps the five with the
most matches, after exact names. It ranks names and
short descriptions without searching executable code. A description
is a separate row in `skills`. This is a bounded lexical scan. It has
no semantic index. The [router](../sql/routing.sql) asks Luna to choose
one procedure or none during the existing decision request. The
[selected reference](../sql/route.sql) gives the main model the execution
arguments. The [dispatcher](../src/tools.rs) still checks permissions.

A loopback run with recall disabled matched a description and supplied
the execution reference. Neither the saved memory marker nor the
program body appeared in the initial model input. With discovery
disabled the corresponding isolated trial had no skill candidates.

## Live comparison

The [runner](../benchmark/discovery.py) used two generated files in
reversed trial orders. Each trial started in a new workspace without
conversation recall. The model wrote the code and description once.
Training used 7,311 tokens. All ten evaluation answers were correct.
Each turn had one Luna route call. The control requested a byte count.
See the [procedure](../benchmark/README.md#measure-automatic-skill-discovery).

| Condition | Luna selected target | Executed target | Total tokens | Median seconds | Estimated USD |
|---|---:|---:|---:|---:|---:|
| No transferred skill | 0/2 | 0/2 | 8,043 | 4.068 | 0.01489 |
| Manual discovery | 0/2 | 0/2 | 10,459 | 7.400 | 0.02315 |
| Automatic discovery | 2/2 | 0/2 | 8,040 | 5.216 | 0.01633 |
| Explicit name | 2/2 | 2/2 | 9,122 | 5.466 | 0.01801 |
| Byte count control | 0/2 | 0/2 | 3,746 | 2.445 | 0.00657 |

Local run `discovery-20261213-101837-dee7e416`. Estimates use the
[recorded per-model rates](finance-live.md) and each call's cached
input, uncached input and output. They exclude training and are not bills.

The first three conditions used identical prompts. The automatic and
manual trials generated fresh Python. Named trials executed the exact
transferred skill and also ran Python. The task explicitly requested
Python byte reads and explained the binary layout. The named variant
added an explicit hint. With two samples per condition the results do
not establish savings. Does a task that specifies only the desired
outcome encourage reuse? Does the model need clearer information about
which files a skill reads and which effects it can have?

## Offline ranking replay

The [ranking replay](../benchmark/ranking.py) compared three candidate
rankings on 2026-12-13 without model calls. See the
[procedure](../benchmark/README.md#replay-skill-discovery-offline).

- The alphabetical order offered 2 of 44 designed targets at 130 catalog
  rows. Term counts over all terms offered 42. bm25 over all terms offered
  44.
- The 12-term cap removed each of the ten late requests. The cap bound 7
  of 40 prompts in one live workspace.
- An exact name never matches a hyphenated skill. The runtime splits a
  request on characters that are not letters or digits.
- The same workspace held 28 starter skills and no saved skill run. Its
  prompts have a median of five words. Term counts with 12 terms changed
  no skill set there. bm25 changed four or eight lists. It added
  candidates to short prompts through stemming.

## Adopted change on 2026-12-13

The [runtime](../src/chat.rs) now orders candidates by the number of
matched terms and compares all request terms. Two lookups keep the first
12 terms, as before: the past-chat search and the rule that offers
`specialize`.

- The replay offered 43 of 44 targets at 40 catalog rows and 42 at 130.
  The binary and the Python engine returned the same lists for all six
  rankings.
- Six offline turns through `walnut --new` returned the lists that the
  Python model predicted. A late request offered its target at rank 2,
  after an exact name match.
- A past chat that shared only terms after the twelfth was not recalled.
  The same query with all terms recalled it.
- A turn with four terms took about 44 ms before and after the change. A
  paste of 10,000 terms took 0.63 s, against 0.05 s before, at 130
  catalog rows. Each turn pays this cost once. Later short turns stayed
  at 44 ms.
- An unbounded past-chat search took 0.6 s for 1,000 terms and 3.8 s for
  5,000 terms on 20,000 saved chats.
- Without a bound, the `specialize` rule compared each term with the last
  40 requests. The sixth large paste took 8.2 s. With the bound each
  paste took 0.63 s.
- The 40-prompt journal changed four skill sets and one order. The mean
  list grew from 1.12 to 1.25 skills.

The checks used disposable workspaces and scripted model replies. They
made no provider call. Run `benchmark/ranking.py --journal` to repeat the
replay.

Open questions:

- Does a ranked list change what Luna selects and what the model
  executes? The live comparison above selected the target twice without
  an explicit name and never executed it.
- Does bm25 noise on short prompts cause wrong selections? Score it with
  the byte count control.
- Does the cost of the scan matter for large pastes in a large catalog?
  The bm25 index took a constant time per query.
- The past-chat search still uses the first 12 terms in request order.
  Does a request that states its topic late miss related chats?
