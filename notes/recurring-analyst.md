# The recurring analyst

Research date 2026-12-26. Baseline Walnut 3fe46de.

[Assistant](https://github.com/rlouf/ansi-assistant#keep-a-routine) separates
the schedule from the chat. [Coworker](https://github.com/rlouf/ansi-coworker)
returns a reply to the task that asked for it.
[Zeta](https://github.com/rlouf/zeta) uses incoming files to wake agents.
[ansi](https://github.com/nibzard/ansi/tree/344fb4d) lets clients inspect
the session. Walnut can support these workflows through the worker and SQL.

## Measurements

I imported ten fictional weekly files into a scratch workspace. Each import
and worker pass ran in a separate process. The rule flags a loss of more
than 20 percent and at least 100 clicks. I used a fixed baseline of 1000
and current counts of 900, 800, 799, 799, missing, 980, 550, 999, 720 and
880. The second page always lost 70 of 100 clicks.

- Baseline: all ten imports succeeded. The worker created zero jobs.
  A manually applied SQL skill matched all nine valid inputs. It repeated
  the alert for the duplicate. I excluded the file with a missing heading.
- [Replay](../smoke/cases/recurring/case.json): three alerts, five quiet
  runs, one question about a missing heading, and no duplicate run.
  The owner skipped the malformed file. The worker made zero model calls.
- [Chat test](../smoke/cases/routine-chat/case.json): scripted model
  replies saved the query. A separate chat previewed and enabled it.
  The worker asked for a page and used the answer on its second attempt.
- [Adapter test](../adapters/events/test_import.py): two workers processed
  a repeated JSON event and a quiet event. One alert reached standard output.

These tests use local files and no provider credentials. They test execution
and persistence. They do not measure independent rule discovery by a model,
savings against live inference, or delivery to an external service.

## Open questions

How often does an unassisted model learn both thresholds from conversation?
How often do real inputs have identical bytes for distinct reporting periods?
Measure lock time on larger imports before increasing the worker batch size.
