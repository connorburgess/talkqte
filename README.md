# TalkQTE

## Stay grounded. Respond in the moment.

A quiet meeting companion on your Mac. TalkQTE brings one source-backed cue beside a live call so you can follow the conversation and respond while the moment still matters. Afterward, it can turn the transcript into cited meeting notes—or work alongside the note-taker you already use. No bot joins the meeting room.

**[Explore talkqte.com](https://talkqte.com) · [Build from source](#run-the-current-prototype) · [Follow the roadmap](ROADMAP.md)**

[![A dark basalt basin of still water, with ripples around one warm amber point of light. TalkQTE website artwork.](docs/assets/talkqte-signal-surface.jpg)](https://talkqte.com)

**Build-from-source alpha.** macOS is the first target. There is no supported signed macOS release or public installer yet. The implementation includes live transcription and model cues with your own API keys; dependable real-call behavior and useful timing still need validation.

## Confirm speaker names

In the live transcript, a remote speaker's explicit **My name is …** introduction
can offer a name with its original quote and timestamp. **Use name** requires your
confirmation; transcription and speaker attribution may be wrong. Manual rename
and reset always take precedence. Suggestions are local, live-only and introduce
no provider calls or calendar/voice identity inference. See [scope and limits](docs/speaker-name-suggestions.md).

## One cue, with its source

A context reminder, a question you could ask, a key line just said, or a question asked of you: one cue at a time, quoting where it came from. Hold it, dismiss it, or let it pass. **Pause cues** keeps the conversation transcribing without new cues; **Stop live session** ends capture.

This fictional exchange illustrates the intended experience, not a measured result:

| In the conversation        | TalkQTE could surface                        |
| -------------------------- | -------------------------------------------- |
| “Can we commit to Friday?” | “Earlier, legal said review takes two days.” |
| You need to respond        | “Will the draft be ready Wednesday?”         |
| The timing is settled      | Clear the cue and stay quiet.                |

The goal is relevant help while you keep listening. Accuracy, semantic understanding, and participation benefits remain unproven; phrase-based rules still run alongside model cues. See the [design and research notes](docs/research.md).

The live model policy favors useful sourced context over repeated questions, treats brainstorming as exploration, and stays quiet without an evidenced reason to interrupt. A narrow local check also suppresses copied questions without new cited speech. These checks do not establish live model quality; see [cue policy and limits](docs/own-key-cues.md#usefulness-policy-and-limits).

## What the alpha includes

- **A floating companion and live notebook.** Source quotes, Hold, Dismiss, Pause cues, Stop, your own notes, an explicit read-only **Live transcript** peek of the last lines (with a line count on the bar), an explicit read-only **Prepared notes** peek for local working notes, Focus lines, and eligible selected prior notes during a live session (local only; never sends notes to providers or grants processing; native macOS focus, Spaces, and VoiceOver checks still pending), and the transcript. [Controls and limits](docs/glance-mode.md).
- **Live transcription and model cues.** Choose Deepgram or ElevenLabs for transcription, and Anthropic, OpenAI, or Gemini for cue decisions and meeting notes. The app calls your chosen services directly with your keys; each provider bills your account. [Provider setup](docs/provider-keys.md).
- **Interview nudges.** Open This meeting and choose Session type → Interview before starting an own-key session for brief reminders of relevant details already supplied about an example, contribution, reasoning or outcome. The mode adds no context sources and is instructed to use supplied evidence; it can still produce unsupported cues, and usefulness remains unvalidated. [Interview mode](docs/interview-mode.md).
- **Prepare before a call.** Opt-in macOS Calendar prompts offer an editable meeting title before a linked event. **Prepare session** opens the notebook without starting capture; Calendar titles stay out of provider requests. [Calendar prompts](docs/calendar-prompts.md).
- **Names within one meeting.** Rename Deepgram remote speaker labels in live or saved transcripts. These are provider guesses, not verified identities; names stay scoped to that meeting and appear in its transcript export and confirmed meeting-note requests. [Speaker names and limits](docs/meeting-history.md#remote-speaker-names).
- **Prior context you can inspect.** Import selected file notes or notes through the development Granola connection. Saved meetings can supply written or kept meeting notes for later sessions; transcripts are excluded. Prior context explains automatic-selection and archived/unavailable states. During an own-key session, **Review prior-note sharing** can approve exact copies for cue requests; default Start excludes them. This is not a supported live Granola integration. [Prior context](docs/run-the-prototype.md). Granola notes without a valid meeting date are skipped rather than dated from their creation or last edit. A [durable integration backend](docs/integration-catalog.md) is under development for Granola continual sync; [Granola access, full-transcript routes and outbound cue limits](docs/granola-integration-capabilities.md) remain explicit.
- **Fireflies integration in development.** Native setup and scoped archive-sync commands with macOS Keychain storage, metadata-only listing, **Settings → Integrations**, and **Meetings → Imported context** are wired. Search matches titles on the current page only; filters also apply only to that page. Transcript, summary and note text are not searched. Changes received while browsing retire pending reads; an account/scope change clears the old listing and offers a reload. Stop or Disconnect retires pending setup replies; late rate limits still apply. Archive import grants no model access, and live Fireflies account and native macOS acceptance remain pending. [Implementation and limits](docs/fireflies-app-sync.md) · [Integration UX](docs/context-integrations-ux.md).
- **Cited notes after the call.** Request cited meeting notes, then edit, keep, or discard them. A validation failure can be reviewed for one final retry within a combined $1 worst-case estimate; nothing retries automatically. Limits and estimates include the full serialized provider request, so escaped source text or a large request can be refused before sending even below the raw transcript limit. In **Meetings**, edit saved meeting notes locally or explicitly revert to their original kept text; the transcript stays unchanged and saving clears that saved meeting’s Ask conversation. Renaming or archiving keeps an unsaved draft; review the latest saved revision explicitly before saving it. **Review regeneration** can send the whole available saved transcript, optionally with your written notes, after an explicit frozen-revision/provider/estimate review. Check and edit its draft, then explicitly **Replace saved notes**; generation failures leave the existing summary unchanged. If a replacement write reports a failure, copy your draft before reopening to check the saved revision. Current and saved requests share at most two sent attempts and a $1 worst-case estimate in this app run; reopening does not reset the allowance. Known truncation and oversized/unpriced sources are refused. [Regeneration boundaries](docs/saved-notes-regeneration.md). Review the exact Markdown before exporting. [Meeting notes](docs/meeting-notes.md).
- **Optional meeting organization.** Non-empty sessions save to Meetings by default; choose ask-each-time or off in Settings. Search, filter by date or notes, read, rename, archive, export, delete, or drag meetings into collapsible folders and arrange their order. Folder selectors and Move up/down controls work without dragging. [Kept meetings](docs/meeting-history.md).
- **Local diagnostics.** Review settings, fixed error codes and applicable cue-request counts without meeting text. No saved cues does not prove model quiet; newly kept meetings retain content-free session outcome counts in native metadata; older meetings remain unknown. Diagnostics and saved meeting details explain those outcomes separately from process-global usage. [Investigating missing cues](docs/cue-diagnostics.md).

The alpha is free for personal use and internal work under the license below; you pay your providers directly. The website's **Pro** offering—pay as you go without managing keys—is planned and unavailable.

## Run the current prototype

The app uses Rust, Tauri 2, React, and TypeScript. On macOS, install **Node.js 22**, the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml), and **Xcode Command Line Tools**. The bundle requires macOS 14 or later; native behavior on every supported version has not been verified. See [Tauri's prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
git clone https://github.com/connorburgess/talkqte.git
cd talkqte
npm ci
npm run desktop
```

`npm run dev` opens the notebook at `http://127.0.0.1:1420` as a browser-only preview. It has no native capture or live provider session. `npm run build` checks and builds the frontend; `npm test` runs browser behavior tests.

For platform prerequisites, unsigned Windows/Ubuntu test artifacts, and their limits, see the [platform guide](docs/platforms.md). Local ad-hoc rebuilds can repeat macOS access prompts because their code identity changes; [prompt and key-store limits](docs/provider-keys.md#repeated-macos-access-prompts) explain the distinction. Signed installation, updates, and recovery remain [release-readiness work](docs/release-path.md); mobile companions are a [future direction](docs/mobile.md).

## Live session

The Notebook puts **Start live session** first when your providers are available. Working notes remain editable before a call; **Export Markdown…** stays hidden while nothing exists to export and appears once notes exist or after a session ends (and in saved-meeting details). On macOS outside lab runs, an optional, default-off **Apple Calendar agenda** (separate from pre-call prompts, reading only Apple Calendar’s local Mac cache for yesterday through +14 days, bounded at up to 100 calendars, 10,000 scanned items, and 250 shown events with explicit results-limited disclosure when capped, and never uploading calendar data or reading attendees) lets you prepare an upcoming meeting before you start. Included-calendar filter IDs save locally in Settings (all returned calendars until filtered; an empty selection hides all calendars); preparing a meeting sets an agenda-attributed editable session title locally without starting capture or contacting providers (editing makes it a custom title; disabling or revoking Calendar access retires an unedited agenda-derived title without erasing an unrelated pre-call or custom title, and never alters an already-started live session; a title you start with can later save to Meetings, export in Markdown, or carry provenance if you explicitly select and approve that kept meeting as Prior context) ([Calendar agenda](docs/calendar-agenda.md)). Ad-hoc start always remains available. During a live session, a single unified live header keeps session status, timer, **Stop live session**, and **Cue processing** controls above the workspace with routing and transcript-saving details tucked into a disclosure (and an on-demand **Schedule glance** showing cached local schedule status when the agenda is enabled). **This meeting** and **Prior context** stay folded until you need them; **Transcript** and **Ask** cross-link directly (with **Ask** showing a quiet empty state until transcript lines arrive); **Meetings** pairs search with a compact **Filters** disclosure and active-filter chips; **Settings** organizes preferences into selected categories with compact active provider setup, expandable API key rows, and grouped **Local device checks** (microphone check plus an optional, default-off, pre-call mirrored local **Camera check** on macOS 14+ — never recording, saving, or sending camera frames to providers; native macOS camera hardware, camera-indicator release, and accessibility acceptance remain pending); and the sidebar footer shows native build provenance on desktop (or `Browser preview` outside Tauri). The footer distinguishes the working copy from locally kept meetings. See [Notebook states and limits](docs/notebook-ready-polish.md).

1. In **Settings → Your API keys**, choose your transcription and cue providers and add their keys. macOS stores them in the Keychain. Without the required keys, the app explains what to add.
2. Read the disclosure beside **Start live session**. In ordinary own-key builds, starting immediately enables capture, cloud transcription, and cue processing for new speech. On macOS 14.2+, the session can also capture system audio from all other apps, excluding TalkQTE; where unavailable it uses the microphone alone. Use headphones, and make sure everyone whose speech is captured knows and agrees.
3. Hold or dismiss a cue as needed. **Pause cues** and **Turn off cues** stop cues while transcription continues. Only ending the session stops the audio: **Stop live session** in the notebook (it asks first), the companion's **Call ended** card, or the automatic stop-and-save after a long stretch with no one heard. The companion has no Stop, and closing the notebook does not end a session. If a session ends mid-call, **Resume this meeting** continues it in the same saved meeting with a marked gap; after a crash, the next launch offers the unsaved transcript. Stop can drain already-captured audio and wait briefly for final results. Review the saved meeting, request cited notes, or export afterward.

Imported or saved prior notes are not automatically sent to the cue provider. Turn cues off and explicitly select the notes in **Cue processing → Review processing** before including them; the transcript keeps going meanwhile. On macOS, call-start offers are on by default and can be turned off; automatic start is off unless you explicitly enable it in Settings. [Call-start controls](docs/call-prompt.md).

## Ask about a meeting

During or after the current session, open **Ask**, or open one saved meeting in **Meetings**. **Send** shares your question, the whole available selected transcript and up to three prior Q&A exchanges with your selected provider and own key. This is separate from cue approval; opening the panel sends nothing. Prior answers help with follow-ups but are never evidence. Answers cite exact transcript lines and can be wrong. Over-limit or truncated transcripts are refused rather than silently using a tail. Q&A stays in memory and is not saved or exported; clearing chat does not reset budgets. See [scope, controls and limits](docs/live-questions.md).

## Where your meeting goes

- **Cloud processing:** audio goes to the selected transcription provider; approved transcript context goes to the selected cue provider. Meeting-note requests send the transcript only after their separate confirmation. There is no on-device transcription or silent fallback to another service.
- **On your Mac:** TalkQTE does not save audio unless you turn on **Keep a local audio recording of each session** (off by default), which keeps each session's audio with its meeting on this Mac only. Saved meetings contain transcripts, notes, and shown conversation cues in unencrypted local files, until you delete them. Change the default auto-save behavior in Settings; exports and backups have their own lifecycle.
- **Still to validate:** real-call capture, native Stop/recovery and focus, latency, accessibility, and whether cues help without distracting. Automated fictional checks do not establish those outcomes. Start with synthetic material rather than sensitive meetings.

Read [Privacy](PRIVACY.md), [native validation](docs/native-validation.md), and the [product readiness plan](docs/product-readiness.md) for the full boundaries and open acceptance checks. [Troubleshooting](docs/troubleshooting.md) covers setup and recovery.

## Contribute and license

TalkQTE is built in public. Read [CONTRIBUTING.md](CONTRIBUTING.md) for focused pull requests, human sign-offs, the contributor agreement, and fictional test-data requirements. See [SECURITY.md](SECURITY.md) for reporting a vulnerability.

**Source-available under the [Sustainable Use License 1.0](LICENSE)**, not an OSI-approved open-source license. Personal use and ordinary internal workplace use—including your own consulting work—are free. Selling, white-labeling, incorporating it into a commercial product, or offering a paid hosted service requires a separate agreement. The license governs; see the [licensing guide](LICENSING.md) and [name and logo guide](TRADEMARKS.md).

[Website artwork provenance and license](docs/assets/README.md).

### Importing reference notes

**Prior context → Add notes from files** supports a reviewed batch of up to 20 Markdown, text or TalkQTE JSON files (1 MB each, 4 MB total). Readable notes remain reviewable when another file fails. Undated file references can stay **Unknown date**; source dates are optional and never replaced by import time. Nothing is selected, imported or approved for provider processing automatically. See [file formats and limits](docs/note-file-formats.md#multiple-files-and-review). Native multi-file picker/accessibility acceptance remains separate from browser fixtures.

### Connecting calendars

**Settings → Capture & prompts** includes direct **Google Calendar** and
**Microsoft Outlook** connections for each provider the build has a client ID
for, explicit per-account calendar selection,
manual sync, optional five-minute sync, and disconnect. Selected events appear
in the Notebook calendar and Schedule glance; preparing a meeting stays local
and does not start capture or approve calendar data for model processing.
**Calendars on this Mac** remains an optional separate connection. In the calendar
date controls or week strip, Left/Right move by one day and Home/End select the
first/last visible day. Tab enters the week strip once; shortcuts leave text
editing and controls outside the calendar unchanged.

Direct sign-in requires shipped OAuth client registrations. A provider without
one is not shown at all; with neither, Settings says calendar sign-in is not
available yet and points to **Use macOS Calendar for upcoming meetings**. Normal
users will sign in rather than create a Cloud project. Maintainers create the
registrations with [calendar sign-in setup](docs/calendar-signin-setup.md);
Google comes first and Microsoft is optional. Automatic sync starts
off and pauses after restarting TalkQTE. See [direct calendars](docs/direct-calendars.md)
for scope, limits and outstanding real-account/native acceptance. Full guided
onboarding remains planned.
