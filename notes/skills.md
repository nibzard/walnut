# Learned skills

The code is in `src/replay.rs` and `src/decisions.rs`. This file holds the
measurements and the decisions. The idea comes from
[Meijer on partial evaluation](https://www.youtube.com/watch?v=JCUUAS0cEDc&t=1381s):
the model resolves a repeated request into a program once, and the program
then runs on current data.

## One learner (2026-12-25)

Walnut had two learners: a matcher that found two equal or almost equal
reads, and proposals of the model that a replay checks. The workspace of
the owner and 11 backups held about 141 turns. In them, the matcher
recorded 2 drafts and saved 0 skills. The model made 0 proposals.

The matcher is removed. It needed five tables and handled one integer in
one comparison. The [premise benchmark](../benchmark/premise.py), with a
scripted model and `direct` at `2`, shows the cost:

| Field | Both learners | Proposals only |
| --- | ---: | ---: |
| `avoided` | 5.3% | 0% |
| `direct` | 60.0% | 40.6% |
| `coded` | 68.2% | 51.2% |
| `wrong` | 0 | 0 |

The loss is the family with an exact repeat, and slower learning after a
change of the schema.

## Proposals of a live model (2026-12-13)

`gpt-6.2-sol` got the procedure and two examples for each of three tasks: a
count above a threshold, a sum by region and minimum, and a sum of squares
in Python. Each proposal took 1.3 to 3.0 seconds and about 460 tokens. All
three passed a third input, gave 36 of 36 correct reuses on changed data,
and refused a changed schema. The runner chose the examples, so this does
not show that a model finds them.

## Direct answers

With `direct` at `2`, Luna selects a verified skill and its values, and the
main model is not called. Two Luna calls are needed: one selects the skill
(at least 0.95), and one looks for a reason to reject it (each doubt at most
0.5, each value at least 0.5). The runtime then checks types, unused
numbers, unknown text values, the schema, and an empty result. These checks
can only reject.

[`benchmark/lookalikes.py`](../benchmark/lookalikes.py) sent synthetic
requests to `gpt-6-luna` on 2026-12-23:

| Set | Lookalikes that reached Luna | Wrong answers | Correct direct answers |
| --- | ---: | ---: | ---: |
| First set. It chose the limits | 279 | 0 | 28 of 110 |
| Second set. The limits were fixed before | 300 | 2 | 10 of 65 |

**The second test failed**, so `direct` is off by default. The upper bound
of the error rate is 2.1%. The wrong requests were:

- "Total the large claims of tier 4 customers before day 296." The word
  "large" has no definition. Luna gave 0.99 for the match and 0.06 for a
  missing condition, so a higher limit does not help.
- "Give the running total of the claims in cents for customer 19."

Do not choose new limits from the second set, because it can then no longer
test them. Without the runtime checks and Luna, each lookalike passes. The
match question alone lets 16 wrong answers pass.

Rejected: one Luna call for both questions, because no second judgment
exists. Text templates, because they accept one changed word.

Next: require the same words as an earlier request, with only the values
changed. Both wrong answers fail this check. It gives up 3 of the 10
correct answers. Then write new lookalikes and run `--luna live`.

A known calculation needs little: direct owner SQL took 3.4 ms, and the
same calculation through the model with a saved skill took 2.3 seconds and
2,337 tokens (medians, 2026-12-16).

## Discovery (2026-12-13)

Walnut offers the skills with the most matched words, after exact names. A
replay with 130 skills found 42 of 44 targets. The alphabetical order
before it found 2, and bm25 found 44. bm25 also added wrong candidates to
short requests, so Walnut does not use it.

In a live test, Luna selected the right skill 2 of 2 times, but the main
model then wrote fresh Python. It ran the skill only when the request named
it. The description now says how to run a skill.

## Open questions

- Does a live model propose a skill in real work?
- How often does a verified skill run again before the schema changes?
- Which check stops the lookalikes that Luna accepts?
