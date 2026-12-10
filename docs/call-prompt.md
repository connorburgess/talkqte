# Call-starting prompt

24 November 2026. A first slice of "offer to start when a call starts". It
has run only against scripted signals and fixtures; nothing here was read
from a real microphone or application.

## What it does

On macOS, **Offer in the companion when a call seems to start** (**Settings → When a call starts**) is **on by default** (disabled in lab runs, and can be turned off in Settings, the menu bar, or from **Turn off offers** on the offer itself). **Start automatically when a call begins** remains **off by default**, so nothing is ever captured or sent until the person clicks **Start** or explicitly enables auto-start. While either is on, TalkQTE reads local metadata every 500 ms while it is open:

- whether another process has a microphone running (using Core Audio's Process
  Object List on macOS 14.2+ to identify background call apps too, falling back
  to the default input device's "running somewhere" property on macOS 14.0–14.1
  or when unavailable),
- whether a camera device is active (CoreMediaIO's "device is running somewhere"
  metadata, catching instant meeting preview screens even while the microphone
  is muted), and
- which application is frontmost.

TalkQTE ignores its own process identifier and bundle identifiers
(`app.talkqte.*` and `com.talkqte.*`). After 1.5 seconds when a known meeting
application or browser is identified (or 3 seconds for generic microphone-only
use), with no TalkQTE live session starting or running and no microphone check
on:

- **Offer in the companion when a call seems to start** (on by default on macOS; off in lab runs): the companion shows a compact card — Calibrated Cue mark + `"Call in Zoom"` (or `"Start listening?"` for an unknown app) with **Start**, **Not now**, **Not for Zoom**, and **Turn off offers**. A long application name wraps the title to a second line rather than being cut off, and **Not for _App_** shortens so **Turn off offers** keeps its row. Clicking **Start** starts listening and processing in one click (or opens the notebook if keys are missing). It goes away by itself after 45 seconds or when the microphone stops, and appears once per spell of microphone use. After **Not now**, or an offer left to go away, the same application is not offered again for 20 minutes, so a call in which the microphone briefly stops (a mute, a device change) is asked about once. The companion never takes focus, and a companion the person hid stays hidden.
- **Start automatically when a call begins** (off by default, disabled in lab runs): when a known meeting application or browser is itself among the processes holding the microphone for 1.5 seconds (and keys are configured, no session is running and the application is not under **Not for _App_**), TalkQTE automatically starts a live microphone session and shows **`Live`** in the companion so the session is visible (its title and accessible name say "Listening: the session started when the call began"; the full word did not fit the 320px bar). It is ended from the notebook (**Stop live session**, after a confirmation) or by the **Call ended** card below; the companion has no Stop. Camera-only preview / green-room screens (when only the camera is active and no active call mic is running yet) only ever show the floating call-starting offer card and never trigger automatic start. Since 7 December 2026 (PR #725) the offer, never an automatic start, is also all that appears when the known application is only in front while another process holds the microphone (on 7 December a Parallels VM taking the microphone with Chrome in front started an unwanted session this way), or when the holder cannot be named (macOS 14.0–14.1, or no bundle identifier). So FaceTime, and Safari calls whose audio runs in a system daemon, get the offer instead of an automatic start; there is no exception list. An automatic start reads the provider keys, which can show a macOS Keychain dialog that does not say why it appeared; suppressing it and falling back to the offer is not built.
- **Meeting-end detection during a live session** (macOS): while a live session runs, TalkQTE tracks when a known meeting application or browser was active (mic or camera). When both camera and non-TalkQTE active mic processes subsequently go inactive for a 12-second grace window (avoiding false triggers on brief mute/unmute), TalkQTE surfaces a compact **`Call ended`** prompt in the floating companion with one-click **`Stop & save`** and **`Keep recording`** actions. If the call application takes its microphone or camera back, the prompt withdraws automatically; trailing mic flushes or ambient noise while call media remain off do not withdraw it. Left unanswered without choosing **Keep recording**, TalkQTE stops and saves the session by itself after 45 seconds. See [When the meeting ends](#when-the-meeting-ends).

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
| Which browser tab holds a call (Google Meet)                                                                                                                                                            | Window titles need Screen Recording or Accessibility; tab URLs need Automation or an extension. | No. A browser in front is offered as "a call?", with the warning that a browser's audio may not be heard yet ([browser diagnostic](native-application-audio-host.md#selected-browser-diagnostic--14-november-2026)). |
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
video frames, window titles or screen content. It stays on the Mac: the
companion receives only the offer (the application's name, its kind and an
identifier), and the notebook the name and bundle identifier to preselect.
The AppKit reads run inside an autorelease pool each poll. Nothing is read
while the setting is off: the watcher thread checks the setting and returns
before any read.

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
  Settings → General → Login Items.

The menu bar item shows whether a session is running and has **Open
notebook**, **Start session…**, **Stop session…** (only while one runs), the
prompt's on/off switch and **Quit TalkQTE**. Start session… opens the
notebook's usual start, as the offer's Start does; nothing is chosen,
approved or captured from the menu bar. Stop session… opens the notebook's
**End this meeting?** question; it never ends a meeting in one click. An offer's Start brings the notebook
back from the menu bar too.

## Code and tests

`src-tauri/src/call_prompt.rs` holds the rules (`Watcher`) and the macOS reads
(`native`); `call_prompt_commands.rs` holds the commands and the watcher
thread. The companion may only answer an offer (`respond_to_call_prompt`);
the settings commands are the notebook's (`tests/privacy_boundaries.rs`).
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
Start preselecting the application in the notebook without listing, and the
setting.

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

The companion never ends a session from its bar: it has Pause cues, the notebook,
prepared notes and Hide. The **Call ended** card is the one place in the companion
that offers to end, and it can be wrong in both directions.

**Missed end** (the call is over, capture runs on). The detector watches only
whether other apps hold the microphone or camera, so it misses an end when:

- another app keeps the microphone after the call, such as a second
  note-taker, a dictation tool or a browser tab that keeps the device;
- the call application stays open and keeps its device after the call;
- the person stays on mute in an empty room with a device still held;
- the call ran in an application the detector does not know, or on a Mac
  where it is unsupported (it runs on macOS only, and not in lab runs).

A **Call ended** card from the detector stops and saves the session by itself
after **45 seconds** if left unanswered, unless **Keep recording** is clicked or
the call application takes the microphone or camera again. Trailing mic
flushes or ambient room sound do not cancel a **Call ended** card.

The backstop does not use the detector. When no transcript line has arrived
from either source for **10 minutes**, the same card appears, reading "No one
heard for a while". If no one is heard for a further **5 minutes** after it
appears, the session stops and saves by itself, and the saved meeting says so
("TalkQTE stopped and saved this meeting by itself…"). Any transcript line
withdraws a "No one heard for a while" card, so a quiet stretch without a
detected call hangup is never ended while people are still speaking. Both
cards show how many minutes remain before stopping automatically.

Why these numbers: once a known call app releases both the microphone and
camera for **12 seconds** and stays inactive for another **45 seconds**,
continuing transcription would capture an empty room or unrelated ambient
speech. By contrast, when no call app release is detected (the no-speech
backstop), a quiet stretch in a real call (a long screen share, people reading)
can pass 5 minutes, so the backstop waits 10 minutes before asking and 5 more
before saving (at most about 15 minutes of quiet per stream). The session's
hard ceiling stays: with your own transcription key, 480 minutes of audio per
session, counted across both streams; the notebook warns as it comes near, and
reaching it ends the session.

**False end** (the detector says the call ended while it goes on): a device
switch, the call application releasing and taking the microphone again, a mute
in an app that releases the device, or switching from one call to another.
The card waits 12 seconds of inactivity before it appears; a call application
taking the microphone or camera again withdraws it at once, and **Keep
recording** dismisses it cleanly. Only a detected **Call ended** card stops on
the 45-second timer; a **No one heard for a while** card is withdrawn by any
transcript line.

**Answers.** **Keep recording** is one press; it withdraws the current card,
re-arms call-end detection only once a known call settles again, and restarts
the quiet count so **No one heard for a while** returns only after another 10
quiet minutes. **Stop & save** is drawn as the primary button because, when the
card is right, it is the likely answer, but neither button takes focus when the
card appears (the companion never takes focus), so a stray Enter answers
nothing. The rules and their scripted timelines are in `call_prompt.rs`
(`observe_speech` and its tests).
