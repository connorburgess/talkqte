# Call-starting prompt

Reviewed 21 December 2026 using scripted signals and fictional meetings.
Device behavior still needs [native checks](#not-established).

## What it does

On macOS, **Offer in the companion when a call seems to start** (**Settings → When a call starts**) is **on by default** (disabled in lab runs, and can be turned off in Settings, the menu bar, or from **Turn off offers** on the offer itself). **Start automatically when a call begins** remains **off by default**, so nothing is ever captured or sent until the person clicks **Start** or explicitly enables auto-start. TalkQTE checks local metadata every 500 ms while either setting is on or a live session is running. It checks the following signals.

- whether another process has a microphone running (using Core Audio's Process
  Object List on macOS 14.2+ to identify background call apps too, falling back
  to the default input device's "running somewhere" property on macOS 14.0–14.1
  or when unavailable),
- whether a camera device is active (CoreMediaIO's "device is running somewhere"
  metadata, catching instant meeting preview screens even while the microphone
  is muted), and
- which application is frontmost.

TalkQTE ignores its own process identifier and bundle identifiers
(`app.talkqte.*` and `com.talkqte.*`). With no live session starting or running
and no microphone check in progress, TalkQTE handles offers and automatic
starts separately. The offer needs 1.5 seconds of activity for a known
meeting application or browser, or 3 seconds for generic microphone use.

- **Offer in the companion when a call seems to start** (on by default on macOS; off in lab runs): the companion shows a compact card — Calibrated Cue mark + `"Call in Zoom"` (or `"Start listening?"` for an unknown app) with **Start**, **Not now**, **Not for Zoom**, and **Turn off offers**. A long application name wraps the title to a second line rather than being cut off, and **Not for _App_** shortens so **Turn off offers** keeps its row. Clicking **Start** starts listening and processing in one click (or opens the notebook if keys are missing). It goes away by itself after 45 seconds or when the microphone stops, and appears once per spell of microphone use. After **Not now**, or an offer left to go away, the same application is not offered again for 20 minutes, so a call in which the microphone briefly stops (a mute, a device change) is asked about once. The companion never takes focus, and a companion the person hid stays hidden.
- **Start automatically when a call begins** (off by default, disabled in lab runs): TalkQTE looks for at least 1.5 seconds of continuous microphone use by other processes. A known meeting application or browser must be using the microphone when TalkQTE decides to start. The timer can begin with a different app. For example, if a recorder has been using the microphone, a browser taking it over without an observed break can trigger an immediate start. With keys configured and the application allowed, TalkQTE can start a live session with microphone and available system audio. It shows **`Live`** in the companion so the session is visible (its title and accessible name say "Listening: the session started when the call began"; the full word did not fit the 320px bar). To end capture, use **Stop live session** in the notebook and confirm. The live bar has no general Stop button. The [end prompts](#when-the-meeting-ends) can stop and save a meeting, but detection can miss the end of a call. Camera-only preview / green-room screens (when only the camera is active and no active call mic is running yet) only ever show the floating call-starting offer card and never trigger automatic start. Since 7 December 2026 (PR #725) the offer, never an automatic start, is also all that appears when the known application is only in front while another process holds the microphone (on 7 December a Parallels VM taking the microphone with Chrome in front started an unwanted session this way), or when the holder cannot be named (macOS 14.0–14.1, or no bundle identifier). So FaceTime, and Safari calls whose audio runs in a system daemon, get the offer instead of an automatic start; there is no exception list. An automatic start reads the provider keys, which can show a macOS Keychain dialog that does not say why it appeared; suppressing it and falling back to the offer is not built.

**During a live session**, the companion can offer to stop and save even with both start settings off. See [When the meeting ends](#when-the-meeting-ends).

**Not for _App_** skips that application; **Turn off offers** turns the companion offer off.
Both, and both settings themselves, are kept in the [settings file](../PRIVACY.md)
and apply at the next launch. **Not for _App_** is kept as the application's
bundle identifier only, and only for the known meeting applications and
browsers below, which Settings names from a fixed list after a restart. The companion
offer is **on by default** on macOS (off in lab runs; saved as
`callPrompt.offerOn` since 10 December 2026, and the earlier
`callPrompt.enabled` key is ignored because builds wrote it as off by default
before 25 November), while **Start automatically** is **off by default**.

## Signals assessed

| Signal                                                                                                                                                                                                  | Needs                                                                                           | Used                                                                                                                                                                                                                 |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Active audio input processes (`kAudioHardwarePropertyProcessObjectList`, `kAudioProcessPropertyIsRunningInput`, `kAudioProcessPropertyPID`, `kAudioProcessPropertyBundleID`, Core Audio on macOS 14.2+) | No permission, no entitlement; metadata-only process list excluding TalkQTE itself.             | Yes: identifies which app holds the microphone even in the background.                                                                                                                                               |
| Default input device "running somewhere" (`kAudioDevicePropertyDeviceIsRunningSomewhere`, Core Audio)                                                                                                   | No permission, no entitlement; a property read that opens nothing.                              | Yes: fallback trigger on macOS 14.0–14.1 or when the process list is unavailable.                                                                                                                                    |
| Camera device "running somewhere" (`kCMIOHardwarePropertyDevices`, `kCMIODevicePropertyDeviceIsRunningSomewhere`, CoreMediaIO)                                                                          | No camera permission, no entitlement; metadata-only device check.                               | Yes: catches instant meeting preview screens with a known meeting app or browser even when muted.                                                                                                                    |
| Frontmost application (`NSWorkspace.frontmostApplication`: name and bundle identifier)                                                                                                                  | No permission.                                                                                  | Yes: identifies camera previews, fallback mic detection, and system-daemon apps like FaceTime or Safari.                                                                                                             |
| A known meeting application launching or coming to the front                                                                                                                                            | No permission.                                                                                  | No: opening Zoom or Teams is not a call, so on its own it would prompt too often. It only names the application when the microphone or camera is in use.                                                             |
| Which browser tab holds a call (Google Meet)                                                                                                                                                            | Window titles need Screen Recording or Accessibility; tab URLs need Automation or an extension. | Not for the offer. A browser in front is offered as "a call?", with the warning that a browser's audio may not be heard yet ([browser diagnostic](native-application-audio-host.md#selected-browser-diagnostic--14-november-2026)). |
| A calendar meeting about to start (EventKit)                                                                                                                                                            | Calendar access (`NSCalendarsFullAccessUsageDescription`, a macOS prompt).                      | No: a later, opt-in step.                                                                                                                                                                                            |

Known meeting applications, by bundle identifier: Zoom (`us.zoom.xos`),
Microsoft Teams (`com.microsoft.teams2`, `com.microsoft.teams`), FaceTime
(`com.apple.FaceTime`), Webex (`com.cisco.webexmeetingsapp`,
`Cisco-Systems.Spark`), Slack (`com.tinyspeck.slackmacgap`), Discord
(`com.hnc.Discord`), WhatsApp (`net.whatsapp.WhatsApp`), Telegram
(`ru.keepcoder.Telegram`), Signal (`org.whispersystems.signal-desktop`), Tuple
(`app.tuple.app`), Amazon Chime (`com.amazon.Amazon-Chime`), RingCentral
(`com.ringcentral.glip`), GoTo (`com.logmein.goto`), Around
(`co.around.Around`), and Loom (`com.loom.desktop`).
Browsers: Chrome (`com.google.Chrome`), Safari (`com.apple.Safari`), Arc
(`company.thebrowser.Browser`), Firefox (`org.mozilla.firefox`), Edge
(`com.microsoft.edgemac`), Brave (`com.brave.Browser`), Vivaldi
(`com.vivaldi.Vivaldi`), Opera (`com.operasoftware.Opera`), Zen
(`app.zen-browser.zen`), and Dia (`company.thebrowser.dia`). Any other
frontmost application with an active microphone gets a generic microphone offer
after 3 seconds.

No entitlement or Info.plist usage string is added for this slice.

## What is observed and where it goes

Only local metadata: whether the microphone or camera is in use and which app
is using the microphone or in front (name and bundle identifier); never audio,
video frames, window titles or screen content. During a live session the [screen reader](architecture.md#screen-text-boundary), if turned on, uses the applications seen here to look for the meeting's window. Detection stays on the Mac. The offer can include the application name,
its kind and an offer ID. Choosing **Start** uses the normal live audio
sources. It does not select the named app as the sole audio source.
The AppKit reads run inside an autorelease pool each poll. With both start settings off, the watcher skips these reads outside a live session.

## The app has to be running

TalkQTE notices a call only while it is running. Three things make that
dependable:

- The setting is saved, so once turned on it stays on at the next launch.
- **Settings → Menu bar and login → Keep running in the menu bar when the
  notebook is closed** (on by default since 10 December 2026, never in a lab
  run; saved as `keepRunningInMenuBarOn`). With it on, closing the notebook
  leaves TalkQTE in the menu bar and out of the Dock, still watching if the
  prompt is on. With it off, closing the notebook quits, except
  during a live session: then closing it hides the notebook to the menu bar
  (or, with no menu bar item, only minimizes it), so a meeting never ends
  because a window was closed (`menu_bar::on_close`).
- **Open at login** (off by default) registers TalkQTE with macOS
  (`SMAppService`) so it opens when the person logs in. The state shown is
  read back from macOS each time; macOS may ask for approval in System
  Settings → General → Login Items. If Settings cannot read these two, it says
  so and shows no boxes, and it says when **Open Login Items** fails to run.

The menu bar item shows whether a session is running and has **Open
notebook**, **Start session…**, **Stop session…** (only while one runs), the
prompt's on/off switch and **Quit TalkQTE**. In the menu bar, **Start
session…** opens the notebook. It does not start capture. **Stop session…**
opens the notebook's **End this meeting?** confirmation. On a companion
offer, **Start** can begin listening and processing immediately. If keys
are missing, it opens the notebook instead.

## Code and tests

`src-tauri/src/call_prompt.rs` holds the rules (`Watcher`) and the macOS reads
(`native`); `call_prompt_commands.rs` holds the commands and the watcher
thread. The companion can answer start and end prompts. Only the notebook
can change detection settings through the settings commands
(`tests/privacy_boundaries.rs`).
Scripted tests cover: on by default for the companion offer (and off in lab runs), nothing offered while turned off; the
1.5-second preview settle for known meeting apps and browsers vs 3-second
generic settle; background meeting app holding the microphone while another app
is frontmost; no automatic start for a known app that is only in front while
another process (a VM) or an unnamed holder has the microphone (PR #725), while
a browser helper holding it still auto-starts and **Not for _App_** blocks that; camera-preview trigger with muted microphone; self-PID and
self-bundle exclusion (`app.talkqte.*` / `com.talkqte.*`); one offer per spell;
withdrawal when signals stop, when TalkQTE listens, or when the prompt is
turned off; meeting, browser and unknown applications; all expanded provider
names; stale answers; Not for this app; Don't ask again; and the companion's
mode. Browser tests cover the companion's wording and buttons at its cue size,
the commands sent by its buttons, the absence of an app picker and the
settings. The browser fixture records the Start command without opening a
microphone.

## Not established

Whether the Core Audio Process Object List (`kAudioHardwarePropertyProcessObjectList`),
macOS 14.0–14.1 fallback (`kAudioDevicePropertyDeviceIsRunningSomewhere`), and
CoreMediaIO camera metadata (`kCMIODevicePropertyDeviceIsRunningSomewhere`) read
as expected for every meeting application and virtual camera driver on a real
device (Zoom can open the microphone in its waiting room; Teams and browsers
may keep it open between calls); false offers from dictation, voice memos or
Siri; reading the frontmost application and `NSRunningApplication` from a
background thread on a device; the companion appearing above full-screen
meeting windows; whether 1.5 s, 3 s and 45 s feel right.

## When the meeting ends

On macOS outside lab runs, either prompt can stop capture and request a
[local save](meeting-history.md#keeping-a-meeting) even with **Ask each time**
or **Don’t save**. Choose **Stop & save** to end now or **Keep recording** to
dismiss the prompt and restart the timer for missing transcript lines.
The card shows the initial delay, not a countdown. The timer runs even if
the companion is hidden. Where [meetings cannot be
saved](meeting-history.md#keeping-a-meeting), the button is **Stop** and the
card says that it stops without saving.

- **Call ended** requires a previously active known call app or browser.
  TalkQTE then looks for 12 seconds with neither camera activity nor
  microphone use by another app. The 45-second timer starts when TalkQTE raises the prompt.
  Renewed camera or other-app microphone activity clears it. A late transcript
  line leaves this timer running.
- **No final transcript lines** can appear without a detected call after
  10 minutes without a new final transcript line from either source. A line
  arriving during the next 5 minutes clears this prompt, even if the speech
  happened earlier. If transcription stalls, the timer can expire while
  people are speaking.

If the prompt remains unanswered when its timer expires, TalkQTE stops the
session and requests the save. Capture and transcription can continue until
Stop, and final results can still arrive as the session ends. The separate
[transcription limit](cloud-transcription.md) counts audio across both streams.

**Missed end** (the call is over, capture runs on). The detector watches only
whether other apps hold the microphone or camera, so it misses an end when:

- another app keeps the microphone after the call, such as a second
  note-taker, a dictation tool or a browser tab that keeps the device;
- the call application stays open and keeps its device after the call;
- the person stays on mute in an empty room with a device still held;
- the call ran in an application the detector does not know, or on a Mac
  where it is unsupported (it runs on macOS only, and not in lab runs).

**False end** (the detector says the call ended while it goes on): a device
switch, the call application releasing and taking the microphone again, a mute
in an app that releases the device, or switching from one call to another.
After **Keep recording**, the detector waits for a known call to settle
again before it can raise another **Call ended** prompt. See the
[detector](../src-tauri/src/call_prompt.rs) (`observe_speech` and its tests).
