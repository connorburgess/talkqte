# TalkQTE

## Stay grounded. Respond in the moment.

TalkQTE keeps meetings on target. It runs beside your call on your own computer, transcribes the conversation as it happens, and shows one cue at a time: a question worth asking, or a question someone has put to you by name, each quoting the line it came from. After the call it writes meeting notes that cite the transcript.

The goal is simple: help you follow the conversation and respond well while it is still happening, without taking your attention off the people in it.

**[talkqte.com](https://talkqte.com) · [Quick start](#quick-start) · [Documentation](docs/README.md) · [Roadmap](ROADMAP.md)**

[![A dark basalt basin of still water, with ripples around one warm amber point of light. TalkQTE website artwork.](docs/assets/talkqte-signal-surface.jpg)](https://talkqte.com)

## Features

- **One cue at a time, with its source,** in a floating companion beside your call. Hold it, dismiss it or let it pass; **Pause cues** stops cues while transcription continues. [Companion](docs/glance-mode.md)
- **"Asked you"** when someone puts a question to you by name. [Name rules](docs/cue-model.md#the-listeners-name-beside-the-model)
- **Find in the live transcript.** Search within a line without losing the surrounding conversation. Enter and Shift+Enter step through matching lines. **Back to live** or Escape in the field resumes following new speech. Search stays on this device.
- **Revisit a moment during a call.** Select the bookmark beside a line, then open **Marks** to jump back to it. If the meeting is saved, its marks are too: after Stop they are listed beside the topics, and each opens its line in **Meetings**, where you can also play the recording from that line. Clear the search field to open **Last two minutes** for a still view of recent speech. Choose **Back to live** to follow new lines again.
- **Live glossary.** During a call, open **Glossary** in the transcript controls to keep up to 20 session-only terms and definitions on this device, then open the book icon beside any matching finished line to read them. Stopping or switching sessions clears the glossary.
- **Time a turn during a call.** Choose **Start turn** beside the meeting clock to track elapsed time for the current turn, **Restart turn** at handoff without resetting the meeting clock, or **Dismiss turn timer** to clear it. The timer stays in memory for the current session.
- **Live transcription** of your microphone and, on macOS 14.2 or later and on Windows, the call's audio from other apps. [Provider setup](docs/provider-keys.md)
- **A quiet live list** of the conversation's topics, updated about once a minute beside the cues. On by default in own-key sessions; it never interrupts and can be turned off in Settings or for one session. [Live list](docs/own-key-cues.md#live-list)
- **[Ask](docs/live-questions.md) during or after a call.** Check the cited transcript lines before relying on an answer. If the meeting ends while you wait, your draft stays available. Send again only if you still want an answer. To ask about one exchange, choose **Select lines** in the transcript: only those lines and your question are sent. On macOS, Ask can also use the text shown in a Google Meet (in a browser) or Zoom window once you turn that on in Settings ([what is read, kept and sent](PRIVACY.md#reading-the-meeting-window)).
- **[Meeting notes](docs/meeting-notes.md) after the call.** Request notes that cite the transcript, with the model and its estimated cost shown before you send, prepare a follow-up from selected actions and copy the edited preview to your system clipboard before keeping or discarding the draft.
- **Prior context you choose:** notes from files or from earlier meetings, sent to a provider only when you approve them for the session. [Prior context](docs/run-the-prototype.md)
- **Prepare from your calendar:** see upcoming meetings from the Mac's Calendar or, in builds set up for it, a Google Calendar sign-in, and prepare a session before the call starts. [Calendar agenda](docs/calendar-agenda.md) · [Direct calendars](docs/direct-calendars.md)
- **Speaker names:** use **Name speakers** above a live or saved transcript to label unnamed remote speakers, or confirm a name suggested when someone introduces themselves. [Speaker names](docs/speaker-name-suggestions.md). On macOS, **Settings → Capture & prompts** also has a check of what Google Meet shows in Chrome. Our goal is real speaker names from Google Meet ([roadmap](ROADMAP.md), **U9**). The check reads only when you press it and needs the macOS Accessibility permission ([what it reads](PRIVACY.md)).
- **Your meetings, saved on your computer** to search down to the exact line, gather lines from several meetings in date order, organize, export or delete, with optional local audio recording on macOS for playback. If the earlier meeting is deleted before a resumed session saves, you can keep the new transcript separately. [Saved meetings](docs/meeting-history.md)
- **Since last time and loose ends for the next call:** explicitly link saved meetings into a named series to review decisions, open questions, and actions newest-first with exact saved note-line links. Choose **Pair two entries** to keep an entry from each of two meetings side by side with both sources; TalkQTE never suggests a pair or says that anything changed. If you turn on **Suggest a series for repeating meetings**, TalkQTE offers once, after the call, to link saved meetings from the same repeating Google Calendar event; nothing links until you choose, and a repeated title alone never does. Tick open questions and open commitments there for your next call: they are still ticked after you quit, and appear on a private **Loose ends** checklist beside your live notebook that only you can tick off and that is emptied when you stop. The rows you didn't tick are shown once more after Stop, until you leave that page, with **Bring to next call**. [Since last time](docs/loose-ends.md)
- **Commitments across meetings:** confirm cited action items from a saved meeting's notes with separate optional corrections while keeping the original quote intact, then filter confirmed commitments by **Open**, **Closed**, or **All** and exact person label in **Meetings → Commitments**. Bring an open one into a call and it joins the same **Loose ends** checklist, where a tick covers it for that call only. A line you marked can also be kept as a commitment in the saved meeting, with no notes: choose **Keep as commitment** and type who it is for. Commitments stay inside their source meeting and are deleted with it. [Confirmed commitments](docs/meeting-history.md#confirmed-commitments-rust-backend-and-notebook-ui)
- **Meetings for AI apps:** off until you turn it on in **Settings → Meetings & storage**. Then AI apps on this computer that speak the Model Context Protocol can read the saved meetings you tick, and no others. [Meetings for AI apps](docs/meetings-for-ai-apps.md)

## Key details

- **Alpha, built from source.** Cues can be wrong, so check the source.
- **macOS first.** The app needs macOS 14 or later. Unsigned Windows and Ubuntu builds are made for testing; the [platform guide](docs/platforms.md) says what each one does.
- **Your own provider keys.** Deepgram or ElevenLabs transcribes; Anthropic, OpenAI or Gemini decides cues and writes notes. Each provider bills your account directly, and keys stay in your system's credential store.
- **Free for personal and internal work** under the [license](#contribute-and-license).

## Quick start

On macOS, install **Node.js 22**, the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml), and **Xcode Command Line Tools** ([Tauri's prerequisites](https://v2.tauri.app/start/prerequisites/)). Then:

```sh
git clone https://github.com/connorburgess/talkqte.git
cd talkqte
npm ci
npm run desktop
```

1. In **Settings → Your API keys**, choose your transcription and cue providers and add their keys.
2. Open **Details** under **Ready for a meeting** to check where audio and lines go, then press **Start live session**. Make sure everyone whose speech is captured knows and agrees; headphones help.
3. End the meeting with **Stop live session** in the notebook. Afterwards, review the saved meeting, request notes, or export.

`npm run dev` opens a browser-only preview with no capture or providers. Other platforms, previews and test commands: [running TalkQTE from source](docs/run-the-prototype.md) and the [platform guide](docs/platforms.md). Problems: [troubleshooting](docs/troubleshooting.md).

## Where your meeting goes

- Audio goes to your chosen transcription provider, and transcript context to your chosen cue provider. Meeting notes and questions send the transcript only when you ask; a question about selected lines sends just those lines. Text read from the meeting window, if you turn that on, goes only with a question about the whole meeting; no picture is kept or sent. There is no fallback to another service.
- During a live session, TalkQTE can write your transcript, speaker labels, notes and Focus lines to an unencrypted local recovery file, even with **Ask each time**. **Don’t save** skips periodic recovery. See [saving exceptions and recovery](docs/meeting-history.md#keeping-a-meeting).
- Saved meetings (transcripts, notes, the cues shown, and any local recording) are unencrypted files on your computer until you delete them. Audio is kept only if you turn on local recording in Settings.

[Privacy](PRIVACY.md) has the full boundaries.

## Documentation

The [documentation index](docs/README.md) lists every guide: setup, the companion and notebook, how cues are decided, meetings and notes, calendars and integrations, privacy, and the cue lab.

## Contribute and license

TalkQTE is built in public. Read [CONTRIBUTING.md](CONTRIBUTING.md) for focused pull requests, human sign-offs, the contributor agreement, and fictional test-data requirements. See [SECURITY.md](SECURITY.md) for reporting a vulnerability.

**Source-available under the [Sustainable Use License 1.0](LICENSE)**, not an OSI-approved open-source license. Personal use and ordinary internal workplace use—including your own consulting work—are free. Selling, white-labeling, incorporating it into a commercial product, or offering a paid hosted service requires a separate agreement. The license governs; see the [licensing guide](LICENSING.md) and [name and logo guide](TRADEMARKS.md).

TalkQTE is made by Connor Burgess (Seatbelt Labs). Copyright (c) 2026 Connor Burgess.

[Website artwork provenance and license](docs/assets/README.md).
