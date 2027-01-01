# Voice input on the iPhone

Research date 2027-01-01. The code is in
[`VoiceInput.swift`](../ios/app/VoiceInput.swift).

## Which model

Use `gpt-live-transcribe`. OpenAI
[recommends it for live audio](https://developers.openai.com/api/docs/guides/realtime-transcription)
and it costs [$0.017 per minute](https://developers.openai.com/api/docs/models/gpt-live-transcribe).
The [event reference](https://developers.openai.com/api/reference/resources/realtime/client-events)
says that Whisper 1 and the GPT-4o transcription models shut down on
2027-02-26.

## What the live endpoint does

Measured from Linux with 6.8 seconds of synthetic English speech. Each
setting ran once, so read the times as rough values.

| `delay` | First words after the session is ready |
| --- | --- |
| `minimal` | 0.4 s |
| `low` | 0.8 s |
| not set | 1.3 s |
| `high` | 1.5 s |

- The guide offers `delay` for this model. The event reference allows it
  only for `gpt-realtime-whisper`. The endpoint accepts it, and the times
  change. `session.updated` does not show it.
- The final text arrives 0.5 to 0.8 seconds after the commit. All settings
  gave the same words.
- A bad key does not fail the connection. The server opens it and then
  sends an `error` event with the code `invalid_api_key`.
- A commit with less than 100 ms of audio returns
  `input_audio_buffer_commit_empty`.
- The model has no voice activity detection. The app must commit.

## Languages and delay

Measured on 2027-01-01 with seven sentences of synthetic speech: four in
English, two in Croatian, and one that mixes them. This table uses four of
the sentences, each clean and with pink noise, four times per setting. It
shows the share of wrong words.

| `languages` | `delay` | English | Croatian | Mixed | First words |
| --- | --- | --- | --- | --- | --- |
| `en, hr` | `low` | 0% | 21% | 28% | 0.9 s |
| not set | `medium` | 0% | 29% | 10% | 1.3 s |
| `en` | `medium` | 0% | 35% | 17% | 1.3 s |
| `en, hr` | `medium` | 0% | 7% | 3% | 1.3 s |
| `en, hr` | `high` | 0% | 0% | 14% | 1.8 s |

- The final text takes 0.5 to 0.7 seconds after the commit at each setting.
- Without `languages`, Croatian words came back in Japanese, Korean and
  Cyrillic letters. The same kind of error was in the first real chats.
- Table and column names in `keywords` did not help. With `low` they put a
  wrong name into clear English.
- The endpoint refuses the whole session for one unknown code, for a code
  with a region such as `hr-HR`, and for an empty list. The error lists the
  codes that it accepts.

## Checks

`ios/uitest/run.sh` runs the `Voice` tests in a simulator with recorded
speech and a local WebSocket server. Run the same test through a relay to
the real endpoint to check the protocol. The relay adds the key, so the
simulator does not need one.

## Decisions

- The microphone button and a hold on **Send** both keep the text for
  review. Only a tap on **Send** sends it. Niko decided this on
  2027-01-01, because a wrong word must not go straight to the Nut.
- The app sends the languages of the iPhone, its keyboards, and its region,
  in this order. The language of the system alone is not enough: a wrong
  list is worse than no list. The app drops each code that the endpoint does
  not accept.
- `delay` is `medium`. It costs 0.4 seconds before the first words.
- Slide left during a hold to cancel.
- A lost connection, a phone call or a switch to another Nut keeps the
  text and never sends it.
- The app sends the personal key directly to OpenAI, as the chat does.
  OpenAI [recommends WebRTC](https://developers.openai.com/api/docs/guides/realtime-websocket)
  for mobile apps, but the build has no package manager. A WebSocket needs
  only Foundation.
- A recording stops after five minutes, so a forgotten microphone does not
  keep sending.

## Open questions

- How accurate is it with a real voice and in a noisy room?
- Does a Bluetooth headset keep its first words?
- Does VoiceOver start and stop the microphone button correctly?
