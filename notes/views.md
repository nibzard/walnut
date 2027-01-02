# Views that a Nut writes

Status: built in the iPhone app. Saved views on the page of the Nut are open.
Research dates 2027-01-01 and 2027-01-02.

## The idea

A view is a Lua script that returns a description of a screen. The app draws
the description with native controls.

```lua
local rows = walnut.sql_query("SELECT id, weight_g FROM shells ORDER BY id")
return {view = {
  {stats = {{label = "Shells", value = #rows}}},
  {chart = "bar", data = rows, x = "id", y = "weight_g"}
}}
```

The model writes the script for the task. It runs the script with the `lua`
tool that it has today. If the result has a `view`, the app draws it under
the reply. There is no new tool, table, file format, or dependency. The log
keeps the script and its result as a record of kind `view`, so a deleted chat
also deletes its views.

## Why this form

| Option | Result |
| --- | --- |
| The model writes the values of a chart in its reply | The model can copy a value wrong. The chart is old when the data changes. |
| The model writes HTML or SVG for a web view | It can draw anything. It does not look native, VoiceOver reads it poorly, and the app must block scripts and network access. |
| **Lua returns blocks** | The values come from SQL. The script can run again. The app controls the look, dark mode, and text size. |

## The blocks

| Block | The app draws |
| --- | --- |
| `stats` | Cards with one large number each |
| `chart` | A bar, line, point, area, or pie chart with Swift Charts, which is part of iOS |
| `table` | A table that sorts on a tap and has a search field when it is long |
| `text` | Markdown, with the same code as a reply |
| `input` | A slider or a picker. A change runs the script again with the Lua table `INPUT` |
| `button` | A button that sends a message to the Nut |
| `draw` | Rectangles, circles, ellipses, lines, and labels, zoomed to fit the card |

The first six blocks cover common tasks. `draw` covers the rest: a floor
plan, a seating plan, a diagram, a game board. Add a block only when a real
task needs one.

## Rules

- A view can only read. The app runs it with the read-only Lua path that
  replay uses. A button sends a message, so each change goes through the
  chat, its permissions, and undo.
- A reply shows the result from the time of the reply. The script runs again
  when the person changes an input.
- While a slider moves, one script runs at a time. The next run uses the
  newest value.
- A long view opens at the question, so that the first controls are visible.
- To keep a view, save the script as a skill and run the skill again.
- The runtime checks the blocks before it accepts a view. The model gets the
  first problem as an error and can correct the script.
- If a block is not known, the app shows the others and skips it. An old app
  can open a newer Nut.
- The terminal shows the text of the reply.

## Evidence

`gpt-6-luna` at low effort got requests in a Nut with made-up data. They
included a dashboard, a pie chart, a slider, a picker, a box with shells
drawn to scale, a request in Croatian, and plain questions that need no view.

| Check on the final runtime | Result |
| --- | --- |
| Drew a view when the request needs one, and only then | 36 of 36 runs |
| The view changed when its input changed | All views with an input |
| Median time for the turn | About 2 seconds |

An earlier test of 12 requests read the scripts and did not run them again
with an input. It missed that the instructions told the model to decode
`INPUT` as JSON text. `INPUT` is a table, so each slider failed. Run the
script with an input to check it.

The model also returned one block without a list, or a list without the
`view` key. The runtime accepts both forms. It also accepts an empty reply
after a view.

The [runtime check](../smoke/cases/pocket-view/check.py) and the
[interface test](../ios/uitest/Tests/Views.swift) cover the slider, the sort,
the drawing, and the button.

## Time on a physical iPhone

Measured on an iPhone in the installed app, with four views that the model
wrote and a Nut with made-up data. Each script ran 10 times with the
optimized library and 3 times with the unoptimized library.

| Script | Unoptimized, median | Optimized, median |
| --- | --- | --- |
| Filter with a picker | 281 ms | 6 ms |
| Dashboard | 443 ms | 10 ms |
| Line chart | 220 ms | 5 ms |
| Plan to scale | Not measured | 6 ms |
| First script after the start of the app | 3583 ms | 276 ms |

The goal for a slider was less than about 100 milliseconds. Only the
optimized library reaches it. `ios/pocket.sh` and `ios/probe.sh` use the
`release` profile for this reason. The `ci` profile is not optimized.
Compile the Swift code with `-O` as well. An Xcode project that links the
library must use `target/aarch64-apple-ios/release/libwalnut_probe.a`. These times do not include
the time to draw the result.

## Open questions

- Does the model still pick a view for the right requests when the chat is
  long? It must not draw a chart for each answer.
- Should the page of the Nut list the saved views, so that each one shows
  current data when it opens?
- Can a view replace the calculator, so that its code can go?

## Pocket checks on 2027-01-02

The [scripted checks](../smoke/cases/pocket-view/check.py) use a temporary
Nut and a local provider. A failed view followed by a corrected script
once saved a second row. The same test now leaves one row. A separate
request can still add another. A named photo appears once in the saved
reply, and a numeric record needs no label. Changing a control preserves
the other inputs to the skill.

For one test Nut with a shells table, listing table names returned 84
characters. Reading all table definitions reached 8,000 characters.
Median tool times over five warm runs were 3.2 ms and 0.82 ms respectively.
A saved Lua calculation took 167 ms. These measurements used the local
Pocket library under concurrent test load. They exclude model latency.
They do not estimate phone performance or token savings.

How often does a live model choose the short query and
the explicit image block across languages and long chats?
