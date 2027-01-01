# iPhone polish plan

Plan date 2027-01-01. Status: stages 1 to 4 are built, and stage 5 is
mostly done. It builds on the
[UX review](iphone-ux-review.md), which holds the evidence for each
numbered finding, and on the [product proposal](walnut-pocket.md). The
[design canvas](https://claude.ai/artifact/CHBgxD8MH56NHM5EQcKqy1) shows
the result and has a swipe that you can try. The canvas is private.

## Direction

**One Nut, one conversation, one place to look.** The Nut is the
character. The chat is the product. Everything else waits until you
ask for it.

Four rules decide every detail:

1. Show each fact once on a screen.
2. Give each action one home. A gesture or a menu can be a second route.
3. Use system controls for navigation. Spend the custom design on the Nut.
4. Let the user see and edit what the Nut learns.

## The eight design principles

Apple brought back its
[design principles](https://developer.apple.com/design/human-interface-guidelines/design-principles)
in June 2026. This table says what each one changes in Walnut.

| Principle | Problem now | Change |
| --- | --- | --- |
| Purpose | The card, counters and trait names compete with the chat | Each element earns its place, or it goes |
| Agency | A failed message is sent again without a tap. A saved rule has no undo. | **Retry** and **Dismiss**. Edit, undo or forget each rule. |
| Responsibility | The app shows **Connected** before it checks the key | Say what is saved, what leaves the phone, and which service gets it |
| Familiarity | Custom capsules, slash commands, and **+** with two meanings | System toolbar, sheets and menus. One meaning for each symbol. |
| Flexibility | Large text, the keyboard and VoiceOver break the layout | Test each screen at the largest text, with VoiceOver, and in a narrow window |
| Simplicity | Five routes to **About**, and two places to switch a Nut | One home for each action. Keep the labels that people need. |
| Craft | Raw Markdown, a banner off the screen, 10-point tap areas | Stages 1 to 3 |
| Delight | The Nut moves in many places, so no moment is special | Three moments: hatch, first message, and first learned rule |

Apple also asks which emotion an app must inspire. For Walnut it is the
calm of work with a helper who remembers. Use that to settle arguments:
if a detail is cute but not calm, remove it.

"Super modern" then means few custom controls. iOS 26 supplies the glass,
the motion and the shapes. Walnut supplies the Nut and the memory.

## What is redundant now

The compact card and the top left menu do the same job. Both show the
face. Both switch Nuts. The menu should also show the name, but iOS 27
squeezes it to zero width.

| Repeated element | Now | Decision |
| --- | --- | --- |
| Face in a chat | Menu, card, and each reply | Keep one, in the title |
| Name on the start screen | 6 times | Title and composer only |
| Switch a Nut | Menu, arrows on the card, swipe on the card | Title and swipe |
| Open **About** | 5 routes | Title only |
| **Save a copy** | 4 routes | Nut sheet only |
| **New chat** | 3 routes | Top right button |
| **+** buttons | 2 on one screen with different meanings | Composer only, for attachments |
| `Bright · Snap` | Always visible | Nut sheet only |

The compact card costs about 82 points. Without it, messages get 374
points in place of 292 while the keyboard is open. That is 28% more.
The expanded card leaves only 120 points. These values come from the
recorded frames on an iPhone 17.

**Decision: remove both cards from the chat.** Keep the large portrait
only when a chat is empty.

## The new layout

```text
 Empty chat                         Active chat
┌──────────────────────────┐      ┌──────────────────────────┐
│ (≡)     Gizmo ⌄      (✎) │      │ (≡)  🌰 Gizmo ⌄      (✎) │
│                          │      │        Thinking…         │
│                          │      │                          │
│          🌰              │      │        Pancakes for two? │
│      (large, alive)      │      │                          │
│                          │      │ Fluffy pancakes          │
│   What should we make?   │      │ Flour    200 g           │
│                          │      │ Milk     300 ml          │
│  [Remember a rule]       │      │                          │
│  [Look at a photo]       │      │ ✓ Saved to Recipes       │
│                          │      │                          │
│ (+) Message Gizmo     ↑  │      │ (+) Message Gizmo     ↑  │
└──────────────────────────┘      └──────────────────────────┘
```

| Control | Action |
| --- | --- |
| **≡** Chats | List the chats of this Nut. They are hidden in **About** now. |
| Title | Open the Nut sheet. Touch and hold for a quick switch menu. |
| **✎** New chat | Start a new chat with this Nut. |
| **+** in the composer | Add a photo or a file. Nothing else. |

- The face in the title carries the mood. It replaces the status dot.
- The second title line appears only when there is news: **Thinking…**,
  **Needs you**, or **Key does not work**.
- The portrait shrinks into the title when you send the first message.
  This is the one signature animation. Reduce Motion gets a fade.

### One Nut sheet

Merge **My Nuts** and **About** into one sheet that opens from the title.

1. At half height, show a row of faces. The last one is an empty shell
   with **Hatch**. Below it, show **What Gizmo knows** and **Brain**.
2. At full height, add skills, collections, transfer and connection.
3. Move Nut ID, schema and format into **Details** at the end.
4. With more than six Nuts, show **See all** with search.

## Swipe anywhere to switch

**Decision: yes, as a real pager.** The chat must follow the finger and
show the next Nut at the edge. The current gesture waits until the
finger lifts, so it gives no feedback and is easy to miss.

Apple advises against using a familiar gesture for an action that is
unique to an app. A pager is familiar, as in Weather. A custom gesture
must also be easy to discover, distinct, and never the only route.

### Behavior

- Use a horizontal `ScrollView` with `.scrollTargetBehavior(.paging)`.
  It gives system physics, a cancel in mid-swipe, and fewer conflicts
  than a custom `DragGesture`.
- Do not wrap around. After the last Nut comes a closed shell: **Hatch
  a Nut**. With one Nut, this page teaches the gesture.
- Keep the composer fixed. Change its recipient, draft and color when
  the page settles. Dim it and disable **Send** while the page moves.
- Turn the pager off while the keyboard is open or text is selected.
- Give wide tables and code blocks their own horizontal scroll.
- Play one light haptic when the page settles. Scroll to the newest
  message, or to the saved position.
- Keep the title, the touch and hold menu, and the VoiceOver actions
  **Next Nut** and **Previous Nut** as other routes.

### Conflicts

| Conflict | Answer |
| --- | --- |
| iOS 26 accepts a back swipe from the whole content area | Open sheets from the chat. Do not push views onto it. |
| Users of other AI apps expect a right swipe to open history | Keep **≡** visible. Watch for this mistake in tests. |
| Swipe to reply | Do not add it. Put **Reply** in the touch and hold menu. |
| One Nut works while you visit another | Show its face as busy in the Nut sheet. Explain why **Send** waits. |

### When to drop it

Use the build for five days. If you switch by accident more than once a
day, limit the swipe to the title and the composer. Safari switches
tabs on its address bar in the same way.

## Other interactions

| Idea | Verdict | Reason |
| --- | --- | --- |
| Touch and hold a message: **Copy**, **Reply**, **Retry**, **Save**, **Make this a skill** | Adopt | Standard, and it hides rare actions |
| Swipe a chat row to rename or delete it | Adopt | Standard list behavior |
| Pull down the keyboard with the chat | Keep | It exists and is expected |
| Tap the portrait for a reaction | Keep | It is the charm of the app. Keep it short. |
| Zoom from the title face into the Nut sheet | Adopt | It shows where the sheet comes from |
| Drop or share a photo onto a Nut | Adopt later | It needs the Share Sheet extension |
| Pinch out to see all Nuts | Skip | Hidden, and the Nut sheet does this |
| Pull down to expand the card | Remove | The card is gone |
| Slash commands | Remove | `/new` looks like a command, but Send gives it to the model |
| Shake, double tap, or other secret gestures | Skip | Users cannot discover them |

## Current iOS trends

| Trend | Verdict | Use in Walnut |
| --- | --- | --- |
| Liquid Glass | Adopt | Use plain system toolbars, sheets and buttons. Remove the capsule inside the title button. It causes the double outline. Use no glass on content. |
| Content to the edges, controls that float | Adopt | Let messages scroll under the title and the composer. |
| Sent message moves to the top, the reply grows below | Rejected | Niko tried it. An empty screen below one message hides the conversation. |
| Replies without a bubble | Adopt | Text gets about 360 points in place of 252. Tables and code fit. |
| Words fade in during a reply | Adopt | Short, and only for new text. |
| Result cards in the chat | Adopt | Approvals, saved records, and learned rules. |
| Tips at the right moment | Adopt | Use TipKit for the swipe and for the first skill. |
| Windows that change size | Adopt | iPhone apps can change size in iOS 27. Avoid fixed widths. |
| Title bar that shrinks on scroll | Try | `toolbarMinimizeBehavior` needs iOS 27. |
| Siri, Shortcuts, and Control Center | Later | Start with one action: **Ask a Nut**. |
| Live Activity for long work | Later | Only if real turns last longer than a minute. |
| Widget with the face of the Nut | Later | It needs a saved result to show. |
| Gradients and sparkles that mean AI | Skip | The Nut already says it. |
| Streaks, guilt and lonely characters | Never | The product proposal forbids it. |

## Visual system

- **Make Nuts easy to tell apart.** All five shell palettes are brown.
  Gizmo and Hazel look almost the same at 28 points. Give each Nut one
  color from the set below, and always show its name.
- **Keep the canvas warm and quiet.** Remove borders around content. Use
  space and type for structure.
- **Use three text styles in the chat:** body, headline and caption. Keep
  the rounded font for the name and the titles of sheets.
- **Fix contrast.** Put dark text on the accent color in dark mode, or use
  a darker accent. Check each color at 4.5:1 in both modes.
- **Use 44 by 44 points** as the smallest tap area.
- **Use four haptics:** send, page settled, success, and failure. Remove
  the others.
- **Write plainly.** Use "Saves on this iPhone" in place of "SQLite file",
  "ephemeral" and "workspace". Keep **Hatch**. Show **Delete** next to
  **Compost**, because its meaning must be clear.

### One quiet color for each Nut

The colors are muted pigments with equal lightness and equal strength.
No Nut is louder than another.

| Color | Light | Dark | Empty chat, light | Empty chat, dark |
| --- | --- | --- | --- | --- |
| Russet | `#784731` | `#82533E` | `#EFE7DC` | `#241A15` |
| Ochre | `#6C501F` | `#765B30` | `#EFE7DB` | `#221B13` |
| Pine | `#25624B` | `#366D56` | `#EAE8DE` | `#1B1D18` |
| Slate | `#295A7B` | `#396684` | `#EBE8E1` | `#1B1C1D` |
| Fig | `#714462` | `#7B506D` | `#EFE7DF` | `#23191A` |

These rules keep it from becoming tacky:

1. Use the color in two places only: the sent messages and **Send**.
2. Behind an empty chat, mix a trace of it into the canvas: 6% in light
   mode and 12% in dark mode. A first test with pastel pages looked cheap.
3. Show one Nut color on a screen at a time. In the Nut sheet, the faces
   and the names identify the Nuts.
4. Keep toolbars, icons, links and status neutral. Show status with a
   symbol and text. This follows Apple's advice to keep the accent color
   in the content, below the glass.
5. Keep the shells brown and the leaves green. No colored walnuts.
6. Use no decorative gradients and no free color picker. Shuffle selects
   from the five colors.
7. Keep the glow around the chat input. See the next section.

Text in `#FFFAF2` on these colors measures from 6.9:1 to 7.5:1 in light
mode, and from 5.8:1 to 6.3:1 in dark mode. Add variants for **Increase
Contrast**. Russet and Ochre are close for people with red-green color
blindness, so the name must always be visible.

Byte 6 of the appearance seed selects the first choice. With four Nuts,
two of them would share a color in about 81% of cases. So the app gives
the next free color and saves the result on the phone. A Nut can have a
different color on another phone.

### Keep the glow around the chat input

A warm light moves around the edge of the input while the Nut works and
has not started its reply. It turns green when the Nut runs a skill. Niko
wants to keep it, and it fits the principles: it reports a real state and
then stops.

- Keep `ComposerGlow` in `MainView.swift` as it is: amber for thinking,
  green for a skill. Do not use the Nut color. The glow means "working",
  and one meaning needs one color.
- Keep **Thinking…** in the title too, because light alone is not enough.
- Keep the still version for Reduce Motion and Low Power Mode. It lights
  the whole edge evenly. One still spot looked like a stuck animation.
- Fit its shape to the system glass input in Stage 2. The current corner
  radius is 22 points.
- Add no other glow. The one other light is the rim that moves with your
  voice. It uses the Nut color and shows only while the microphone is on.

## Make learning visible

People want to delegate work and keep the authorship. The app saves what
it learns now, but it hides that in counters.

1. After a saved change, show one line in the chat: **✓ Saved to
   Recipes**. Tap it to see the record, edit it, or undo it.
2. After a useful repeated task, offer **Make this a skill**. Ask one
   question: "What should I always do?" Save the answer in the words of
   the user.
3. Replace the counters with **What Gizmo knows**. Write each rule as a
   sentence. Let the user edit or forget it.
4. When you hatch a Nut, show the look it will really have. Add a shuffle
   button. The choice belongs to the user.

Show a line only when the journal has the saved record. A claim without a
record breaks trust.

## Work in order

Finish each stage before the next one. Each stage leaves a usable app.

### Stage 0. Protect the work

- Done: `ios/app` and its build scripts are in Git.
- Done: `ios/uitest/run.sh <Walnut.app>` runs the UI tests on a separate
  simulator and deletes it at the end. It takes about two minutes.
- Open: commit the bridge in `ios/probe` and the core changes that the app
  calls. The app builds only from the working tree until then.

**Done when** one command builds the app, runs the scenarios on a
separate simulator, and keeps one simulator active at a time.

### Stage 1. Earn trust

Done on 2027-01-01. A key that OpenAI rejects is not saved. A key that
cannot be checked is saved and shows **Key not checked**; no test covers
that path yet. No test covers the offline message. A phone turn can wait
for an answer: the question shows as a message, and the next message
answers it. Answer buttons are open. The path from the phone to a
terminal and back is not tested with a real phone file.

| Work | Findings | Main files |
| --- | --- | --- |
| Add **Open a Nut**, a file picker, and `onOpenURL`. Check the file and keep both copies on a conflict. | 1 | `NutStore.swift`, bridge, `workspace.rs` |
| Put **Hatch** in a bottom bar above the keyboard. | 2 | `Sheets.swift` |
| Read failed turns from the Nut. **Retry** continues the turn. **Dismiss** ends it, so a later send does not repeat it. | 3 | `workspace.rs`, bridge, `NutStore.swift` |
| Check the key before the app says **Connected**. On a 401, show **Fix key**. Say when the phone is offline. | 4 | `NutStore.swift`, `Sheets.swift` |
| Show export results and general errors above the composer. | 5 | `MainView.swift` |
| Find out if a phone turn can wait for an answer. If it can, show the question with its answer buttons. | Open | `questions.rs`, bridge |

**Done when** a Nut goes from the phone to a terminal and back with the
same identity, and no failed message is sent without a tap.

### Stage 2. One identity

Done on 2027-01-01. The app needs iOS 26 now. In an iPhone 17 simulator,
messages get at least 370 points with the keyboard open. Swipe a chat row
to rename or delete the chat.

- Set the minimum to iOS 26. Use the system toolbar and glass.
- Build the title, **≡** and **✎**. Remove both cards, the arrows, the
  avatars in replies and the slash bar.
- Merge the two sheets. Build the empty chat with the large portrait.
- Fix tap areas, contrast, and the layout at the largest text sizes.
- Split `MainView.swift` only where the work touches it.

**Done when** each fact shows once, the name is readable, and messages
get at least 370 points with the keyboard open on an iPhone 17.

### Stage 3. A chat that reads well

Done on 2027-01-01. The touch and hold menu has **Copy**, **Select text**,
**Share** and **Make this a skill**. The jump button shows a dot for a
new reply.

- Keep the conversation in view when a message is sent. Follow the reply
  until the question reaches the top, then hold the text still.
- Keep the system scroll bar visible, so that the user can drag it.
- Remove the bubble from replies. Render tables, code, quotes and nested
  lists. Extend the current parser. The build has no package manager.
- Keep a queued message above the composer until it is sent.
- Show the jump button with the keyboard open, and mark a new reply.
- Add the touch and hold menu.

**Done when** the pancake scenario shows no raw Markdown, and the text
does not move while the user reads an earlier message.

### Stage 4. Swipe between Nuts

Built on 2027-01-01. Ten diagonal scrolls in a UI test cause no switch.
Open: the five-day test on a phone, and the decision about Nuts or chats.

- Build the pager, the hatch page and the five colors.
- Pause the animation of each Nut that is off screen.
- Add UI scenarios for a diagonal scroll, a wide table, selected text, an
  open keyboard, and a switch during a reply.

**Done when** 30 diagonal scrolls cause no switch, each draft stays with
its Nut, and the five-day test passes.

### Stage 5. Authorship and delight

Partly done on 2027-01-01: edit and forget a memory, the real hatch
preview and **New look**. Open: undo from the saved line, the portrait
animation, and the haptics on a phone.

- Add the saved line, **Make this a skill**, and **What Gizmo knows**.
- Add the real hatch preview, the shuffle button, and the portrait
  animation.
- Tune the haptics on a physical phone.

**Done when** a user can teach a rule, find it, change it and remove it
without help.

### Stage 6. Reach beyond the app

Add the Share Sheet first, then reminders, then **Ask a Nut** for Siri.
Test a Live Activity last. Each one needs a saved result to show.

**Done when** a photo shared from Photos reaches the correct Nut after
the app was closed.

## How to measure

| Measure | Now | Target |
| --- | --- | --- |
| Message area with the keyboard open | 292 points | 370 or more |
| Ways to open **About** | 5 | 1 |
| Smallest tap area | 10×10 points | 44×44 |
| Lowest text contrast on a button | 2.22:1 | 4.5:1 |
| Messages sent without a tap | 0 in `testFailedMessageWaitsForTap`, 1 before | 0 |
| Accidental switches | Not measured | 1 a day or fewer |
| Scroll hitches on a physical phone | Not measured | Below 5 ms per second |

Ask three people who have not seen Walnut to hatch a Nut, switch back,
teach a rule, and send the Nut to a computer. Do not help them. Fix the
step where they stop.

## Decisions

| Question | Answer | Status |
| --- | --- | --- |
| Oldest iOS version | iOS 26, for the personal build | Decided by Niko, 2027-01-01 |
| Color for each Nut | Yes, with the restraint rules above | Decided by Niko, 2027-01-01 |
| The swipe switches Nuts or chats | Nuts | Trial. Niko has no strong opinion. |

The swipe goes to Nuts for three reasons. Nuts are few and keep a fixed
order, so a swipe has a predictable result. Chats are many and their
order changes. **≡** lists the chats in one tap.

There is a risk. A person with one Nut sees only the hatch page when they
swipe. Try the prototype first. If testers swipe to find an
older chat, change the swipe to chats before you build Stage 4. No other
stage depends on this choice.

## Scrolling, as measured on film

Recorded on an iPhone 17 simulator with iOS 27 on 2027-01-01. The chat
had 520 messages. The first redesign failed the jump during momentum, the
scroll bar and the sent message.

| Check | Result after the fix |
| --- | --- |
| Jump to the newest message during momentum | 8 of 8 |
| Jump from far away at rest | 5 of 5 |
| Drag the scroll bar | One drag passes about 190 questions |
| Send a message | The last answer stays visible |
| Read an older message during a reply | The text does not move |
| Tap the status bar | The first of 520 messages shows |

Four causes are easy to bring back:

- `.scrollIndicators(.hidden)` on the pager also hides the scroll bar of
  the chat inside it.
- `scrollTo` does nothing while the list coasts. Stop the list first.
- A lazy list estimates the height of its rows. One `scrollTo` can stop
  short, so the jump repeats it until the chat is at the bottom.
- Code that follows the newest message fights the system scroll to the
  top. Stop following when the chat moves up by any route.

Views brought two more causes. A scroll log showed them in three chats,
and [the scroll tests](../ios/uitest/Tests/Scroll.swift) cover the first:

- Keep the newest turn in the same lazy stack as the older messages. When
  a tall view fills the screen, a separate lazy stack above it has no
  visible row. iOS then guesses its height again, and the chat moved by up
  to 10,000 points under the finger. A test chat needs messages of
  different heights to show this.
- Decide once whether the chat follows the newest message, and store it. A
  rule that reads the last message can see the earlier one. After a reply,
  the chat then showed the wrong place for 0.3 seconds.

A calculator card showed three more. The same scroll log found them, and
[the reply tests](../ios/uitest/Tests/Reply.swift) cover the first two:

- Read the Nut from the store, not from a copy that a parent view passes.
  When a reply ended, the page saw the old copy for one pass. The reply
  was gone from the chat, and a long chat dropped by 172 points.
- Keep what a card shows outside the card. The lazy stack makes the card
  again when its turn stops being the newest. The card then lost the
  selected number and its rows, and changed height.
- Do not call `scrollTo` when the whole chat fits on the screen. iOS moves
  the chat down by the top margin, which is 116 points, and a tap misses.

## Sources

Apple:

- [Design principles](https://developer.apple.com/design/human-interface-guidelines/design-principles)
- [Branding](https://developer.apple.com/design/human-interface-guidelines/branding)
- [Color](https://developer.apple.com/design/human-interface-guidelines/color)
- [Designing for iOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-ios)
- [Gestures](https://developer.apple.com/design/human-interface-guidelines/gestures)
- [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars)
- [Buttons](https://developer.apple.com/design/human-interface-guidelines/buttons)
- [Feedback](https://developer.apple.com/design/human-interface-guidelines/feedback)
- [Onboarding](https://developer.apple.com/design/human-interface-guidelines/onboarding)
- [Generative AI](https://developer.apple.com/design/human-interface-guidelines/generative-ai)
- [Adopting Liquid Glass](https://developer.apple.com/documentation/technologyoverviews/adopting-liquid-glass)

Other:

- [WWDC26 session 269, community transcript](https://github.com/ivan-magda/wwdc26-notes/blob/main/sessions/269-what-s-new-swiftui/transcript.md):
  apps that change size, and `toolbarMinimizeBehavior`
- [The v0 iOS app](https://vercel.com/blog/how-we-built-the-v0-ios-app):
  scroll position, fade and composer
- Back swipe from the whole content area in iOS 26, as reported for
  [Flutter](https://github.com/flutter/flutter/issues/184507) and
  [.NET MAUI](https://github.com/dotnet/maui/issues/36248)

The comparisons with Weather, Safari and other AI apps come from general
knowledge, not from a test. The hitch target does too.
