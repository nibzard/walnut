# Overlapping webhook attempts

On 2026-12-12, I ran [deliver](../walnut/outbox.py#L53) twice with one
in-memory SQLite connection and a fake handler. The first handler called
deliver again before raising a timeout. The second call recorded sent
after one attempt. The first call then recorded pending after two attempts.
The update checks only the row identifier. No network request was made.

The update now preserves sent status and checks the current attempt count.
See the [verification results](formal-verification.md) for the remaining
question about overlapping requests.
