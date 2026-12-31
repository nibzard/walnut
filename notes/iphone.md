# iPhone feasibility

Research date 2026-12-31. Verified on a simulator the same day. See
[Verified](#verified).

## Verified

- A MacBook Pro with Xcode 27.3 built the static libraries for an arm64
  device and for the simulator.
- An iPhone 17 simulator with iOS 27.0 ran a UIKit app. The app created
  and exported a Nut and checked its identity.
- SQLite read `_nut.format` from the exported copy. Bundled Lua on
  Wasmtime Pulley computed `6*7*format` as 42.
- The Mac CLI accepted the copy. It passed `integrity_check`, ran Lua
  against SQLite, and exported the same identity.
- A launch without a `UIWindowSceneDelegate` trapped. The scene lifecycle
  succeeded.
- Linux replayed the recorded Mac query and returned the same answer.
- The device executable linked for iOS 17.0. Device signing, execution on
  a physical iPhone, performance and App Review remain open.

## Open questions

[Apple restricts executable memory](https://support.apple.com/guide/security/sec15bfe098e/web).
[Wasmtime lists iOS as less tested](https://docs.wasmtime.dev/stability-platform-support.html).
Test the [Pulley interpreter](https://docs.wasmtime.dev/examples-pulley.html)
with bundled Lua on a physical phone. The simulator result does not
cover it. Measure startup time and peak memory.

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
