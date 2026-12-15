# Current runtime checks

Research date 2026-12-15. The baseline was the working tree including
local changes on top of `966aaa5`. The prototype used a temporary source
copy and a separate binary. These were offline smoke checks. They used
new SQLite databases, temporary working directories, invented inputs and
a loopback provider that supplied scripted replies. The provider reported
100 input tokens and 10 output tokens per model call. No personal data,
prompts, transcripts or database examples were used as fixtures.

## Current behavior

- [Team recovery](../src/runtime.rs) returned the parent result after
  two children hit a 40-token limit. With 900 tokens both completed.
  In separate runs the provider rejected the parent request after the
  child succeeded or exhausted its budget. In both cases named resume
  produced exactly one parent end event and no duplicate child task.
  This covers interruption after the join. It does not cover every
  crash point. [The budget documentation](../knowledge/teams.md)
  already describes concurrent requests exceeding the limit.
- [Learning](../src/replay.rs) produced a filter from two completed
  reads of kiln temperatures below 800 and 970. The starting values were
  721, 880, 903, 960 and 990. After adding 790 and 903, a skill call for
  temperatures below 903 returned three. Adding a column made the skill
  reject the stale schema. The provider explicitly selected the skill.
  This check cannot establish how often a model discovers it.
- [The artifact skill](../sql/seeds.json) in a new workspace already
  specifies the destination. [Export](../src/artifact.rs) printed the
  required arguments when the path was missing. A valid export reproduced
  the saved text exactly.

## Candidate changes

- [Review](../src/decisions.rs) passes the first 3,000 draft characters
  into the decision cache. Two inventory statements with identical
  requests and evidence but different final labels shared a review when
  the labels fell outside that prefix. Both short controls received
  separate reviews. A changed middle also went undetected.
- [Run](../src/run.rs) counted a completed child's paper label in usage
  but returned an empty artifact list. The label existed and exported
  correctly. A parent-created label was listed normally.
- With routing and review disabled, [the team check](../src/team.rs)
  rejected a single child's final message for caps of 109 and 110 and
  accepted it at 111. The message used exactly 110 reported tokens.
  At 110, a request to save a file was also stopped before execution.
  Distinguish finishing a received answer from starting another operation.
- [Field validation](../src/tools.rs) rejected an unsupported `lines`
  argument without listing the permitted fields. Reading the same
  invented paper specification with `path` and `offset` succeeded.

## Prototype results

The temporary release binary changed four behaviors. Product source and
benchmark cases were left unchanged.

1. Added a digest of the complete draft and supplied up to 3,000
   characters from each end. Different endings and changed middle text
   caused separate reviews. Identical replies still hit the cache.
   The reviewer saw both distinct endings. A change in the omitted
   middle affected the key but remained invisible to the reviewer.
   The larger excerpt can increase input costs. The stub measures
   information available to review, not review quality.
2. Included successful child turns in artifact retrieval for this
   budget. The caller received the label ID and exported the expected
   bytes. A prior import and an unrelated session remained separate.
   Background work and failed children need explicit output semantics.
3. Allowed the received final text at 110 of 110 tokens with review
   disabled. At 109 the child still failed. At 111 it still succeeded.
   A pending file write at 110 still failed and created no artifact.
   The prototype does not cover required review at the limit or races
   between workers.
4. Used the field validator's existing lists to report that `path` is
   required and `offset` is optional. The valid read still succeeded.
   Fewer retries with live models remain unverified.

## Open questions

How much review context is worth its input cost? Should child files
appear separately from parent deliverables? Which new tasks can measure
skill selection without scripting it? Keep future benchmark inputs
independent of user workspaces.

## Release verification on 2026-12-15

The working tree now includes all four changes. The release executable
passed the prototype checks in fresh workspaces. Additional checks used
the same scripted provider and new databases.

- With review enabled, a 110-token reply and a 10-token review finished
  at 120. At 110, the required review could not start. At 119, the
  reviewed answer exceeded the budget and the task failed.
- Two children finished at a combined 220 of 220 tokens. Each child
  and the parent had one end event. A separate interrupted parent
  resumed without duplicating an assignment.
- A child that saved a label and later exceeded its budget left a
  committed file in the workspace. The parent omitted it from both the
  returned list and its count. The successful control returned the label
  and exported the expected bytes.
- The same argument lists appeared for missing and unexpected fields.
  A valid read still returned the expected text.

These checks do not measure live model quality, cost or retry rates.

## Local approvals

On 2026-12-15, scripted replies drove the [interactive chat](../src/chat.rs)
in temporary folders with separate databases. The locked release build passed.
Selecting `r` at a command prompt blocked that command, a repeat command,
and an edit. A file read succeeded. After `/new`, selecting `r` at the
initial read prompt for an edit left the file unchanged. After
`/permissions ask`, Enter denied a command and `y` approved the next one.
Only the approved command had an approval record.

With `/permissions read`, a [direct agent](../src/team.rs) read the sample
and the [runtime](../src/tools.rs) blocked its command. No prompt appeared.
An open question is how often a live model chooses the file tools first
when a review request mentions Git.
