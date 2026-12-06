# TalkQTE

## Stay grounded. Respond in the moment.

TalkQTE keeps meetings on target. It is a quiet companion beside a live call on your Mac: it transcribes the conversation and shows one cue at a time, such as a question you could ask or a question put to you by name, each quoting the line it came from. After the call it can write cited meeting notes. No bot joins the call.

**[talkqte.com](https://talkqte.com) · [Quick start](#quick-start) · [Documentation](docs/README.md) · [Roadmap](ROADMAP.md)**

[![A dark basalt basin of still water, with ripples around one warm amber point of light. TalkQTE website artwork.](docs/assets/talkqte-signal-surface.jpg)](https://talkqte.com)

**Build-from-source alpha.** macOS 14 or later comes first; there is no signed release or installer yet. You use your own provider keys, and each provider bills your account directly. It has not been validated in real calls, and cues can be wrong. The alpha is free for personal use and internal work under the license below; the website's **Pro** plan is planned and not available.

## What it does today

- **One cue at a time, with its source,** in a floating companion beside your call. Hold it, dismiss it or let it pass; **Pause cues** stops cues while transcription continues. [Companion](docs/glance-mode.md)
- **Live transcription with your own keys:** Deepgram or ElevenLabs for speech, and Anthropic, OpenAI or Gemini for cues and notes. It hears your microphone and, on macOS 14.2 or later, other apps' audio such as the call. [Provider setup](docs/provider-keys.md)
- **A quiet live list beside the cues (off by default):** turn it on in Settings to keep the topics of the conversation, updated about once a minute in the notebook and the companion. It never interrupts. [Live list](docs/own-key-cues.md#live-list-off-by-default)
- **"Asked you"** when someone puts a question to you by name. [Name rules](docs/cue-model.md#the-listeners-name-beside-the-model)
- **Cited notes and questions after the call:** request meeting notes that cite the transcript, then edit, keep or discard them; ask about a meeting and get answers that cite its lines. [Meeting notes](docs/meeting-notes.md) · [Ask](docs/live-questions.md)
- **Meetings kept on your Mac** to search, organize, export or delete; turn auto-save off in Settings. [Kept meetings](docs/meeting-history.md)
- **Prior context you choose:** notes from files, or notes from your saved meetings. Nothing from them is sent to a provider unless you approve it for the session. [Prior context](docs/run-the-prototype.md)
- **Prepare from your calendar:** see upcoming meetings from the Mac's Calendar, or a direct calendar sign-in where the build includes one (connected accounts sync automatically while TalkQTE is open), and prepare a session without starting capture. [Calendar agenda](docs/calendar-agenda.md) · [Direct calendars](docs/direct-calendars.md)
- **Speaker names within a meeting:** rename remote speakers, and confirm a name suggested when someone introduces themselves. [Speaker names](docs/speaker-name-suggestions.md)

## Quick start

On macOS, install **Node.js 22**, the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml), and **Xcode Command Line Tools** ([Tauri's prerequisites](https://v2.tauri.app/start/prerequisites/)). Then:

```sh
git clone https://github.com/connorburgess/talkqte.git
cd talkqte
npm ci
npm run desktop
```

1. In **Settings → Your API keys**, choose your transcription and cue providers and add their keys. macOS keeps them in the Keychain.
2. Read the disclosure beside **Start live session**, then start. Make sure everyone whose speech is captured knows and agrees; headphones help.
3. **Stop live session** in the notebook ends the meeting after asking first; the companion has no Stop. Afterwards, review the saved meeting, request notes, or export.

The floating dock is enabled at launch and each new or resumed session, with cues unpaused. **Hide** and **Pause cues** apply to the current session; a fully idle dock stays quiet. Provider setup and session processing controls still apply.

`npm run dev` opens a browser-only preview with no capture or providers. Other platforms, previews and test commands: [running the prototype](docs/run-the-prototype.md) and the [platform guide](docs/platforms.md). Problems: [troubleshooting](docs/troubleshooting.md).

## Where your meeting goes

- Audio goes to your chosen transcription provider, and transcript context to your chosen cue provider. Meeting notes and questions send the transcript only when you ask. There is no on-device transcription and no fallback to another service.
- TalkQTE does not save audio unless you turn on **Keep a local audio recording of each session** in Settings (off by default, on this Mac only). Saved meetings (transcripts, notes, the cues shown, and any local recording) are unencrypted files on your Mac until you delete them. Turn replay uses reported end times when available; older timing is labelled **Approximate**, and an unavailable boundary leaves explicit **Audio Play** available.

[Privacy](PRIVACY.md) has the full boundaries.

## Documentation

The [documentation index](docs/README.md) lists every guide: setup, the companion and notebook, how cues are decided, meetings and notes, calendars and integrations in development, privacy and readiness, and the cue lab.

## Contribute and license

TalkQTE is built in public. Read [CONTRIBUTING.md](CONTRIBUTING.md) for focused pull requests, human sign-offs, the contributor agreement, and fictional test-data requirements. See [SECURITY.md](SECURITY.md) for reporting a vulnerability.

**Source-available under the [Sustainable Use License 1.0](LICENSE)**, not an OSI-approved open-source license. Personal use and ordinary internal workplace use—including your own consulting work—are free. Selling, white-labeling, incorporating it into a commercial product, or offering a paid hosted service requires a separate agreement. The license governs; see the [licensing guide](LICENSING.md) and [name and logo guide](TRADEMARKS.md).

TalkQTE is made by Connor Burgess (Seatbelt Labs). Copyright (c) 2026 Connor Burgess.

[Website artwork provenance and license](docs/assets/README.md).
