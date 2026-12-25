# Application-audio host

## In the ordinary build — 24 November 2026

Superseded on 25 November 2026: the notebook's **Listen to** choice was
removed when live sessions moved to the Core Audio system-audio tap
([system audio plan](system-audio-plan.md)). The host and the
`application_audio` command are still compiled into every macOS build, but
nothing in the notebook sends `list`, `review` or a start, so an ordinary
build never asks macOS for Screen & System Audio Recording. Only the
development launch settings below reach the listing. The rest of this
section records the host as it was wired on 24 November.

The host, the ScreenCaptureKit owner, the source worker and the
`application_audio` command are now compiled into every macOS build; the
`native-audio-spike` feature only adds the development launch settings below
and the lab paths, and stays refused in a release. Before a live session the
notebook's **Listen to** offers **Microphone**, **Microphone and one
application**, or **One application only**. An application option shows the
scope notice and says the first listing asks macOS for Screen & System Audio
Recording; **List applications** sends `list` with the acknowledgement;
choosing one and **Start live session** sends `review`, then either
`start_live_session { application: review }` (both: the microphone session
starts, declares the application, and the host's ordinary `start` attaches it)
or `startSession` (alone). The session's review names exactly its sources and
one Deepgram budget covers both streams; lines are labelled You and Them by
source; a bounded echo guard drops microphone repeats; an application that
stops, fails or never starts in a two-source session is shown while the
microphone continues ([cloud transcription](cloud-transcription.md)). The panel
no longer has its own application-alone start.

Release checks: ScreenCaptureKit is no longer a development-only framework
marker (`scripts/release-preflight.mjs`), and its bindings
(`objc2-screen-capture-kit`, `objc2-core-media`, `objc2-core-graphics`) are in
the release notices. No entitlement is added: the app is not sandboxed, and
ScreenCaptureKit needs none outside the App Sandbox. macOS has no Info.plist
usage key for ScreenCaptureKit capture, so its prompt names the app and the
in-app notice carries the disclosure; the microphone usage string was
corrected to say audio goes to Deepgram after approval. The deployment target
stays macOS 14.0; ScreenCaptureKit audio needs 13.0.

Two limits carry over to the ordinary build: the filter uses the first
display reported, so an application only on another display is untested; and
the helper processes captured with an application are fixed when it is
listed, so a browser tab or call window whose audio starts in a helper opened
later may not be captured.

None of it has been run: no application was listed, no prompt shown and no
stream created. Roadmap item **T2** stays open; the device checks it still
needs are listed there.

## The development host — 13 November 2026

With the `native-audio-spike` Cargo feature on macOS, the app
gained one path that can select an application and start the
[source worker](native-audio-owner.md#source-worker-and-transcript-sink--13-november-2026).
It was not run:
no application was listed, no permission prompt was shown and no stream was
created for this change. Roadmap item **T2** stays open.

## Selected-browser diagnostic — 14 November 2026

The dated implementation and offline checks below are historical. A later
bounded device diagnostic on macOS 26.4 compared QuickTime Player with Chrome
for Testing 158.0.8127.18 using cached fictional meeting media. It used a
separate, locally signed audio-only ScreenCaptureKit probe, not the TalkQTE
host or recognizer. Only aggregate sample counts, peak and RMS were retained;
no audio or video was retained, and no microphone input or model calls were used. Existing
permission was used without changing settings or requesting another grant.

| Selected source / filter                             | Buffers | Samples at 16 kHz mono |    Peak |     RMS |
| ---------------------------------------------------- | ------: | ---------------------: | ------: | ------: |
| QuickTime Player, main process                       |     618 |                197,760 | 0.67734 | 0.06820 |
| Chrome for Testing, main process                     |     616 |                197,120 |       0 |       0 |
| Chrome for Testing, listed verified helpers included |     616 |                197,120 |       0 |       0 |

Each meter ran once for 12 seconds and completed native Stop without an error
or unsupported buffer format. QuickTime's exact fictional document was
verified, positioned at zero, unmuted and played once, then paused. Two earlier
preparation attempts stopped before any playback/capture: a desktop bridge
startup failure and an unsupported scripting document-ID report. Neither is
capture evidence.

Chrome ran in one dedicated instance with an isolated profile. The browser and
its helpers were verified through executable paths inside that installation,
bundle identifiers and parent process relationships. The helper that Core
Audio reported as actively outputting audio was a direct child of that
browser, with bundle ID `com.google.chrome.for.testing.helper`. It started
after the initial process-tree inspection. ScreenCaptureKit omitted it from
both capture-time application listings, so **both actual inclusion sets
contained only the selected browser's main process**. No unrelated browser or
application was added. This was not a successful test of capturing the absent
helper.

The main-only probe process ran approximately 6.45–19.05 seconds after playback
release, overlapping three fictional clips; the second ran at 19.05–31.66
seconds, overlapping two later clips. These are process bounds, not precise
stream-start timestamps. Page clip events support that overlap, and Core Audio
reported the helper's output active throughout both meters. Different clips
were compared, so this is not a sample-for-sample comparison. Playback stopped
after about 45.5 seconds; the dedicated browser, audio helper, local server and
temporary profile were released. QuickTime remained paused.

**Conclusion and limits.** The existing list-based helper inclusion cannot
include an audio-active helper absent from ScreenCaptureKit's listing. The
Chrome filters yielded silence while the same probe captured nonzero QuickTime
PCM. Core Audio's active-output flag does not prove that the helper produced
nonzero samples, and no one verified physical speaker audibility. Direct
helper capture, browser transcription and Google Meet remain unverified; this
record establishes neither browser support nor an end-to-end TalkQTE pass.

**Next readiness blocker and acceptance.** Establish a supported way to capture
only the selected browser's verified audio-producing process, including one
that starts after selection, without including unrelated apps. Apple's
[application filter](<https://developer.apple.com/documentation/screencapturekit/sccontentfilter/init(display:includingapplications:exceptingwindows:)>)
accepts `SCRunningApplication` objects; its
[application metadata](https://developer.apple.com/documentation/screencapturekit/scrunningapplication)
does not document constructing one from an arbitrary PID. Do not forge those
objects or fall back to all-system capture. The
[process-tap alternative and OS decision](system-audio-plan.md#compare-two-apis-without-silently-changing-the-target)
need a separately scoped proof: verified helper-only nonzero PCM, unrelated
fictional audio excluded, bounded Stop/release, then QuickTime regression and
host-seam tests. A new adapter, permission flow or feature OS floor is not
chosen or implemented by this record. **T2 remains open.**

## What the host adds (originally a development build only)

- `application_audio_host.rs`: the host, its status and the app wiring.
- `application_audio::native::shareable_applications`: one ScreenCaptureKit
  call that lists selectable applications.
- One command, `application_audio`, allowed for the main window only, and one
  event, `application-audio:changed`. The build script lists the command, and
  the app adds its permission at startup, only when the feature is enabled on
  macOS. A default build has neither the command nor the permission.
- The shared capture state in the processing status now includes this source.

## The explicit steps

The command takes one action at a time and returns the current status.

1. `list`, with `acknowledged: true`. The interface must have shown the scope
   notice first: "Audio from all windows of this application may be included."
   Without the acknowledgement nothing is asked of the OS. With it, the worker
   asks ScreenCaptureKit for shareable content once. **macOS can show its
   Screen Recording prompt at this step**, before any application has been
   chosen; the system picker the plan mentions is not used. `cancelList` stops
   waiting; a late answer is released unused. A listing that is cancelled, or
   overtaken by quitting, before the worker takes it is never put to the OS.
   Only applications a person would recognise are listed. Each is a regular
   application (its activation policy is regular, so it appears in the Dock),
   has a bundle identifier, and has at least one window at the normal level,
   on any Space. Background agents, view services and helpers are left out. A
   helper present in that same listing whose bundle identifier extends a listed application's, as
   `com.google.Chrome.helper` extends `com.google.Chrome`, is captured with
   that application and not listed. Helpers absent from ScreenCaptureKit's
   listing cannot be added by this path; the browser diagnostic above records
   one such limitation. ScreenCaptureKit's listing cannot tell
   which applications are playing audio. Meeting and playback applications
   come first, in a fixed order (Zoom, Microsoft Teams, Webex, FaceTime,
   Slack, Google Chrome, Safari, Arc, Firefox, QuickTime Player), then the
   rest by name.
2. `review`, naming one listed application. Nothing is requested of the OS. A
   later review replaces this one, and the earlier approval is worthless.
3. `start`, naming that review. Only the application under review can start.
   Before any native request the worker takes the source's cloud
   transcription from this launch's settings, refusing the start if there is
   none ([cloud transcription](cloud-transcription.md)). It then checks that
   the live session is still the one that was running when it began, accepts
   the session clock, which attaches the source to that session, and only then
   begins the native stream for that one application. The source's own stream
   to Deepgram opens only once the session's cue processing review is
   approved. A start stopped while it waited starts nothing. (Until 16
   November 2026 the worker loaded a second local recognizer here; on-device
   transcription has since been removed.)
4. `stop`, naming the review or operation. A request for another operation is
   refused as changed. The live session's own Stop also ends the source.
5. `retryCleanup`, naming the operation, after the status has shown a failed
   cleanup. Otherwise it is refused as nothing to retry.

A start needs a running live session with no other application source. If
there is none, or the build or launch has no usable cloud transcription, the start ends before
any native request and the status says why.

### A session for one application alone

`startSession`, naming the review, starts the source in a live session of its
own instead of joining one. This is the plan's first step: one application's
audio, with no microphone.

- The worker begins the live session itself, through the same startup gate as
  Start live session, but opens no microphone. The source's worker sets up
  its own cloud transcription, as above. It is
  refused, with nothing started and nothing cleared, while another live
  session, a live start or the demo runs, and while the microphone may be
  capturing: open in any way (an activity check, for example), failed with its
  cleanup still pending, or behind a controller that cannot be read. The
  status then says `sessionBusy`. A microphone that failed and has released
  its device, for example after a denied permission, does not block it. It is also refused, as `unavailable`, when
  the build has no live transcription, or there is neither a usable Deepgram
  key nor a development selection with usable settings, so it never clears the previous session
  only to end at once.
- The microphone check and the session cannot overlap in either order: the
  session checks the microphone under the runtime lock, and a standalone
  microphone check is refused while any live session runs, both before it
  starts and again once its start is reserved, before any permission request.
  Either refusal says "Stop the live session before checking the microphone."
- The status marks the session as the source's own only from when the worker
  has begun it until its source is stopped, and only while that source is
  starting or capturing. The notebook's wording also requires the processing
  snapshot to read the microphone off and the microphone's own status to read
  off, or failed with its device released, by the same rule the native side
  uses. A microphone that has just started is never called unused.
- The session's Stop stops its source, including a source that has not
  attached yet: the source's control is registered with the session when the
  session begins.
- The session ends when its attached source stops for any reason, including
  the source's own Stop, a stream failure, a failed cleanup or an abandoned
  worker. Nothing could be delivered any more. A failed or abandoned cleanup
  still reads as possibly capturing after the session has ended. A source
  stopped before it attached, for example by its own Stop during its start,
  ends the session on the next sync too. If the source never attaches
  and is not stopped, the worker ends the session when its run ends, also
  while unwinding.
- A session stopped before its source began ends Off with no problem.

Until 24 November 2026 the Cue processing panel offered this start in a
development build; the notebook's **Listen to** → **One application only**
now does, in every macOS build. Retrying a failed cleanup is still only the
development command.

For unattended lab runs, in a debug build with `native-audio-spike` only (a
release with the feature does not compile), `TALKQTE_DEV_APPLICATION_SOURCE`, read once at launch,
takes the same steps through the same host: one listing, a review of the one
application with exactly that name, and a session for it alone.
`TALKQTE_DEV_STOP_AFTER_S` later asks the host's ordinary Stop. A refusal,
including no exact match or a refused permission, ends the attempt with its
reason in the status and is not retried
([runbook](real-app-lab.md#start-and-stop-without-clicks)).

With `TALKQTE_DEV_APPLICATION_WITH_MICROPHONE=1` the same attempt instead
joins a call's other side: after finding the application it waits up to five
minutes for a live session the person starts from the microphone, then
reviews the application and attaches it to that session with the ordinary
`start`. The setting declares that application for the next microphone
session at launch, so that session's review names both sources and its cap is
counted across both; a session started without the declaration refuses the
application (`notInSession`). It never starts the microphone or approves
processing, and it is refused in a lab run, which binds a session for the
application alone. The timed Stop then stops the application only. Scripted
tests cover the wait, the attach and the refusals; no device run has used it.

## The status

The status says **Off only when nothing was started or native cleanup was
confirmed**. Everything else is one of:

| Phase           | Meaning                                                                                                             |
| --------------- | ------------------------------------------------------------------------------------------------------------------- |
| `listing`       | Waiting for the OS to list applications. Nothing is captured.                                                       |
| `reviewing`     | One application is under review. Nothing is captured.                                                               |
| `starting`      | Approved; the native start has not been confirmed.                                                                  |
| `listening`     | The OS confirmed the start and Stop has not been requested.                                                         |
| `stopping`      | Stop was requested, by this host, the live session or the worker, and native cleanup has not been confirmed.        |
| `cleanupFailed` | The OS reported that Stop or output removal failed. The application may still be captured until a retry succeeds.   |
| `abandoned`     | The worker ended without confirming cleanup. The application may still be captured; nothing in TalkQTE can stop it. |

`mayBeCapturing` is true for the last five. `stalled` becomes true when one
unbroken spell of `stopping`, counted from the first status read that saw it,
has lasted five seconds. That number is host wording policy, not a measured
release time, and nothing is forced, retried or reported Off when it passes. `canRetry` is true only in `cleanupFailed`. The status also carries the
application name, an opaque operation identifier, the listed choices, a
problem label and the scope notice. After a released operation it also carries
that run's counts: milliseconds of audio sent to the cloud stream, final
results it returned, lines accepted and refused, samples dropped because the
send queue was full, and the width of the accepted clock read. (Before 16
November 2026 the record counted the former local recognizer's chunks and
failures instead.) It carries no audio, transcript or native identifier.

The event is published by a 200 ms refresh, so `application-audio:changed`
can trail the state by up to that long. The command's own reply is current.

A failed cleanup is retried only on request, one request at a time, and a
second request needs a newly reported failure. An unanswered Stop is not a
failure the OS reported, so it offers no retry. An abandoned operation accepts
no retry and blocks any new selection until the app is restarted, because
nothing in the process can still stop that stream.

The processing status reports the source beside the microphone instead of
inside it. In a development build its snapshot has three capture fields:

- `capture`: the microphone and the source combined. It never reads Off or
  Unknown while `mayBeCapturing` is true, and a starting microphone keeps
  reading `starting` whatever the source is doing, so a reader that offers
  Stop from this field alone keeps offering it. A reader that knows only
  this field therefore never understates capture.
- `microphone`: the microphone alone.
- `source`: this host's phase, `mayBeCapturing`, `stalled`, `canRetry`, the
  application name and the problem label.

A default build has neither `microphone` nor `source`; its snapshot is
unchanged. The runtime fills both from a copy the host publishes under its own
lock, at approval and on every status read, through a lock that is never held
while another is taken. The copy can lag a release by one refresh, never a
start, and the host lock is never taken under the runtime lock.

### What the notebook shows

Each piece below appears only when a snapshot carries the development fields;
a default build renders exactly as before.

- **Cue processing panel.** It has a line of its own for the source, in the
  same wording as the table above: for example "Stopping application audio
  from Fictional player failed. It may still be captured. A retry exists only
  as a development command." For an abandoned source it says nothing in
  TalkQTE can stop it and that whether quitting does has not been checked.
  It has separate wording for a stopping, an unanswered (`stalled`)
  and an abandoned source. The line is a status region that is mounted
  whenever the snapshot reports a source, so its first sentence is announced
  as a change. The panel stays visible while the source may
  still be capturing, even after the live session has ended. It shows the
  state only and offers no retry; the host's retry is reached only through
  its command.
- **Microphone wording and controls.** Microphone wording, the panel's own
  Stop and Cancel start, and returning focus after Stop follow `microphone`. These controls appear only
  when the panel is mounted on its own, as in its tests. In the notebook,
  Stop live session and Cancel start sit in the microphone area and follow
  the live startup state, so a stuck source never affected them.
- **Microphone panel.** Outside a live session it normally says "Activity
  check only. No recording, transcription, or system audio." While the source
  may be capturing it says instead that the microphone is not recorded or
  transcribed and that audio from a selected application may still be
  captured, pointing to Cue processing.

## Quitting

On an exit request the host refuses new work and requests Stop, without
waiting. It does not hold the app open for cleanup. Whether macOS ends an
unconfirmed capture when the process exits has not been checked.

## Tests

Twenty-three tests cover the host, and one projection test covers the snapshot
fields: no `microphone` or `source` without a source, both reported beside a
combined `capture` with one, and an event when only the source changes.
Twenty run the host against the real source-worker ordering, with a
fictional clock read, a memory-only clock feed, a scripted owner and a real
`Mutex<Runtime>`. The scripted owner keeps a reported problem through a retry
and release, as the real owner does. One test checks the decisions made before
the native request, and two are table checks:

- The published copy that fills the snapshot matches the host's own status
  from approval, before any status read, through a failed Stop, its retry and
  release.
- A session for an application alone starts with no live session beforehand,
  has no microphone, and ends with the source's own Stop or with Stop live
  session; the source reads Stopping until release and the session reads
  ended.
- In such a session, a failed cleanup ends the session on the next sync while
  the source still reads as possibly capturing, and a faulted worker ends the
  session as it unwinds while the source reads abandoned.
- Stopped before its source begins, by either Stop, the session ends Off with
  no problem and no native request.
- It is refused, as `sessionBusy` and with nothing started, beside another
  live session, which is left running.
- It is refused with the microphone open (`sessionBusy`) or with no live
  transcription (`unavailable`), installing no session and leaving the previous
  one as it was.
- The source-session flag is absent before the session has begun and from
  Stop on.

- Listing is refused without the acknowledgement and the backend is never
  asked. Review is explicit, a replaced or cancelled review cannot start, and
  only the reviewed application starts.
- Stop, whether asked of the host or of the live session, reads `stopping`
  at once and Off only after release; a Stop for another operation is ignored.
- A failed Stop reads `cleanupFailed` across further polls with no automatic
  retry and no new selection. One retry is accepted, a second is refused, and
  the retry releases it.
- A Stop failure stays reported while cleanup is unconfirmed, including after
  a retry that fails again. Once a retry's release is confirmed, the run ends
  Off with no problem: the owner still carries the old failure, but it no
  longer describes anything.
- When the retried Stop fails again, that newly reported failure allows one
  more retry. When the retried Stop is never answered, no further retry is
  accepted, however long it stays unanswered.
- A listing cancelled, or overtaken by an exit request, while the worker is
  still busy is answered as cancelled and the backend is not asked again.
- Before the native request, in order: a stopped start sets up no
  transcription; a source that is not one of the listed selections is
  refused; no live session is refused; a start whose transcription cannot be
  set up is refused; and a live session replaced meanwhile is refused. (These
  were written for the former local recognizer and now run with scripted
  cloud streams.) This runs the same function
  the app uses, with a shared runtime in place of the app's.
- A Stop completion that never arrives reads `stopping`, then `stalled`, an
  hour later still not Off, with no retry offered, also after an exit request.
- A worker that faults reads `abandoned`, refuses retry and new work, and has
  closed delivery to the session.
- Stop and exit while the native start is unanswered read `stopping`. When the
  start then succeeds late it is stopped and never accepted as capture.
- A start with no live session, or a session that already has a source, ends
  Off with its reason and sends no native request.
- Stop while the run request is still waiting ends Off with no problem, loads
  nothing and leaves the live session alone. From approval on, the lock-free
  phase reads as possibly capturing before any status read.
- When no worker thread can be started, or the worker faults while listing,
  listing is refused or reads as failed, the status is Off because nothing was
  started, and the host still answers. An earlier revision locked itself up
  here, which would have stalled the runtime too.
- An unanswered listing can be cancelled and its late answer is unused; a
  refused listing says permission was denied.
- Two table checks: every native stage maps to a phase that does not
  understate capture, and the shared capture state is never Off or Unknown
  while the source may be capturing.

Mutation checks, each restored afterwards and each failing at least one test:
reading a failed cleanup as stopping, treating an unwound worker as finished,
reading a cancelled start as starting, ignoring the source in the shared
capture state, blaming the session for a start the person stopped, not marking
the phase at approval, keeping a listing request alive under the host lock,
showing a starting microphone as stopping, and putting a cancelled listing to
the OS. The host tests passed 30 consecutive runs.

The scripted owner stands in for ScreenCaptureKit's completions and is a
second, simpler copy of the owner's stage logic, not the real owner with a fake
driver. These tests establish what the host reports for a given sequence of
native answers, not that the OS gives those answers; the real owner's handling
of a late start has its own tests in the owner module.

Not exercised: a failed output removal and its retry, a failed or faulted
stream as the reported outcome, a second complete operation after the first,
exit while listing or reviewing, a fault in the worker outside its loop, and
everything in the app wiring.

Six runtime tests cover the session itself. Besides the four below, the
notebook's own Stop, through its displayed target, takes the session, stops
its source and has no microphone of its own to release; and the companion's
flag is set only while the session runs and its source has not been stopped,
while a standalone microphone check is refused during any live session. The
four: it starts with no microphone
and is refused beside another session, the demo or a stopped source; its Stop
stops a source that has not attached; it ends when its attached source stops,
while an ordinary session does not; and ending it twice, or after a
replacement, changes nothing.

Browser tests in Chromium and WebKit, with fixtures in place of the native
side, cover the source's own Stop (offered while starting or capturing, also
with the microphone off, and asking only for that operation), its absence once
Stop is under way or without the fields, the microphone panel's wording in a
session for an application alone and in an ordinary one, and the live
layout's Capture row and transcript note.

## The source's own Stop

The processing panel offers **Stop application audio** beside the source's
line while the source is starting or capturing, in the notebook and when the
panel is mounted on its own. It asks the host to stop exactly that operation
and touches no microphone. In a session for the application alone it also ends
the session, as above. Once Stop is under way, or cleanup failed or was
abandoned, it is not offered; the line says how cleanup is going.

In a session for an application alone, the microphone panel says the
application's audio is transcribed by Deepgram once cue processing is enabled
and that the microphone is not used, and Stop live session ends the session. The session strip, the cue
pause hint and the Transcript tab credit the application instead of the
microphone. The finishing line names application audio only while the source
may still be capturing. The companion, which has no processing snapshot, reads a
metadata-only flag on its cue snapshot: it shows "App audio" with where its
audio goes, such as "App audio · not transcribing yet" before approval (or
"App audio still on" with cues paused), instead of a bare "Off", and its pause hint
names application audio. The flag is absent from every other snapshot, and
from all of them in a default build.

## Not run, and the gates that stay open

The app wiring was compiled with the feature and never executed: the command,
its permission added at startup, the status event, the exit hook and the real
enumeration. A source can start only when `cloud-transcription` (switched on
by `lab-evaluator`) is enabled as well and the launch selects it. Until 16
November 2026 that role was played by `local-whisper`, which was compiled and
linted locally with this feature; CI compiles `native-audio-spike` alone,
where a start is refused for lack of live transcription. Treat all of it as unverified until a development
build is run on a device.

Against the [selected-application acceptance gates](system-audio-plan.md):

- **The plan's first step: possible in code, not run.** `startSession` runs one
  application's audio with no microphone, as the plan's first step needs. It
  has been exercised only with scripted native answers.
- **Consent and UI/UX: open.** There is no rendered flow for listing,
  reviewing or starting; only the source's line and its Stop are rendered. The acknowledgement
  is a flag the future interface sets on each request; Rust refuses to list
  without it but cannot know that the notice was shown. Truthful naming on
  macOS 14.0, keyboard selection, Cancel and Stop without losing focus, and
  denial recovery need a device and an interface. Whether a refused prompt
  answers at once, and whether granting needs a relaunch, is unknown.
- **Privacy and scope: open.** The selected marker being included, an
  unrelated marker excluded, zero delivered video buffers, nothing in
  webviews, files, temporary storage, logs or the network, and no global
  capture all need the fictional two-application experiment. The list
  includes every application ScreenCaptureKit reports, TalkQTE itself among
  them, and all of those names are sent to the main window. The filter uses
  the first display reported; an application on another display is untested.
- **Lifecycle: open on a device.** The host's reporting for late start,
  failed Stop, unanswered Stop and a faulted worker is covered above with
  scripted answers. Actual release time, denial, revocation, the selected
  application quitting, device change, and sleep and wake are not.
- **Audio contract: open.** Clock drift, real buffer sizes, callback
  allocation and the delivered channel and sample-rate layout are unmeasured.
  The engine checks line order within each capture: a line is refused only
  when it is timed before the last line accepted from the same origin
  (microphone or application). With both in one session, a line from one is
  no longer dropped because the other's later line arrived first; the
  transcript and cue requests keep arrival order, so lines from the two can
  appear slightly out of time order. This is covered by a scripted test, not
  by a device run. Microphone pickup of the application's sound is met by a
  bounded echo guard (a microphone line mostly repeating application lines
  within 4 seconds is left out and counted; see
  [cloud transcription](cloud-transcription.md)), whose
  real effect is unmeasured, so transcript quality must not be judged through
  this host yet. The refused-line count in the run's record
  counts every line of the source that was not taken, whether the engine
  refused it or the source was no longer attached.
- **Performance: open.** The source has its own cloud stream; its network,
  memory and CPU cost against the budgets is unmeasured.

Also open: handing the listed content object from the framework's queue to the
worker thread (and checking it for leaks), the two clock limits (2 ms read
width, 250 ms snapshot age) and the five-second stalled wording are all
unvalidated choices. A fault before the native start also reads `abandoned`
until restart, because the host cannot tell it from a fault after it.

Running any of this needs the owner's explicit authorization for a bounded
experiment with fictional audio, as the plan requires.
