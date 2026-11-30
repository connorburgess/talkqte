# Speaker names and shared-screen context

Two questions came from the owner's first real call with TalkQTE beside a Google Meet call, with Granola also running:

1. Granola labelled remote speakers with the names Meet showed, while TalkQTE showed **You**, **Speaker 1**, **Speaker 3**. How could TalkQTE learn who is speaking?
2. Granola can take snapshots of shared screens. Would images of a shared screen give cues the referent when people say "this one" or "that button"?

This is a research record and a **candidate**, not a commitment. No product code, permission or provider request changes with it. Everything was read on **1 December 2026** from public pages, with no account, sign-in or install. A linked statement is what that page says. **Claimed** marks marketing, a vendor comparison or another third party. **Inference** marks a conclusion of this document that no source states. Nothing here comes from the owner's meeting.

## What TalkQTE does today

- **Capture.** A live session takes the microphone (**You**) and, on macOS 14.2 and later, a Core Audio global system-audio tap (**Them**). That tap uses the "System Audio Recording Only" permission (`NSAudioCaptureUsageDescription`), not Screen Recording ([system audio plan](system-audio-plan.md), update of 25 November 2026; [PRIVACY.md](../PRIVACY.md)). The Info.plist string tells people TalkQTE does "not save audio or record your screen". The ScreenCaptureKit application-audio host remains in the code ([application-audio host](native-application-audio-host.md)), but the live session's system audio comes from the tap.
- **Names.** The transcription provider diarizes **Them** into numbered speakers. A person can rename a speaker by hand. Since PR 521, a final remote line of exactly "My name is …" offers **Use name**, with its quote and timestamp, and applies the name only on confirmation ([speaker-name suggestions](speaker-name-suggestions.md)). That page states that no calendar attendee, voice identity or model output is used to infer a name.
- **Calendar.** The calendar adapters read titles, times and link flags. Attendees and organizers "are never accessed" (`src-tauri/src/calendar.rs`; [calendar prompts](calendar-prompts.md), [calendar agenda](calendar-agenda.md), [direct calendars](direct-calendars.md)).
- **Cue requests.** Requests carry transcript lines and context text only. The default cue model is `claude-haiku-5-5`, and TalkQTE's pinned price table caps a session at 400 requests and an estimated $0.50 ([own-key cues](own-key-cues.md)). **Ask** sends one explicitly authorized question with the transcript, within its own $0.25-per-question reservation ([live questions](live-questions.md)).

## Part 1: speaker names

### What the other note-takers document

- **Granola reads the meeting app's own interface through macOS Accessibility.** Its speaker tags work for Meet, Zoom and Teams on macOS and Windows. They use "the participant names and active-speaker information that your meeting app shows. Accessibility reads this from the app's interface; the Meet extension reads it from Google Meet." Accessibility is not used "to record your screen, capture audio". Without tags, transcripts show Me and Them. People sharing one room device cannot be separated, past transcripts are not tagged, and participants are not notified ([speaker attribution](https://docs.granola.ai/help-center/taking-notes/speaker-attribution)). For Meet, Granola supports Chrome only, through the Accessibility grant or its Chrome extension, and leaves a line unnamed when there is no clear active speaker ([Google Meet](https://docs.granola.ai/help-center/taking-notes/speaker-attribution-google-meet)). Admins can pre-grant the permission on managed Macs ([enterprise admins](https://docs.granola.ai/help-center/taking-notes/speaker-attribution-for-enterprise-admins)). Granola does not mention captions, calendar attendees or voice identification for speaker tags. No page dates were shown.
- **Notion AI Meeting Notes** does the same for Zoom: "Notion reads who's in the call and who's speaking from the Zoom app on your Mac". It needs Accessibility and macOS 13 or later, runs "locally", may briefly open Zoom's Participants panel, and leaves lines unnamed during crosstalk, with duplicate names, shared rooms or pinned tiles ([Zoom speaker labels](https://www.notion.com/help/get-speaker-labels-in-zoom-calls)). For Meet it uses a browser extension. Where a note is linked to a calendar event, it "can also label the other participant by name" in one-to-one calls ([AI Meeting Notes](https://www.notion.com/help/ai-meeting-notes)).
- **Recall.ai's Desktop Recording SDK** "uses the operating system's accessibility APIs to programmatically detect call state, participant joins, and who's speaking". On Mac the Meet tab must be visible or in picture-in-picture ([SDK FAQ](https://docs.recall.ai/docs/desktop-recording-sdk-faq)). Its [explainer](https://www.recall.ai/blog/speaker-labels-and-names-explained) (updated 27 November 2026) also covers voiceprints and matching calendar invitees.
- **Bot-based tools take names from the platform.** Otter's notetaker bot tags Zoom speakers from "your video platform's own participant list — not from Otter's voice recognition", and Otter separately learns voices once a person tags a speaker ([speaker identification](https://help.otter.ai/hc/en-us/articles/21665587209367-Speaker-Identification-Overview), read from the help centre's search excerpt). Fathom's API returns a speaker's display name and a "matched calendar invitee email" ([transcript API](https://developers.fathom.ai/api-reference/recordings/get-transcript)).
- **Calendar and remembered voices (claimed).** Krisp's release notes say a linked calendar fills in participant names ([release note](https://krisp.launchnotes.io/announcements/ann_qa9Y71TRClRFq)). Jamie "suggests speakers from past meetings" ([changelog](https://www.meetjamie.ai/changelog/recognize-anyone)). Neither documents how.

### Options

| Option | What it yields | macOS permission and consent | Privacy and terms | Reliability | Effort in TalkQTE |
| --- | --- | --- | --- | --- | --- |
| **A. Read the call app's participant names and active-speaker indicator through Accessibility** (Granola's and Notion's method) | The names the app shows, and who the app highlights as speaking, as time-stamped events | New **Accessibility** grant (System Settings → Privacy & Security → Accessibility), requested by a process-trust check; no Info.plist usage string exists for it | Reads only another app's visible interface on this Mac; nothing is sent. No Google statement on third parties reading Meet's interface was found; Google's terms address automated access against robots instructions, which this is not (inference). Workspace admins can restrict recording extensions, not Accessibility clients | Chrome builds its web accessibility tree only when an assistive client asks; it enables a basic mode on a role request and full mode when `AXEnhancedUserInterface` is set, after a two-second debounce ([Chromium source](https://chromium.googlesource.com/chromium/src/+/main/chrome/browser/chrome_browser_application_mac.mm); [commit 34d5b59](https://chromium.googlesource.com/chromium/src/+/34d5b59a67da7b0ea1a3eb90835467eb63e7262e), 23 January 2024). Setting that attribute is known to disturb window managers ([Hammerspoon issue](https://github.com/Hammerspoon/hammerspoon/issues/3224)) and raises memory use. Meet's structure is not an interface and can change. Crosstalk, room devices and pinned tiles give no clean signal | A native reader per call app, a time alignment between highlight events and diarized **Them** speakers, then the PR 521 confirmation flow. Medium per app; Meet in Chrome first |
| **B. Read Meet's live captions through Accessibility** | Caption text with the speaker's name, which can be matched to transcript text rather than time | Same Accessibility grant; captions must be on, and they are on "only for you" ([Meet help](https://support.google.com/meet/answer/15077804)) | As A | Speaker names in Meet's caption region are documented only by third parties scraping the page ([s-anand, 16 May 2026](https://groups.google.com/g/s-anand/c/S8F0K9t5GqA); [TranscripTonic](https://github.com/vivek-nexus/transcriptonic), whose FAQ lists breakage from "Google Meet updates"). Whether Chrome's basic mode exposes the caption region is not answered | Shares A's reader; text alignment is stronger evidence than timing, but it needs the person to turn captions on |
| **C. Browser extension in Chrome** | Caption or participant text from the page's DOM | Extension install and a host permission for `meet.google.com`; Chrome Web Store rules require disclosure and consent in the product's own interface ([user data policy](https://developer.chrome.com/docs/webstore/program-policies/policies), [limited use](https://developer.chrome.com/docs/webstore/program-policies/limited-use)) | A second product to review, publish and keep in sync; it sees the whole Meet page | Breaks with Meet's markup, as above | Large: an extension, a local channel to the app, and store review |
| **D. Calendar attendees as candidate names** | A list of invited names (`attendees[].displayName`, optional, plus email), not who spoke ([Calendar API events](https://developers.google.com/workspace/calendar/api/v3/reference/events)) | No new macOS permission where a calendar is already connected; a new data category for TalkQTE, which today never reads attendees | Attendee names and emails become session data; must stay local and out of model requests unless separately disclosed | A one-to-one call with one remote voice is the only case where the list implies a name, as Notion limits it. Otherwise it is a pick list | Small: read attendees for the chosen event, offer them in the existing rename control |
| **E. Provider speaker naming from what is said** | A name inferred from the conversation, such as an introduction | None new | Names inferred by a model; the provider already receives the audio | AssemblyAI's speaker identification "uses conversation content to infer who's speaking" and "cannot extract names if none are present" ([docs](https://www.assemblyai.com/docs/speech-understanding/speaker-identification)); ElevenLabs realtime has `infer_speaker_names` on `scribe_v3_live` ([diarization guide](https://elevenlabs.io/docs/eleven-api/guides/how-to/speech-to-text/realtime/diarization)). Deepgram documents diarization only ([docs](https://developers.deepgram.com/docs/diarization)) | Small for ElevenLabs users; overlaps the PR 521 introduction rule |
| **F. Voice enrolment** | The same named person recognized across meetings | Consent of each enrolled person; voice data is biometric in several jurisdictions (inference) | Stored voiceprints at the provider; Speechmatics builds identifiers from 5–30-second clips, per customer and project ([speaker identification](https://docs.speechmatics.com/speech-to-text/features/speaker-identification)) | Good for regular colleagues, useless for first meetings | Large, and outside the current privacy promises |
| **G. Screen capture plus on-device text recognition of tile names** | Names printed on video tiles | New **Screen Recording** permission, with its screen-recording indicator and periodic re-confirmation | Captures everything in the meeting window to find a label | No write-up of this approach was found; layouts, gallery views and hidden windows defeat it (inference) | Large and fragile |

**Other call apps.** Zoom's desktop live transcription shows names, and Granola and Notion read Zoom's names and active speaker through Accessibility, so the Zoom app exposes them in practice. Zoom's Realtime Media Streams have active-speaker events and user names ([RTMS data types](https://developers.zoom.us/docs/rtms/data-types/); [15 November 2026 changelog](https://developers.zoom.us/changelog/rtms/november-15-2026/)), but they are a server-side Zoom app needing Developer Pack credits ([RTMS](https://developers.zoom.us/docs/rtms/meetings/)), as [live input options](live-input-options.md#zoom) already records. Teams shows names in live captions ([Microsoft support](https://support.microsoft.com/office/dc1a8f23-2e20-4684-885e-2152e06a4a8b)); Graph roster notifications carry participant changes, not the speaker ([Graph](https://learn.microsoft.com/en-us/graph/changenotifications-for-onlinemeeting)); Granola reads the Teams desktop app through Accessibility ([Teams](https://docs.granola.ai/help-center/taking-notes/speaker-attribution-teams.md)). Slack huddles have English live captions that are not saved ([Slack help](https://slack.com/help/articles/4402059015315)); no official source on names in them or a huddle API was found. Granola shows only Me and Them in huddles (claimed, by a competitor).

**Meet's official interfaces do not give the speaker.** The REST API lists participants of an active conference (`latestEndTime IS NULL`, with display names, and room devices named by the admin) ([participants](https://developers.google.com/workspace/meet/api/guides/participants)), but has no active-speaker or per-utterance speaker data; listing conferences returns "only … conferences where you're the meeting organizer" ([conferences](https://developers.google.com/workspace/meet/api/guides/conferences)), and its scope is sensitive and needs Google's app verification ([scopes](https://developers.google.com/workspace/meet/api/guides/authenticate-authorize)). The Media API shuts down on 15 January 2027 ([release notes](https://developers.google.com/workspace/meet/release-notes)).

### How option A fits TalkQTE (inference)

The mixed **Them** stream is diarized into numbered speakers. A reader of the call app's interface yields events such as "the app highlighted *Ada Park* from 10:42:03 to 10:42:09". If a diarized speaker's finished lines overlap one highlighted name far more than any other, TalkQTE can offer **Use Ada Park for Speaker 1?**, citing the overlapping lines and the fact that Meet highlighted that name. This is the PR 521 proposal and confirmation path with a second kind of evidence. Everything PR 521 guarantees stays: memory-only offers, confirmation required, manual naming wins, and offers retire on Stop, source removal and reconnect. Captions (option B), when on, let the same proposal cite matching words instead of overlapping time. The names never go to a cue or notes provider unless the person confirms them, which already puts confirmed names into the transcript.

## Google Meet names: design and first slice

The owner set the priority on 1 December 2026: "we just need a way to get real names from meets". This section is that design. It is inference built on the sources above, and parts of it depend on a live check (below).

### The most reliable route

Read Meet's own interface in Chrome through macOS Accessibility: the **name on each participant tile** and **which tile Meet highlights as speaking**. This is the method Granola, Notion and Recall.ai document. It does not need captions. When captions are on, the caption region adds a second, stronger kind of evidence (the speaker's name next to words that can be matched to TalkQTE's transcript). That is a later addition, not a requirement.

What the person needs:

- **Chrome**, with the Meet tab visible in a window or in picture-in-picture. Recall.ai documents that requirement on Mac. A hidden or background tab gives no names, and TalkQTE says so instead of guessing.
- **The Accessibility permission** for TalkQTE, turned on once in Settings or onboarding before any call. The owner's rule from the same call is no permission prompts mid-meeting, so TalkQTE never asks for it while a session runs. **Settings → Providers & keys → Permissions → Check permissions** (PR 558) already checks keys, microphone and system audio before a call ([provider keys](provider-keys.md)); Accessibility would be a fourth line there, asked only when the setting is turned on.
- **A setting, off by default**: **Use names shown in Google Meet**. Names are read and matched only on this Mac and are never sent anywhere until the person confirms one. A confirmed name then appears in the transcript like a manual rename.

### How a name lands on "Speaker N"

TalkQTE's **Them** stream is one mixed audio stream, diarized into **Speaker 1**, **Speaker 2** and so on. The reader produces intervals such as "Meet highlighted *Ada Park* from 10:42:03 to 10:42:09". For each diarized speaker, TalkQTE adds up how long that speaker's final lines overlap each highlighted name, counting only moments when exactly one remote tile is highlighted. It offers a name only when all of these hold:

- the speaker has at least **3 final lines** and **6 seconds** of single-highlight overlap;
- one name has at least **80%** of that overlap;
- no other diarized speaker in the session leads with the same name.

The thresholds are starting values, to be tuned with the live check. The offer uses the PR 521 flow unchanged: **Use Ada Park for Speaker 1?**, with a new evidence line, "Google Meet showed Ada Park speaking during these lines", and the overlapping lines listed. **Use name**, **Dismiss name suggestion** and **Rename manually** behave as they do today:

- nothing applies without confirmation;
- a manual name wins;
- dismissal holds for the session;
- offers retire on Stop, source removal and reconnect.

A "My name is …" introduction and a Meet highlight that disagree are shown together as a conflict, as two introductions are today. Since PR 563, pausing or turning off cues leaves transcription running, so name reading and offers continue with them. Reading ends only when the person ends the meeting with **Stop live session** in the notebook. The companion bar carries no name offers, matching PR 521's main-window-only rule.

The matcher needs each line's **end** time. A transcript `Segment` carries only its start (`at_ms`), so the first slice adds an optional end time from the provider's word or utterance timing, such as Deepgram's start plus duration. A line without one counts until the next line from the same source starts. Whether `at_ms` is audio time on the session clock, rather than the time the text arrived, must be confirmed in code before the slice. If it is arrival time, transcription delay shifts every line and the overlap rule must allow for it.

### Hard cases

| Case | What TalkQTE does |
| --- | --- |
| **A conference room joins as one participant, several voices** | Diarization splits the room into several speakers, and all of them overlap the room's tile name. Because two speakers lead with the same name, no offer is made. The notebook says "Google Meet showed one name, *Room 4B*, for Speakers 2 and 3; name them yourself". Granola documents the same limit. |
| **One person split across two speaker numbers** (seen in the owner's call) | It looks the same as the room case, so it is handled the same way: no automatic offer, a note naming the shared Meet name, and manual naming. Merging speakers is a separate transcript-quality question. |
| **The listener themselves** | The listener's own voice is **You**, from the microphone. The system-audio tap excludes TalkQTE but not the call, and the listener's voice is not played back by Meet, so it should not appear in **Them** (inference). The listener's own tile, labelled "You" in Meet, is excluded from candidates. If speaker playback leaks a remote voice into the microphone, that echo is the existing echo guard's job, and **You** is never renamed from Meet. |
| **People joining late** | A new tile simply starts producing intervals. A new diarized speaker gathers evidence from its first line, with no special handling. |
| **A name changes mid-call** (a renamed guest, a truncated or changed tile label) | Intervals are keyed by the displayed text. A different name for an unconfirmed speaker becomes a conflict. A confirmed name never changes silently, which is the PR 521 rule. Tiles labelled as a presentation or screen share are ignored. |
| **Crosstalk, several tiles highlighted** | Those moments count for nobody. |
| **Two different people with the same display name** | Each is offered the same name, and the person can edit either. This is not treated as a conflict, because it is two speakers with one name each. |
| **Reconnect** | Unchanged from PR 521: speech after a reconnect is **Them**, and no Meet evidence relinks it. |
| **Meet tab hidden, Safari or Firefox, or Meet's layout changes** | No intervals and no offers. The setting shows "Not reading names: keep the Meet tab visible in Chrome", and manual naming still works. |

### First implementation slice (one PR)

**feat(speakers): offer names from call-app speaking intervals.** This slice is pure Rust plus UI wording, fully testable in hosted CI, and independent of how Chrome's accessibility tree turns out to look.

- A new `speaker_evidence.rs` takes bounded speaking intervals (name, start, end, own tile, presentation tile) and accepted final **Them** lines with diarized IDs and end times. It applies the overlap rule above and feeds `speaker_name_suggestions.rs` a second evidence kind beside the introduction grammar. All PR 521 bounds stay: 32 pending offers, 200 decisions, memory only, main-window commands only, and no proposal bodies in companion payloads.
- An optional line end time flows from the transcription adapters into accepted segments. *As built (PR for `cb/meet-speaker-name-matcher`): deferred. The adapters already report an end time, but carrying it into transcript lines means editing the engine and capture files that the transcript-quality branch is changing. Lines are confirmed as capture (audio) times, and each counts until the next remote line starts.*
- The notebook wording covers the new evidence line and the "shared name, name them yourself" note.
- No reader, setting or permission yet. Intervals come only from tests (and, if useful, the development lab with fictional data).
- **Rust tests** (fictional names only):
  - a clean two-speaker overlap produces two offers;
  - below-threshold evidence produces none;
  - crosstalk moments are excluded;
  - a room or split speaker sharing one name gets a note and no offer;
  - the own tile and presentation tiles are ignored;
  - a late joiner is named from its own lines;
  - a name change becomes a conflict before confirmation and is ignored after it;
  - a manual name wins;
  - dismissal holds;
  - Stop, reconnect and source removal retire offers;
  - the bounds hold;
  - lines without an end time use the next line's start.
- **Browser tests** for the new evidence wording, the conflict and the shared-name note.

**Second slice:** the Chrome reader itself, macOS only. It adds the off-by-default setting and the Accessibility request in Settings and onboarding, never during a session. It walks only the frontmost Meet tab's tree, with no `AXEnhancedUserInterface`, polling about twice a second while a session runs and stopping at Stop. Its parser is tested against recorded **fictional** accessibility trees captured during the check below. Captions as evidence come in a third slice.

### What only a live call can answer, and the check

Unknown until tried: whether Chrome, read by an outside app without screen-reader mode, exposes Meet's tile names and a speaking marker at all; what that marker looks like; how far it lags the voice; and how a room device or a presentation tile appears.

**About five minutes for the owner, with no TalkQTE build and nothing installed:**

1. Join a Meet in Chrome from this Mac, and from a phone or second computer with another of your own accounts named, say, "Test Guest". Keep the Meet tab in front. Captions can stay off.
2. In System Settings → Privacy & Security → Accessibility, allow **Terminal** (you can remove it afterwards).
3. While **Test Guest** talks continuously, run this in Terminal (it reads Chrome's front window locally and prints its accessible text into a file; it may take up to a minute):

   ```sh
   osascript -l JavaScript -e '
   const win = Application("System Events").processes.byName("Google Chrome").windows[0];
   const out = [];
   function walk(el, depth) {
     if (depth > 60 || out.length > 3000) return;
     const read = (f) => { try { const v = el[f](); return typeof v === "string" ? v.trim() : ""; } catch (e) { return ""; } };
     const text = [read("name"), read("description"), read("value")].filter(Boolean).join(" | ");
     if (text) out.push(read("role") + ": " + text.slice(0, 100));
     let kids = []; try { kids = el.uiElements(); } catch (e) {}
     for (const kid of kids) walk(kid, depth + 1);
   }
   walk(win, 0); out.join("\n");' > ~/Desktop/meet-guest-talking.txt
   ```

4. Stay silent on both sides and run it again into `~/Desktop/meet-nobody-talking.txt`. Then, while you talk yourself, run it into `~/Desktop/meet-me-talking.txt`.
5. Run `diff ~/Desktop/meet-nobody-talking.txt ~/Desktop/meet-guest-talking.txt`, and check whether "Test Guest" appears in the files at all.

Report three things: whether the guest's name appears; whether anything in the diff changes with who is talking; and how long each run took. Share only those findings, not the files, which contain whatever Chrome's window showed. If the name appears but nothing marks the speaker, the route falls back to captions (repeat with captions on and look for a "Captions" region) or to names offered from the participant list without timing.

## Part 2: shared-screen snapshots

### What Granola and others document

- **Granola** ([capture shared screens](https://docs.granola.ai/help-center/taking-notes/capture-shared-screens), no page date) takes snapshots of screens shared by *others*, not your own, and attaches them to the note "to improve your notes". It works with the Zoom app, Meet in Chrome and Teams, on macOS 14 or later. On macOS it may need **Accessibility and Screen Recording**. It pauses when the meeting window is not visible, offers "Turn off for this meeting", lets you remove each image, says the images are "uploaded to Granola so they can sync to your note", and reminds you to "Always get consent when taking snapshots of shared screens". An in-meeting offer to turn it on suggests it is off by default (inference). Enterprise workspaces need an admin to enable it. Retention, capture frequency and which model provider sees the images are not stated. Its engineering post says the feature was built on the Accessibility access already used for speaker labels ([Building Snapshots](https://www.granola.ai/blog/some-ideas-take-a-few-fridays), dated 6 October).
- **Google Meet's own notes** now "automatically capture and include screenshots of presented content", notify the presenter, and let admins allow this always or only when recording is on ([Workspace Updates, 3 August 2026](https://workspaceupdates.googleblog.com/2026/08/visual-screenshots-now-included-in-Google-Meet-meeting-notes.html)). This is the platform's own bar for notice.
- **Others.** Otter's 2023 launch post says its bot "automatically captures" shared slides ([announcement](https://otter.ai/blog/otter-surpasses-1-billion-meetings-transcribed-and-launches-otterpilot-tm-the-smart-ai-meeting-assistant-to-eliminate-note-taking-and-automate-meeting-summaries)). Fireflies records meeting video with shared screens on paid plans ([blog](https://fireflies.ai/blog/fireflies-ai-auto-capture-screen-recordings)). Zoom AI Companion has a "Use screen share content with OCR" setting, described only in community posts ([Zoom community](https://community.zoom.com/t5/Zoom-AI-Companion/AI-Companion-setting-quot-Use-screen-share-content-with-OCR-quot/m-p/226510)).

### Permission

Still images need **Screen Recording**, which TalkQTE does not hold. ScreenCaptureKit asks the person for screen recording permission before capturing content ([ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit)), and `SCScreenshotManager` (macOS 14) uses the same content filters ([SCScreenshotManager](https://developer.apple.com/documentation/screencapturekit/scscreenshotmanager); [WWDC23 session 10136](https://developer.apple.com/videos/play/wwdc2023/10136/)); that it needs the same grant is an inference. macOS offers the two levels separately: "You can allow apps to record both your screen and audio, or just your audio" ([Mac User Guide, macOS 26](https://support.apple.com/guide/mac-help/mchld6aa7d23/26/mac)). TalkQTE now asks only for audio. Snapshots would therefore add a broader prompt, macOS's periodic re-confirmation for screen recording (monthly since Sequoia, per [9to5Mac](https://9to5mac.com/2024/08/14/macos-sequoia-screen-recording-prompt-monthly/); no Apple source for macOS 26 was found), a change to the Info.plist promise, and a change to PRIVACY.md. Detecting that a *remote* person is presenting has no official signal in Meet, Zoom or Teams; Granola uses Accessibility for it (inference from its permissions), which is fragile per app.

### What TalkQTE would capture, keep and send (proposal)

- **What.** One still of the call window the person chose, never the whole display, and never the TalkQTE windows.
- **When.** Only when the person explicitly asks, in the first step (below). No timer, no detection of sharing.
- **Where and how long.** In memory, downscaled to at most 1,568 pixels on the long edge, shown as a thumbnail in the request review; discarded after the request completes or is cancelled, and at Stop. Never written to disk, saved with a meeting or exported.
- **What is sent.** That one image, with the Ask question and transcript, to the cue provider the person already chose, with their own key. Automatic cues stay text-only.
- **Consent wording (draft).** "Include a picture of the call window with this question? TalkQTE takes one picture of *[window name]* now, shows it to you, and sends it with your question to *[provider]* using your key. It may show other people's screens, documents or messages. Ask the others in the call first. The picture is not saved."

### Cost

Claude 5.5 models count image tokens as ⌈width/28⌉ × ⌈height/28⌉, with a long-edge limit of 2,576 pixels; a 1920×1080 image is 2,691 tokens, and 1,568×882 is 1,792 ([vision](https://platform.claude.com/docs/en/build-with-claude/vision); [pricing](https://platform.claude.com/docs/en/about-claude/pricing)). With TalkQTE's pinned input prices (Haiku 5.5 $0.10, Sonnet 5.5 $2, Opus 5.5 $4 per million tokens), one 1,568-pixel image costs about **$0.0002** on Haiku, **$0.0036** on Sonnet and **$0.0072** on Opus. Arithmetic for a 60-minute meeting:

| Pattern | Images sent | Haiku 5.5 | Sonnet 5.5 | Opus 5.5 |
| --- | --- | --- | --- | --- |
| On request only (about 5) | 5 | $0.001 | $0.02 | $0.04 |
| One new image every 2 minutes, sent once | 30 | $0.005 | $0.11 | $0.22 |
| One new image every 30 seconds, sent once | 120 | $0.02 | $0.43 | $0.86 |
| The latest image on every cue request (the 400-request cap) | 400 | $0.07 | $1.43 | $2.87 |

The last row would break the $0.50 session cap on Sonnet and Opus, before any text. Prompt caching cuts repeat reads to 0.05× only if the image sits in a stable prefix before the moving transcript (inference from the caching rules). OpenAI and Gemini count images differently: about 2,448 tokens for a 1920×1080 image at high detail on current GPT models ([OpenAI vision](https://developers.openai.com/api/docs/guides/images-vision)), and 1,120 by default on Gemini 3 and 4 ([Gemini media resolution](https://aistudio.google.com/docs/tokens)).

### Benefit

Adding slides to meeting transcripts improved summary relevance by about 9% in one study ([Kirstein et al., EMNLP 2024](https://arxiv.org/abs/2410.14545)). For presentations, interleaved slides and transcript worked best ([Gigant et al., 2025](https://arxiv.org/html/2504.10049v1)). Key content often sits on slides "not explicitly verbalized" ([NUTSHELL](https://arxiv.org/html/2502.16942v2)). No study of resolving "this button" or "that slide" from screen images was found, and multimodal models are reported to struggle with demonstratives in pointing tasks ([arXiv 2506.00065](https://www.arxiv.org/pdf/2506.00065)). The benefit to cues is a hypothesis to test with TalkQTE's blind-judged lab, not a claim.

### Privacy risks, plainly

- **Other people's screens.** A snapshot captures what someone else chose to show, often without knowing an image leaves the call. Under US federal law an "electronic communication" includes images, and one-party consent applies to a party to the call ([18 U.S.C. §2510](https://www.law.cornell.edu/uscode/text/18/2510), [§2511](https://www.law.cornell.edu/uscode/text/18/2511)); all-party-consent states and claims against AI note-taker vendors are unsettled ([Bloomberg Law, January 2026](https://news.bloomberglaw.com/litigation/ai-notetaking-poses-wiretapping-discovery-and-ethical-pitfalls)). The UK regulator treats screenshots as monitoring needing a lawful basis and transparency ([ICO, October 2023](https://ico.org.uk/about-the-ico/media-centre/news-and-blogs/2023/10/ico-publishes-guidance-to-ensure-lawful-monitoring-in-the-workplace)). This is not legal advice.
- **Client material.** Designs, contracts, dashboards and customer records on a shared screen would go to a model provider under the person's own account terms, which may conflict with a client agreement.
- **Things that are not the meeting.** Notifications, chat, email previews, other tabs and a presenter sharing a whole desktop all appear in a window capture.
- **Text in images.** Text inside an image is not covered by TalkQTE's existing text bounds or excerpt limits, and can carry instructions to the model; the request must treat it as untrusted content like transcript text.

## Recommendation

Ranked, smallest first. Neither is a commitment; each needs the owner's decision before code.

1. **Names (the owner's priority): read Meet's tile names and speaking highlight in Chrome through Accessibility, and offer them through the PR 521 confirmation flow.** See [Google Meet names: design and first slice](#google-meet-names-design-and-first-slice). Run the five-minute check and the first slice (the matcher, testable in CI) in parallel. The Chrome reader follows, shaped by the check. Calendar attendees come later, as names offered in the manual rename control and never auto-assigned: TalkQTE reads no attendees today, so this is a new data category to disclose.
   - **Needs from the owner:** the five-minute check; agreement to a new Accessibility permission and its wording, asked in Settings or onboarding, never mid-meeting; a decision on whether attendee names may be read.
   - **Fictional test:** two of the owner's accounts, displayed as "Ada Park" and "Ben Ortiz", join a Meet call. Each reads a fictional script about a community garden rota in turn, with one overlap. Expected: **Use Ada Park for Speaker 1?** citing overlapping lines; nothing for the overlap; nothing applied until confirmed.
2. **Snapshots: one picture of the chosen call window, taken only when the person sends an Ask question and ticks "Include a picture", shown before it is sent and never kept.** This is smaller than the coordinator's version: no rolling "latest" image is held between questions, so nothing is captured in the background at all. Automatic cues stay text-only until a blind-judged lab run shows images help; an automatic, change-triggered mode is a later candidate.
   - **Needs from the owner:** agreement to a new Screen Recording permission (broader than today's audio-only grant) and to changing the Info.plist and PRIVACY.md promises; the consent wording; a model choice for image questions.
   - **Fictional test:** a fictional "Garden booking" mock-up with three buttons is shared in a test call between the owner's two accounts. One says "move this one to the left of that one". Ask "Which buttons were meant?" with and without the picture, and have a blind judge compare the answers. Checks: the picture shows only the chosen window; cancelling sends nothing; Stop leaves no image in memory; nothing is written to disk.

Not recommended now: a browser extension (option C), voice enrolment (F) and screen-text recognition of tile names (G).
