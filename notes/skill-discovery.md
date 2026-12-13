# Skill discovery on 2026-12-13

The native [context builder](../src/chat.rs) handles chat recall and
skill suggestions independently. The [candidate query](../sql/skills.sql)
uses up to 12 request terms and keeps five matches. It ranks names and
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

- The current order offered 2 of 44 designed targets at 130 catalog rows.
  Term counts over all terms offered 42. bm25 over all terms offered 44.
- The 12-term cap removed each of the ten late requests. The cap binds on
  7 of 40 prompts in one live workspace.
- An exact name never matches a hyphenated skill. The runtime splits a
  request on characters that are not letters or digits.
- The same workspace held 28 starter skills and no saved skill run. Its
  prompts have a median of five words. Term counts changed no skill set
  there. bm25 changed four or eight lists. It added candidates to short
  prompts through stemming.

Open questions:

- Does a ranked list change what Luna selects and what the model
  executes? The live comparison above selected the target twice without
  an explicit name and never executed it.
- Does bm25 noise on short prompts cause wrong selections? Score it with
  the byte count control.
- Should the term cap stay at 12 once the ranking counts matches?
