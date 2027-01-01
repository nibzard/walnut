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
- The device executable linked for iOS 17.0. Xcode signed it, and
  `devicectl` confirmed installation on a physical iPhone. Measure
  response times on the phone. App Review remains open.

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

## Draft preparation (2026-12-31)

The Linux probe checked that local prefetch leaves a Nut byte-for-byte
unchanged and does not create missing files. SQLite closes the read
connection after each pass. Only the operating system file cache can
benefit the next connection.

[EcoGPT](https://huggingface.co/ecogpt/preemptive-prompter) requires
[written permission](https://huggingface.co/ecogpt/preemptive-prompter/blob/main/LICENSE)
for commercial use. Keep the optional build separate. For a personal
simulator test, run `WALNUT_ECOGPT=1 bash ios/pocket.sh "$udid" --verify`.
Repeat without the flag. Measure energy and time to first text with cold
and warm caches. Does prediction beat a pause for short commands?

## Chat delivery checks (2026-12-31)

The [simulator check](../ios/app/NutStore.swift) verified that Send
cleared the composer before the reply. When the Nut was unavailable, the app kept both outgoing messages
in order and preserved the next draft.

The [bridge check](../smoke/cases/pocket-live/check.py) used a loopback
provider. It held the final response until the client read a partial
reply. It checked cancellation, a broken connection, and retry. With populated memory
and skill tables, all six example questions and a paraphrase reached
the provider. Run it on Linux from the
repository root.

```sh
cargo build --manifest-path ios/probe/Cargo.toml --locked
cc -shared -o target/debug/pocket-live.so -Wl,-u,walnut_chat_live \
  target/debug/libwalnut_probe.a -lpthread -ldl -lm
python3 smoke/cases/pocket-live/check.py target/debug/pocket-live.so
```

Open questions include time to first visible text with the live provider
and recovery of queued messages if iOS terminates the app.

## Composer animation (2027-01-01)

A dark appearance preview of the [composer](../ios/app/MainView.swift)
on the iPhone 17 simulator showed a 94-point light on both sides of
a single-line field. Limiting the radius to the field height kept the
bright area on one edge in two frames one second apart. Check the
contrast in daylight on a phone.

## Fresh chat goal, 2027-01-01

A user who adds a field should see its effect in the next chat without
explaining the field again. A reference to a saved item should identify
the item, its linked photo and the relevant calculator in the first
request. The [Pocket probe](../smoke/cases/pocket-live/check.py) checks
what reaches the provider. A live phone trial still needs to measure
answer accuracy, latency and token cost on larger collections.

## Related records, 2027-01-01

The [Pocket probe](../smoke/cases/pocket-live/check.py) uses a separate
rating table. A scripted update changed a score from 7 to 3. The next
request included 3 and the original table still held the rating.
The probe also checked duplicate field names, a list of 10,000 items,
short replies, unrelated sessions and disabled recall.

Three fresh local chats per export used a loopback provider. The original
two-table Gizmo export supplied its rating in all three requests. The
repaired Pig export supplied its photo reference and calculator units.
Whole calls took 18–27 ms for Gizmo and 17–36 ms for Pig on Linux.
These measurements include the test provider. They do not measure model
latency or accuracy. The physical iPhone passed the app self-check for
persistence, delivery and export. Will a live model reuse the existing
field when the user gives it a different name?

## Reply layout, 2027-01-01

A reply on the phone can hold a photo, a checklist and a size control. The
phone draws them with native controls. The `layout` journal row stores
record references only.

A fixed rule selects the photo, because a request to see a picture has one
correct answer. Luna decides only whether a list is a checklist. If Luna
fails or takes more than three seconds, the user gets the plain reply.

Verified with the live models on a copy of a real Nut:

- "Show basque recipe" showed the photo after 1.0 s, the first words after
  2.6 s and the checklist after 3.7 s.
- "Where is pic" and "Show it" showed the photo of the last recipe. A
  question about an ingredient did not.
- Luna scored 18 lists. Each list of ingredients, supplies or tasks scored
  0.99 or more. Each list of facts, options or saved records scored 0.
  The wording "gather, buy, pack, measure or do" made the difference.
  A stricter wording scored real ingredients at 0.11 and 0.23.

Simulator tests passed for the photo, the checklist, ticks after a
relaunch, and the size control. No test ran on a physical phone.

Run `python3 smoke/cases/pocket-reply/check.py target/debug/pocket.so` to
check the rules with a local model server.

Open questions:

- Can a collection open from a reply?
- Should a user be able to keep or change a layout for one collection?
- Is a threshold of 0.5 correct for languages other than English?

## Demo Nuts (2027-01-01)

The app holds four Nuts with fictional data: Basil, Scout, Cortex and
Walnut. The files are in [`ios/app/Nuts`](../ios/app/Nuts). The first
start offers them once, and **Skip** keeps only Gizmo. The Nut sheet and
the **New Nut** page have **Add a demo Nut**.

- Each added copy gets its own ID. Two people who add Basil and then
  exchange files do not see a conflict.
- The app chooses the kind and the colors, not the file.
- The sheet marks a demo as added when a Nut has its name. A person who
  deletes Basil can add a clean Basil again.
- The demo data ends on 2027-01-01. Answers about overdue checks get
  stranger with time.

Open question: should the dates in the demo data move with the calendar?
