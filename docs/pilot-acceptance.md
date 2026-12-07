# Pilot and wider-release acceptance criteria

Status: proposal, awaiting owner decisions. Refreshed 7 December 2026 against `main` at `a2fdbebf`; it replaces the 9 November proposal, which assumed on-device transcription. Agreeing it invites no one. Starting a pilot is a separate decision.

There are two gates:

- **Invited pilot.** A few invited people use a macOS build with their own Deepgram and Anthropic keys in their own meetings.
- **Wider release.** A public download from the website. Every pilot criterion still applies, and the wider release adds the ones in its own section.

A criterion passes only when its evidence is recorded in this repository, naming the build commit, the machine and what was checked. Tests and fictional takes count only for the parts they cover. They never stand in for a real meeting or a real device. Each criterion has one of three statuses: **Met**, **Partly** (the missing part is named) or **Not started**.

## Open owner decisions

1. **Meeting apps the pilot claims.** Proposal: Google Meet in Chrome and Zoom on macOS. Other apps would be described as untested, not as supported.
2. **Windows in the pilot.** Proposal: macOS only. Windows call audio has not yet captured anything, even in the VM ([first check](platforms.md#call-audio-first-check-in-the-vm-7-december-2026)). If Windows is in, row W8 becomes a pilot criterion.
3. **Signing and Developer ID.** The owner declined the $99-a-year Developer ID on 6 December. Proposal: pilot users get an unsigned build and open it past Gatekeeper with written steps. A wider release cannot ship without Developer ID signing and notarization ([release path decisions](release-path.md#open-decisions-for-the-owner)).
4. **Matched comparison.** Two choices remain open. First, the number of counted sessions: the [protocol](comparison-study.md#minimum-and-maximum-number-of-sessions) proposes eight (16 at most), and the old placeholder of six would leave the design unbalanced. Second, the minimum effect a wider release needs. Proposal: eight sessions, run before the wider release but not required for the pilot.
5. **Cue usefulness bar for the pilot.** This is the share of shown cues that a blind judge rates useful or partly useful on real transcripts. Proposal: at least 40% where two judges agree, with no rise in interruptions per hour.
6. **Telling other participants.** Choose between a short notice the person can copy before a call and the current written statement that telling others is their own responsibility. Proposal: the copyable notice. Either way, TalkQTE must not imply that it collects consent.
7. **Google Calendar for pilot users.** While Google keeps the app in Testing, each user must be added by name (100 at most), sees an unverified-app screen and must sign in again every 7 days ([what Testing means](calendar-signin-setup.md#what-testing-means-for-you)). Proposal: add pilot users as test users, and apply for Google verification before the wider release.

## Invited pilot

### In a real meeting

| # | Criterion | Check | Status |
| --- | --- | --- | --- |
| P1 | A person without developer tools installs the build, adds their keys and starts a session from onboarding | One install on a Mac other than the development Mac, following [onboarding](onboarding.md) and the [clean-Mac checklist](release-path.md#clean-mac-checklist) steps 5–6 | Not started |
| P2 | Own keys: stored in the Keychain and checked with their provider. A rejected or unreachable key gets a named message, and no session starts without its keys | Offline tests, then a wrong key on an installed build | Partly: [offline and CI keystore tests](provider-keys.md#evidence), [messages](troubleshooting.md#live-session). The owner has used their own keys on installed builds since 1 December. The real Keychain on a signed build is not checked |
| P3 | Provider failure: a dropped Deepgram stream reconnects and says how much speech was lost. A cue refusal, rate limit or failure stops cues with a reason and never stops transcription | Offline tests, then one forced failure during a session on an installed build | Partly: [reconnecting](cloud-transcription.md#reconnecting), [stop rules](cloud-transcription.md#what-stops-it) and [cue caps](own-key-cues.md#caps-and-the-spend-estimate) are tested offline. Not tested on a real network or in a real meeting |
| P4 | The session survives the meeting: nothing in the call dock ends it, and resuming or recovering from a crash keeps one meeting | Offline tests, then one real meeting with a pause, resume and forced quit | Partly: built and tested offline ([kept meetings](meeting-history.md#keeping-a-meeting)). No real-meeting check is recorded |
| P5 | Both sides heard on macOS: the microphone as You and the call as Them, with each permission explained before macOS asks | Real meeting on an installed build, then the first prompts on a clean Mac | Partly: the owner's real meetings on installed builds saved two-sided transcripts and two-track audio ([roadmap T6](../ROADMAP.md)). The first prompts have not been seen on a clean Mac ([permission text](release-path.md#current-state)) |
| P6 | Echo: on laptop speakers, the other side's speech does not come back as You lines | One real meeting on speakers and one on headphones, on an installed build, duplicate You lines counted | Partly: echo cancellation removes about 10 dB on saved meetings, and in a fictional take it cut copied You lines from 14 to 1, but replayed through Deepgram on six saved meetings it left more copies past the text guard (42 to 137), so it is off by default (opt-in with `TALKQTE_ECHO_CANCEL=on`). Residual suppression after it (opt-in with `TALKQTE_ECHO_SUPPRESS=on` as well) cut those unflagged copies to 7 on the same replay, losing more near-end words during double talk (12 of 198 lines missing, 3 without it). Not measured on a live call ([roadmap T6](../ROADMAP.md)) |
| P7 | Cues appear in real meetings and meet the usefulness bar (decision 5) | Real meetings on an installed build with cue outcome counts, then blind judging of their transcripts | Not met: two real meetings showed no cues ([roadmap T7](../ROADMAP.md), [outcome diagnostics](cue-outcome-diagnostics.md)). In replays on held-out meetings, blind judges rated 36–55% of cues useful or partly useful; only 1 to 4 of 47 were clearly useful ([lab evidence](own-key-cues.md#running-list-on-by-default)) |
| P8 | Stop rule: if a pilot user says a cue made them miss speech, the pilot pauses and the finding is written up before cues change | The rule is in the invitation, and every report is recorded | Partly: written in the [comparison protocol](comparison-study.md) (D3) but not yet in a pilot invitation |
| P9 | The companion stays above the meeting, never takes keyboard focus, and works in full screen and while screen sharing in the claimed apps | Manual check in each claimed app on macOS | Partly: some checks are recorded and others are still [pending](native-validation.md#remaining-manual-acceptance-checks) (roadmap R2) |
| P10 | Keyboard and reduced motion work in the notebook and the companion; VoiceOver is checked once and its issues are listed | Browser and axe tests, then a native keyboard and VoiceOver pass on one Mac | Partly: browser tests pass, and native keyboard checks are recorded on one Mac ([validation](native-validation.md#keyboard-focus-follow-up)). VoiceOver is not checked |

### What leaves the Mac and what stays

| # | Criterion | Check | Status |
| --- | --- | --- | --- |
| P11 | Nothing is sent before the person approves the session's review, which names what goes to Deepgram and what goes to Anthropic | Offline tests and the review on an installed build | Met by offline tests and installed builds ([when audio is sent](cloud-transcription.md#when-audio-is-sent), [Privacy](../PRIVACY.md#where-your-meeting-goes-in-brief)) |
| P12 | Other participants: the app says, before a session, that telling them is the person's responsibility, plus decision 6 | Read in the installed build | Partly: stated in [Privacy](../PRIVACY.md), and the local recording shows "Let the others know". Nothing is shown at session start ([readiness note](product-readiness.md#telling-other-participants)) |
| P13 | Kept meetings: auto-save is the default, with **Ask each time** and **Don't save** offered. Deleting one meeting, or all of them, removes its transcript, notes and audio files | Offline tests, then a delete on an installed build with the folder inspected | Partly: [offline tests](meeting-history.md#evidence). No check of the folder on an installed build is recorded |
| P14 | Local audio recording is off by default, kept only on the Mac, excluded from exports and deleted with its meeting | Same as P13 | Partly: built and used on installed builds ([Privacy](../PRIVACY.md)). Deletion is not checked on an installed build |
| P15 | Calendar: Google sign-in with read-only scopes. Disconnecting removes its tokens and synced events, Microsoft stays hidden, and the attendee details used for speaker sides stay on the Mac | Offline tests and one connect and disconnect on an installed build | Partly: the owner's own account was connected on an installed build on 1 December ([direct calendars](direct-calendars.md), [attendee sides](calendar-attendee-sides.md)). Disconnect is not checked on an installed build |
| P16 | Any other connection the pilot build offers (Granola, Fireflies) has connect, a stated scope, disconnect and deletion of imported copies | Fictional checks, plus one real account if it is offered | Partly: [Granola checks](granola-import-validation.md#privacy-boundary-checks) and the [Fireflies archive](fireflies-app-sync.md#deleting-the-local-archive). Neither has been checked with a real account |
| P17 | Anything a person can share, such as Diagnostics, holds no audio or transcript text | Review of each Diagnostics field and log path | Partly: the [headless isolation tests](granola-import-validation.md#what-is-established-13-november-2026) predate **Settings → Diagnostics**, and its fields are not reviewed against this rule |

### Support

| # | Criterion | Check | Status |
| --- | --- | --- | --- |
| P18 | The invitation names the supported setup: Apple silicon, macOS 14 or later, English or Multilingual, and the apps from decision 1 | Invitation text checked against [budgets](budgets.md#proposed-first-supported-setup) | Partly: the setup is written down. The app does not warn about unsupported meeting apps |
| P19 | Known limits, troubleshooting, the provider cost per meeting hour, and a feedback route with a stated response time | Documents reviewed against the build | Partly: [troubleshooting](troubleshooting.md) and [operating estimates](operating-estimates.md#total-per-meeting-hour-with-todays-defaults) exist. There is no feedback route or release note |
| P20 | Pilot data: what the project collects from pilot users, where it is kept, for how long, and how it is deleted on request. No meeting content is kept unless the person shares it | Written before the first invitation | Not started |

## Wider release

| # | Criterion | Check | Status |
| --- | --- | --- | --- |
| W1 | A signed and notarized build installs on a clean Mac without warnings. An upgrade keeps data and settings, a rollback works, and the uninstall help says what remains (keys stay in the Keychain) | [Clean-Mac checklist](release-path.md#clean-mac-checklist) on macOS 14 and on the current macOS | Not started: needs a Developer ID (decision 3) |
| W2 | Updates are signed and never offered during a call | Two signed candidates on one Mac | Partly: implemented and tested but switched off ([updates](release-path.md#updates)) |
| W3 | The matched comparison meets the agreed effect, with no listening-cost finding left open | The [protocol](comparison-study.md), with the size set in decision 4 | Not started |
| W4 | Every pilot finding is fixed or listed as a known limit, and VoiceOver issues are fixed and rechecked | Pilot record reviewed | Not started |
| W5 | Each claimed meeting app has been checked on each claimed macOS version, and resource budgets are met on the lowest supported Mac (M1, 8 GB) | [Budget confirmation](budgets.md#to-confirm-the-targets) and the P9 checks repeated | Not started: measured on an M5 Pro only |
| W6 | Google Calendar is verified by Google, or calendar is off in the release | Google verification complete | Not started |
| W7 | The provider bill for a real meeting hour matches the estimate | One measured live session | Partly: [estimates](operating-estimates.md) only |
| W8 | Windows, only if claimed: both sides of a call with keys, Stop and the microphone-only fallback (D3); the companion in a real meeting app (D2); a signed installer (D4) | [Real-machine checklist](platforms.md#what-a-person-must-check-on-a-real-machine) | Partly: VM checks without keys ([companion](platforms.md#companion-keyboard-and-scaling-in-the-vm-7-december-2026), [call audio](platforms.md#call-audio-first-check-in-the-vm-7-december-2026)). Nothing has been captured yet |
| W9 | The website and README claim only what this page shows as met | Copy reviewed against this page | Ongoing |

## Removed since 9 November

- The speech-model download, cancellation and removal checks. On-device transcription was removed on 16 November.
- The network-denied live session. Transcription is cloud-only now, so P11 covers what is sent instead.
- "Audio is never written to disk" and "nothing is retained after quit". Kept meetings and local recording exist now, so P13 and P14 replace these.
- The false-suppression rate on the fictional suite. Usefulness is now judged blind on real transcripts (P7).
