# Walnut Pocket

Product and engineering proposal · 2026-12-31 · First target: personal iPhone build

**Walnut is the app. A Nut is the bot. One `.nut` file carries its life.**

Create Gizmo on your phone. Teach it how you sort receipts. Send it to
your laptop. Open it with `walnut --db gizmo.nut`. Ask about the last
receipt and give it a folder of 200 more. Bring it home to your phone
with the results, the conversation and the skill intact.

That round trip is the release test.

## 1. Product language

Call the iPhone app **Walnut**. Use **Pocket** as the project name.
Introduce a Nut as a personal AI bot once. Then use its name.

| Action | Interface text |
| --- | --- |
| Create | Hatch a Nut |
| Switch | My Nuts |
| Resume | Wake Gizmo |
| Stop automatic activity | Let Gizmo sleep |
| Import | Open a Nut |
| Export | Save a copy |
| Fork | Make a twin |
| Inspect | About Gizmo |

Use **Deez Nuts** as the optional collection title unlocked by renaming
the collection. Keep the joke out of permission prompts, errors, file
names and notifications. Let people choose a serious name and a quiet
appearance. Never punish absence, simulate distress or sell attention.

A Nut earns its personality through what it remembers, how it talks and
what it learns to do. Its expression can be playful. Claims about work
must correspond to recorded events.

## 2. First five minutes

1. Show a closed shell and **Hatch a Nut**. Offer **Open a Nut** alongside it.
2. Suggest a name, face and color. One tap accepts all three.
3. Ask “What should Gizmo know about you?” Allow **Skip**.
4. Save the Nut locally. Let the user explore it offline.
5. On the first model request, offer **Connect OpenAI**. Explain what
   leaves the phone. For the personal build, accept the user's own
   application programming interface (API) key and store it in Keychain.
6. Suggest one useful task, such as “Remember how I sort receipts.”
7. Ask for notification access only when the user requests a reminder.

A failed connection preserves the draft and the Nut. Show a retry action
and a way to change the connection. Connecting another Nut to an existing
account requires a choice but no second key entry.

## 3. Everyday interaction

Open on the last Nut. Show its face, name, current activity and one useful
line above the composer. Let a conversation take most of the screen once
typing starts. Preserve drafts and scroll position separately for each Nut.

Swipe between Nuts from the portrait area. Tap the name for a searchable
picker with portraits and unread activity. Provide the same actions to
VoiceOver users. Always show the recipient before sending a message,
attachment or approval. Switching views never redirects a running turn.

| View | Purpose |
| --- | --- |
| **Chat** | Talk, attach a file, stop a turn, answer a question or review an action. |
| **Life** | Read dated events, inspect evidence, change habits and review learned skills. |
| **Things** | Preview, search, share and remove saved files and results. |
| **About** | Edit identity, memory, access, spending limits and transfer options. |

Use native SwiftUI navigation, sheets, text selection, system colors and
Dynamic Type. Keep the face visible at widget size. Give each Nut a stable
silhouette, palette and idle motion. Use subtle haptics for meaningful
actions. Honor Reduce Motion with static poses. Pair color with text.
Support dark mode, large text and a complete path without gestures.

### Expressions and evidence

| State | Face | Tap action |
| --- | --- | --- |
| Resting | Eyes closed | Open the last conversation |
| Ready | Looks up | Focus the composer |
| Working | Concentrating | Show progress and **Stop** |
| Needs you | Raised eyebrow | Show the exact decision |
| Has news | Grinning | Open the saved result |
| Blocked | Puzzled | Explain the missing capability and offer a next step |

A resting face costs no model calls. A blocked Nut can still answer
unrelated questions. Show a separate **Paused** label when the user
disables automatic work. Never infer that the user approved an action
from a tap on the face.

### A day with Gizmo

At breakfast, share a receipt from Mail. Pick Gizmo in the Share Sheet.
Gizmo saves the receipt and asks whether the bakery counts as groceries.
You say “Yes, always.” Gizmo proposes a rule and shows which previous
receipts it would change. You approve the rule.

On Friday, Gizmo finds two charges for the same order. **Life** shows
“Found a possible duplicate” with links to both receipts. If the phone
was asleep, the check runs at the next opportunity. The entry shows when
the check actually ran. A reminder alone cannot create a finding.

## 4. What travels

A `.nut` file is a standard SQLite database. No wrapper archive, companion
directory or Walnut account is required to open a completed export.
The file name is a label. Renaming it never changes identity.

| Travels with the Nut | Stays with the host |
| --- | --- |
| Stable identity, name, appearance and personality | Credentials and account connections |
| Conversations, memories and their sources | File access grants and device paths used for access |
| Saved attachments, outputs and provenance | Notification permission and scheduled system requests |
| Skills, examples and verification history | Installed runtimes, caches and available tools |
| Habits, due times, journal and pending decisions | Authority to run, spend money or deliver results |

Keep the host's collection index small and rebuildable. Losing it must
never erase a Nut. Store active files in private app storage. Import a
copy from Files before editing. A file on removable storage or a shared
drive is a transfer copy. Do not edit a live database concurrently through
a file synchronization service.

### Identity and compatibility

Use existing records where possible. Add only missing persistent fields
through versioned migrations. The logical contract includes the following.

- A random stable Nut identifier, creation time, optional parent identifier,
  display name, editable personality and versioned appearance parameters.
- A format marker, schema version and minimum compatible reader version.
- A portable active conversation reference independent of a working directory.
- A snapshot identifier and parent snapshot reference for transfer history.
- Stable occurrence identifiers for scheduled work and external effects.

Separate user instructions from learned observations. Let users inspect,
correct and forget memories. Explain when the original conversation or an
older exported copy still contains the information. Make appearance
parameters portable. Hosts without a renderer can display the name.

Recognize existing Walnut databases through an explicit legacy import.
Back up before migration. Preserve original bytes on failure. Reject an
unsupported newer format with a useful version message. Never silently
initialize an unfamiliar file as an empty Nut.

## 5. Transfer, twins and trust

Register a distinct Apple document type for Walnut. The extension
[`.nut` also identifies a media container](https://ffmpeg.org/nut.html).
Use the [Apple document type mechanism](https://developer.apple.com/documentation/uniformtypeidentifiers/uttype-swift.struct/init%28exportedas%3Aconformingto%3A%29)
and provide **Open a Nut** even if another app owns the file association.
Check the contents before import.

### Save a copy

1. Finish or pause at a committed step. Flag any external action with an
   unknown outcome. Never claim that cancellation recalled a sent message.
2. Create a consistent snapshot with the SQLite backup interface. Include
   committed changes in the write-ahead log.
3. Build the transfer copy without credential values, local grants or
   transient access tokens. Exclude deleted credential bytes from free
   pages. Refuse export if the credential cleanup cannot be verified.
4. Check integrity and compatibility. Reopen the standalone file in an
   empty directory before offering it to Files or AirDrop.
5. Warn that chats, documents and user-authored code can contain private
   information. A transfer copy is readable by anyone who receives it.

A full recovery backup and a portable export have different security
properties. Keep them distinct. A future **Share personality** action
can export selected traits and reviewed skills without personal history.

### Open a Nut

Treat every imported file as untrusted on every host, including the
terminal. Inspect it with restricted SQLite access before normal startup.
Limit file size and resource use. Disable extension loading, application
callbacks and execution of imported code during inspection. Validate the
format, schema and integrity. Reject invalid files without changing the
current Nut.

Show the name, source, snapshot date, required capabilities and pending
actions. Open in a paused state. Ask before connecting an account,
enabling routines or sending content to a provider. Imported instructions
cannot grant permissions. Review imported skills before execution.

| Situation | Decision |
| --- | --- |
| Same snapshot already present | Open the existing copy. |
| Returning Nut with no local edits since export | Offer replacement after a backup. |
| Both copies changed or ancestry is uncertain | Preserve both. Ask which to continue or make a twin. |
| Make a twin | Assign a fresh identity, record the parent and disable pending deliveries and habits. |

For a handoff, offer **Pause here and export**. Keep the source paused
until the user resumes it. Offline copies cannot enforce exclusive
ownership. Warn before enabling automation on a second copy. Never merge
journals or retry an uncertain payment, message or delivery automatically.

## 6. The heartbeat

A heartbeat is one bounded check for work. It runs when a host grants
time. It needs no permanent process. Reuse Walnut's scheduler and journal.

1. Read the host's available time, permissions, connectivity and budget.
2. Find pending input, interrupted turns and due routines for this Nut.
3. Skip paused work. Combine missed recurring checks into one by default.
   Keep one-time reminders visible until handled.
4. Claim an occurrence transactionally. Run cheap SQL or Lua checks first.
5. Request a model only when the task needs it and the user allows it.
   Keep network calls outside write transactions.
6. Commit local effects with their journal results. On interruption,
   resume from the last committed step. Reconcile uncertain external effects.
7. Publish saved results and the next requested wake time. Yield to the host.

Opening an idle Nut must make zero provider requests. Set automatic model
spending to zero until enabled. Let users cap calls per day per Nut and
pause all automatic work. Show usage and the reason for each automatic
call. Respect quiet hours and suppress duplicate notices.

On iPhone, check on launch, foreground return, explicit interaction and
system-granted background time. A Share Sheet extension can queue an
attachment for the selected Nut. Confirm receipt only after durable storage.
Use local notifications for known reminders. A reminder can say “Time to
check receipts.” Only a completed check can say “Found two duplicates.”
Keep notification previews private by default.

## 7. Engineering boundaries

Keep one Rust implementation of Walnut. Extract reusable entry points
from the current executable in small steps. Keep existing terminal
commands and smoke cases working throughout.

| Component | Owns |
| --- | --- |
| Rust core | Identity, migrations, turns, SQL, skills, recovery, scheduling, exports and permission checks |
| Host adapters | Clock, storage locations, credentials, network access, user decisions and execution limits |
| Terminal | Arguments, terminal input, rendering and local tools |
| iPhone | SwiftUI, Files, Keychain, notifications and lifecycle |
| Future cloud host | Isolated execution, resource limits and explicit handoff |

Prototype UniFFI bindings in an Apple framework. Keep database access
inside Rust. Serialize writes per Nut. Run work off the main thread.
Use opaque handles and typed events. Include Nut and turn identifiers
in every event. Rebuild the screen from saved state after termination.

The first interface needs operations to create, inspect, open and close a
Nut, submit input, subscribe to events, resolve a decision, cancel, run a
heartbeat, inspect history and export. Bind an approval to the exact
action and its arguments. Reject stale approvals after a switch or edit.

### Lua first

Ship the first phone build with SQL and Lua. Keep Python optional on
desktop. Preserve Python-dependent skills and explain where they can run.
Do not silently rewrite them or remove Python from the core.

Test the bundled Lua module with Wasmtime's Pulley interpreter on a real
phone. Compare direct embedded Lua only if needed. Require equivalent
isolation, deterministic replay, time and memory limits, output limits
and permission checks. Lua gets no unrestricted file, process or network
access. Gate public distribution on review of imported and generated code.

Measure cold start, peak memory, battery use and task success on device.
Repeat the [runtime comparisons](runtimes.md) with representative receipt,
date, text, table and file tasks before deciding whether to retire Python.

### Provider access

Keep provider selection separate from personal credentials. Never bundle
a developer key. Bind each credential to an approved endpoint. Never
redirect it to a host named by an imported Nut. Keep credentials out of
logs, prompts, exports and crash reports. Allow revocation per device.
Show what data a request sends and which provider receives it.

A personal build is the first experiment. Public distribution requires
a separate credential design and App Review assessment. See the
[iPhone feasibility research](iphone.md) for platform constraints.

## 8. Delivery plan

| Stage | Exit condition |
| --- | --- |
| 1. Portable file | Two terminal processes exchange a sanitized Nut and resume the same conversation. |
| 2. Device proof | A physical iPhone opens the file, runs SQL and Lua, saves a result and returns it to the terminal. |
| 3. First personality | Hatch, switch, talk, remember, inspect and transfer work with two distinct Nuts. |
| 4. Habits | A due check survives interruption, asks for approval and reports a saved result once. |
| 5. Native polish | Share Sheet, accessible portraits, notifications and Files pass device tests. |
| 6. Distribution decision | Review credential handling, imported code, device measurements and privacy disclosures. |

Defer widgets, Live Activities, App Intents, cloud execution, a marketplace,
automatic synchronization and cross-device merging. Keep the first build
useful without an account on a Walnut server.

## 9. Acceptance tests

Add scripted smoke cases for core behavior. Use device tests for system
integration. These are proposed tests, not claims about the current build.

| Test | Required observation |
| --- | --- |
| Round trip | The terminal reads the phone's saved result, original session, learned rule and identical attachment bytes. |
| Independence | A copied file opens without side files, a collection index or a network connection. |
| Isolation | Switching during streaming or approval never exposes another Nut's text, files, grants or decisions. |
| Idle wake | Repeated launches with nothing due make no model calls and send no notifications. |
| Recovery | Termination before and after each commit produces one local result and no blind external retry. |
| Missed Friday | After three missed weeks, one catch-up check runs and records the actual execution time. |
| Secret removal | A test credential is absent from exported rows and raw bytes. The source still works. |
| Hostile import | A media file, unrelated SQLite file, malformed schema and untrusted routine cause no execution or data loss. |
| Divergence | Two edited copies survive import. A twin cannot deliver the parent's queued message. |
| Compatibility | An older database migrates from a backup. An unsupported future file stays unchanged. |
| Offline | The user can read history, attach files and keep a draft without a provider. |
| Accessibility | VoiceOver, large text and Reduce Motion support creation, switching, approval and export. |

## 10. Decisions still open

- Which minimum iOS version and oldest device meet the measured resource budget?
- Can the current Lua build preserve its exception handling and replay behavior on Pulley?
- Which credential flow and script capabilities are suitable for public distribution?
- Does the system file picker route a Nut correctly when a media player also claims the extension?

The first milestone succeeds when Gizmo comes back from the laptop,
recognizes the receipt and can show exactly what it did there.

## Draft timing experiment (2026-12-31)

[Preemptive Prompter](https://huggingface.co/ecogpt/preemptive-prompter)
scores drafts locally. At 0.50, its simulated test caught all 25 questions
with a question mark and missed all 25 unpunctuated requests. The
[Swift package](https://huggingface.co/ecogpt/preemptive-prompter/blob/main/source/swift/README.md)
supports iOS 15 and later. The [license](https://huggingface.co/ecogpt/preemptive-prompter/blob/main/LICENSE)
requires written permission for commercial use.

Can local memory search before Send reduce the time to the first reply
on an iPhone? Compare the model with a short pause and a question mark
rule. Count discarded searches and measure energy use. Include commands,
dictation, and pasted text. Keep drafts on the phone. Discard results
when the Nut, workspace, draft, or attachments change.

## Proposal for a returned copy (2027-01-01)

In a local test with [Nut export](../src/workspace.rs), two copies of
an empty table each assigned integer key 1 to a different item. A second
export preserved the Nut identity. Neither identity nor row number tells
us whether the two items represent the same thing.

For collaboration, retain the shared starting snapshot locally. Send its
reference with the copy. Compare selected records against that base on
return. Use stable record keys across devices. Preview changes and record
the accepted changes with their source in one transaction. Keep both
originals. Test a repeated return and a later return after partial acceptance.
The [branch merger](../src/wasm/branch.rs) is a reference for comparison
with a base. A returned file comes from outside the local trust boundary.

Open questions: How long should the sender retain a base? Which collections
can declare stable record keys? How should a recipient preview what goes
back without sharing private chat?
