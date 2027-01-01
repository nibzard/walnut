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

## Checks

`ios/uitest/run.sh` runs the `Voice` tests in a simulator with recorded
speech and a local WebSocket server. Run the same test through a relay to
the real endpoint to check the protocol. The relay adds the key, so the
simulator does not need one.

## Decisions

- The microphone button and a hold on **Send** both keep the text for
  review. Only a tap on **Send** sends it. Niko decided this on
  2027-01-01, because a wrong word must not go straight to the Nut.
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

- How accurate is it with a real voice, in Croatian, and in a noisy room?
- Does a Bluetooth headset keep its first words?
- Does VoiceOver start and stop the microphone button correctly?
