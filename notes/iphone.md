# iPhone feasibility

Research date 2026-12-31. No device test yet.

[Apple restricts executable memory](https://support.apple.com/guide/security/sec15bfe098e/web).
[Wasmtime lists iOS as less tested](https://docs.wasmtime.dev/stability-platform-support.html).
Test the [Pulley interpreter](https://docs.wasmtime.dev/examples-pulley.html)
with bundled Lua on a physical phone. Measure startup time and peak memory.

[App Review rule 2.5.2](https://developer.apple.com/app-store/review/guidelines/#software-requirements)
restricts code that changes app functionality. Can a public build safely
limit execution to bundled capabilities while it preserves imported modules
for desktop use?

Can a workspace make a round trip with the same session and attachment
bytes, without transferring credentials or repeating pending deliveries?

## Bot activity and access

[Apple schedules background work](https://developer.apple.com/documentation/backgroundtasks/choosing-background-strategies-for-your-app).
A [local notification](https://developer.apple.com/documentation/usernotifications/scheduling-a-notification-locally-from-your-app)
can remind the user without running the bot. Test a missed check-in across
two launches. Show a result only when the bot has saved it.

[OpenAI advises against deploying keys in mobile apps](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety).
How should a public app support personal provider accounts without putting
a developer key on the phone?
