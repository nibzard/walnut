# Read-only bug review of ohya-cloud

On 2026-12-17 I ran the local Walnut build with schema 19 and Pi 1.10.0
in parallel. Both used `gpt-6.3-astra` with medium effort. Each had
a fresh workspace and the same read-only copy of 195 files from
`ohya-cloud` at `703bc7b`, including local edits and untracked files.
The snapshot excluded ignored files and Git metadata. All file hashes
matched the source after the runs. Both processes exited successfully.

> Review this project for functional correctness bugs. Read only. Do not edit files or run commands. Focus on concrete, reachable logic errors, not security testing or style. For each finding give the file and line, trigger, impact and supporting evidence. Rank findings by severity.

## Results

| Measure | Walnut | Pi |
| --- | ---: | ---: |
| Seconds | 76.01 | 67.95 |
| Main calls | 16 | 10 |
| Luna calls | 2 | 0 |
| Main input tokens | 178,175 | 111,730 |
| Main cached reads | 152,375 | 92,692 |
| Main cache writes | 23,998 | 19,008 |
| Main cached share | 85.5% | 83.0% |
| Main output tokens | 3,211 | 3,497 |
| All tokens including Luna | 188,860 | 115,227 |
| Estimated cost in US dollars | 0.445 | 0.367 |
| Findings | 6 | 6 |

Pi logged 20 tool calls and no errors. Walnut ran 15 Python snippets.
Some snippets grouped multiple reads. Two returned argument errors.
Walnut used `limit` with `read_local` and `pattern` with `search_local`.
It recovered from both. Luna suggested solo. Walnut used no workers.

I used the Pi event rates per million tokens for both main runs.
Ordinary input cost $8, cache reads $0.40, cache writes $10 and output
$40. Walnut input includes both cache categories. Luna added 7,474
input tokens at an estimated $0.10 per million. These are estimates
from usage, not invoices.

## Source checks

I checked each path in the snapshot. No tests ran. Paths below start
in `internal/`. The reports focused on billing and provisioning.

| Found by | Trigger and effect | Source |
| --- | --- | --- |
| Walnut | If stored and incoming payment dates and the cancellation date are zero, with no prior export deadline, the export period starts in 1970. The next sweep can delete the hub. | `billing/webhook.go:90–98`, `billing/lifecycle.go:124,166–174`, `billing/sweep.go:19–21,213–219`, `hostrunner/runner.go:673–678` |
| Pi | A new past-due event after grace expires restores the expired grace state. The next sweep resets the export deadline. Repetition can postpone deletion. | `billing/lifecycle.go:151–159`, `billing/sweep.go:49–54` |
| Both | A delayed event can override a newer payment state when the provider lookup fails. The check uses arrival time. | `billing/webhook.go:131–157` |
| Both | A crash can leave a job running. The retry loop selects only pending and failed jobs. | `controlplane/worker.go:37`, `server/app.go:545–546` |
| Both | A failed invitation can leave a ready enrollment without a join code. | `billing/lifecycle.go:232–240`, `server/app.go:575–584`, `api/handlers.go:198–223` |
| Both | Enrollment accepts and reports a requested region. Placement uses the default. The pilot has one region. | `api/handlers.go:101–103,142`, `billing/lifecycle.go:209`, `controlplane/service.go:215` |
| Both | Two outstanding checkouts can take the last founders slot twice. Activation does not check the cap. | `billing/lifecycle.go:66–75`, `api/handlers.go:55,101–103`, `controlplane/service.go:193–198` |

## Evidence and open questions

The ignored [run directory](../benchmark/.runs/paired-20261217-123130-Uf0t/)
contains the [launcher](../benchmark/.runs/paired-20261217-123130-Uf0t/run.sh),
[Walnut report](../benchmark/.runs/paired-20261217-123130-Uf0t/walnut/stdout),
[Pi report](../benchmark/.runs/paired-20261217-123130-Uf0t/pi/report.md),
usage records, snapshot, hashes and comparison script.

Do real provider events omit both dates? How often do the two agents
find the same issues on repeated trials? One pair cannot establish a
general winner. The [earlier comparison](/notes/2026-12-17-walnut-vs-pi-bug-review.md)
used a different prompt and working tree, so this pair cannot isolate
the effect of Walnut's history change.

## Local tool replay on 2026-12-17

I replayed both failed calls from the saved journal with a scripted
provider against the same snapshot. The [local tools](../src/local.rs)
now accept both requests. Reading `internal/billing/lifecycle.go` at
byte 6,000 with a limit of 18,000 returned the remaining 3,264 bytes.
The search of `internal/api/handlers.go` returned 30 lines including
context. I checked each line number and its text against the file.
The search reached the result cap. It did not return every match.

The [regression case](../smoke/cases/local-arguments/case.json) also
checks literal searches, directory limits and multibyte characters.
It remains open whether these changes reduce model calls in live runs.
