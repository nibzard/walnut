# iPhone UX review

Review date 2027-01-01. Uncommitted `ios/app` in `wal-ui` on `de8eec3`.

## Method

XCUITest drove the app on a separate iPhone 17 simulator with iOS 27.0.
`simctl` made 13 recordings of 12 scenarios. The review used a made-up API key and a
scripted local endpoint. It did not test a physical phone, a real
provider, photos, VoiceOver, or the approval flow.

The videos and the test driver are on the MacBook Pro in
`~/Movies/walnut-ux-review`.

## Findings, most serious first

| # | Finding | Evidence |
| --- | --- | --- |
| 1 | A `.nut` file cannot be opened. Files shows a blank preview. | `test11OpenNut`. No `fileImporter` or `onOpenURL` in `ios/app`. |
| 2 | The keyboard covers the **Hatch** button. Only the keyboard ✓ submits. | `test05ManyNuts` |
| 3 | The next send also sends an earlier failed message. After a relaunch, **Retry** is gone. | `test03Chat`. `chat_nut_with_options` runs the open turn first. |
| 4 | Any text saves as a connected key. The first message then fails with a raw 401 error and no link to the key. | `test02BadKey` |
| 5 | The result of an export is off screen in a long chat. General errors use the same position. | `test07Export`. The banner was at y = -503. |
| 6 | A queued message has no visible confirmation when the user is not at the bottom. | `test04Interrupt` |
| 7 | The jump button never shows while the keyboard is open. | `test03Chat`, `handleScrollEdgeChange` |
| 8 | The hatched Nut does not look like its preview. | `nuts2` |
| 9 | Tables and quotes show raw Markdown. Code blocks lose their line breaks. | `test03Chat` |
| 10 | The Nut name in the toolbar is 0.3 points wide, so it is invisible. | `test10Audit` |
| 11 | A new chat opens with the portrait under the status bar. | `test08Slash` |
| 12 | "Tap to connect" opens **About**. | `heroCharacterStage` |

## Accessibility

- Tap areas: banner × 10×10, **Refresh models** 10×12, **Retry** 37×18,
  Nut arrows 26 to 28 points. Apple recommends 44×44.
- Button text on the accent color has a contrast of 2.22:1 in dark mode
  and 4.27:1 in light mode. The usual minimum is 4.5:1. These values come
  from the theme colors.
- At the accessibility extra-large text size, the composer placeholder is
  cut off and the keyboard hides most of the hatch form.

## Open questions

- Can the user answer an approval on the phone? The source has no control
  for it. No scenario tested it.
- Do the findings hold on a physical phone with a real provider?
