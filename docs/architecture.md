# Desktop stack decision

Status: accepted for the initial implementation, 2026-11-08.

## Decision

Use Rust for the application core, Tauri 2 for the desktop shell, and React with TypeScript and CSS for the interface. Ship macOS first. Use cloud streaming (Deepgram) for speech recognition, behind the `StreamingTranscriber` boundary, sending audio only after per-session approval; there is no on-device recognizer (removed on 16 November 2026). Keep the native capture adapter separate from transcription and presentation.

## Why this stack

| Option               | Strength for TalkQTE                                               | Main trade-off                                                                                       |
| -------------------- | ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| Rust + Tauri + React | Native core, flexible interface, a path to other desktop platforms | Native capture and overlay behavior still require platform-specific work; system webviews differ     |
| Swift + SwiftUI      | Direct access to macOS audio, permissions, and window APIs         | A second desktop UI and platform layer would be needed for Windows                                   |
| Electron + React     | Mature web-based desktop tooling and predictable bundled Chromium  | A bundled browser/runtime and a JavaScript main process; native audio integration is still necessary |
| Rust-only UI         | One primary language and close native integration                  | More UI/toolkit work for this interface and less reuse of web styling experience                     |

Tauri does not turn native audio capture into a solved problem. Its system webview avoids bundling Chromium, but actual memory, package size, responsiveness, and battery use must be measured during a live session. Transcription streams audio over the network instead of running inference on the device; its on-device cost has not been measured.

## Calendar agenda boundary

`calendar_agenda.rs` owns the separate default-off agenda, bounded projection,
refresh tickets and cancellation. `calendar_agenda_macos.rs` projects EventKit
metadata on a worker without event-note access. Main-only commands/events in
`calendar_agenda_commands.rs` keep event lists out of session and companion
snapshots. Selected calendar IDs persist as preferences; event metadata remains
in memory. Pre-call prompts retain their independent opt-in and original window.
See [scope, refresh behavior and native acceptance gaps](calendar-agenda.md).

## Optional local camera preview boundary (Settings)

`camera_check.rs`, `camera_check_macos.rs` (macOS 14+), and `camera_check_commands.rs`
own the pre-call, video-only camera preview in Settings. `camera_check_snapshot`
reads in-memory state only and never enumerates cameras or triggers macOS TCC on
mount. Explicit start/switch commands require a validated caller `requestId` nonce
and/or immutable `previewId` (`cam-<controllerId>-<generation>`), refuse start
while live capture, microphone check, or note dictation is active, and serialize
old-stream teardown before opening a new device. Preview frames are delivered via
pull-based `camera_check_frame({ previewId, afterSeq })` from a single latest-frame
slot (zero accumulating push event queue), bounded at `<= 640x480`, `<= 64 KiB`
JPEG (`<= 88 KiB` data URL), and `<= 15 fps`. No audio is captured, no files are
written, nothing is persisted, and no frame leaves the local main window. Native
lifecycle hooks (`CloseRequested`, `Destroyed`, `hide_notebook`, `ExitRequested`,
`Exit`, an [admitted live-session start](live-start-cancellation.md#dictation-and-the-camera-check)) plus a 500 ms watchdog checking main-window visibility,
a 10 s heartbeat/pull lease, and a 15-minute hard cap request camera release.
The controller retains `stopping` and blocks new preview/live admission until
teardown and serial callback drain are confirmed. An unconfirmed cleanup retains
its resources instead of reporting `off`; this does not rely solely on React unmount.
The frontend displays frames only for a preview explicitly started by the current
visible Settings instance; passive snapshots cannot resume a previous preview.
`call_prompt` tracks `own_camera_preview` separately so Settings preview never
triggers call offers, auto-start, or false call-end signals. Windows, Linux, and
lab runs report explicit `unavailable`.

## Google Meet names boundary

`meet_names.rs` owns reading another app's accessibility tree: a `Node` trait an
adapter implements, a walk bounded in elements, depth, children, characters, bytes
and time that stops when cancelled, and a probe that finds a window's web page by
role and reads only its address; a reading then starts at that page, not the
window. `meet_names_macos.rs` is the only adapter (`AXUIElement`, read-only); other
platforms report unavailable. Before its first request the adapter asks for a
quarter-second limit on every accessibility request the process makes, on the
system-wide element as `AXUIElement.h` describes, and reads nothing if that is
refused; nothing else in the app makes such requests. The limit's effect has not
been measured. The walk looks at its time limit and its cancel flag only between
elements, so a Chrome that has stopped answering can hold a reading, and the worker
it runs on, past a live start's cancel for as long as one request takes. The
session does not wait for it. Requests that fail or time out are counted and
reported, and a reading with any is not called complete. Every guess about Google Meet's own layout is in
`meet_names/assumed.rs`. `meet_names/check.rs` runs the one-press check in Settings
and returns counts and role identifiers, never window text;
`meet_names/intervals.rs` turns successive readings into the speaking intervals
`speaker_name_suggestions/call_app.rs` takes. Three main-only commands in
`meet_names_commands.rs` run it: none works in a lab run or while a live session is
starting, running or finishing, a live start cancels a running check, as do the
notebook closing or hiding and the app quitting (`stop_local_checks`), and only its
own command asks macOS for the Accessibility permission. Nothing reads a call
during a session. See
[what is built and what is assumed](speaker-names-and-shared-screen-context.md#what-is-built-and-what-is-assumed).

## Explicit question boundary

`meeting_qa.rs` owns frozen whole-transcript tickets, bounded conversational Q&A, request budgets and validated source IDs. Each Send uses a single-use ticket. Navigation closes the conversation with a separate ticket that survives scope refreshes and expires when the conversation is cleared, closed or replaced. The engine owns the current-session record and withdraws pending work on Stop, revocation or session replacement. Stop preserves accepted exchanges for explicit follow-ups. A separately managed saved-Ask record retains its cumulative ledger for the app process lifetime, independently of navigation and engine replacement. `meeting_qa_commands.rs` checks saved ID/revision and exact transcript content under the history mutation lock before begin/acceptance, nesting only store → saved record; it never holds these locks across key access, network or an async wait. Current results/auth effects are accepted under the engine lock; saved results/auth effects require the still-current saved snapshot. Provider-compatible serialized envelopes are bounded before credential access. The companion can only open/focus the notebook transcript/Ask panel, never prepare/send/read Ask. React supplies only a selected saved ID/revision, never transcript text, request destination or conversational evidence. See [live questions](live-questions.md) for explicit Send, omissions, retention and remaining acceptance.

`meeting_qa/selected.rs` holds the separate scope for [questions about selected lines](live-questions.md#only-the-lines-you-select). React supplies a required source and line IDs, never words. The engine takes live lines in the page’s time order and withdraws an accepted question when a new line removes or splits its selection. Providers see only `selected-line-1`, `selected-line-2` and so on, which Rust maps back. It shares the budget, worker and answer checks, but has its own ticket and keeps no conversation. Only the notebook window may call its two commands. `SelectedLinesAsk.tsx` shows the lines Rust returned, uses a ticket once, and compares the next review with them line for line before allowing another Send.

`meeting_qa/marks.rs` holds a third scope, for [a follow-up drafted from marks](live-questions.md#a-follow-up-drafted-from-marks-the-rust-commands) in a saved meeting. React would supply the meeting’s ID and revision and the IDs of marked lines; Rust builds the windows around them, keeps them in a plan slot of their own, and rebuilds and compares them at Send. A mark does not raise a meeting’s revision, so the store has a separate withdrawal slot that a changed mark sets, and the commands refuse while a live session continues that meeting or has ended without its lines saved to it (`call_state`: `Runtime::live_session_open` and `live_session_starting` with `kept_to_resume`). That question locks the session, so it is always asked before the store and the saved record are locked and never inside them: a stopping call takes the session and then the store. It shares the saved ledger, the worker and the transport, has its own reply checker, and returns the draft without keeping it. Its two commands are registered and no window may call them: the drafts [failed their test](live-questions.md#the-deciding-test), so it is not offered.

Provider authentication status additionally requires an opaque credential receipt
from the original read. `provider_keys` serializes app-managed store mutations,
credential reads and memo updates under its credential/memo mutex; network work
runs after releasing it. Each provider has an independent revision and each store
instance an independent owner identity. Late refusal/success cannot alter a newer
credential's status. Cue adapters and speech streams retain their own acquisition
receipt; Ask applies it only after source acceptance, and meeting notes preserve
their existing cancellation gate. Receipts contain no key material, are never
serialized, and add no credential cache. See [provider keys](provider-keys.md).

## Screen text boundary

On macOS, and only if the person turned it on in Settings (`screenReading`) and macOS grants Screen Recording, TalkQTE reads the text in the meeting's window while a live session runs. The reader keeps text with the meeting and never a picture. A place for [pictures](#pictures-of-shared-screens) exists, and nothing in the app fills it yet. Windows and Linux builds report `supported: false` and have no reader, so Settings leaves the setting out there, and in a lab run; on a Mac where the status could not be read, it says so instead. Nothing about it has been checked in a real call yet: tests use made-up windows and pictures.

| Part                             | Holds                                                                                                                                                            |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `screen_reader_commands.rs`      | The setting, five commands for the notebook window only, and the one request for access. All are refused in a lab run                                            |
| `screen_reader.rs`               | The rules, the reader's thread and its link to the session. `Screen` is the narrow trait between them and the system, so tests supply windows, pictures and text |
| `screen_reader/window.rs`        | Which window is the meeting's                                                                                                                                    |
| `screen_reader/page.rs`          | Which of a browser window's text belongs to the page                                                                                                             |
| `screen_reader_macos.rs`         | ScreenCaptureKit for the list of windows and a still picture of one, Vision for its text. No network, no file                                                    |
| `screen_text.rs` and its modules | How pieces with positions become lines, when a screen is read, the bounds, and the queue                                                                         |

**Access.** Only `allow_screen_reading`, the person's **Allow**, calls `CGRequestScreenCaptureAccess`. Before every list of windows the reader asks `CGPreflightScreenCaptureAccess`, which shows no dialog, and ends if access is gone. Neither says whether macOS showed a dialog, and one report has macOS 27.3 beta 2 show none, so while access is missing Settings says what to do and offers **Open System Settings** (`open_screen_reading_settings`). **Allow** never opens that page itself: it could cover macOS's dialog. A grant that macOS already holds turns nothing on. The windows are not listed until an application that is read was seen in the call. macOS can still ask by itself: recent versions ask from time to time whether an app may go on recording the screen, and that may come up during a call. If a live session starts in the moment between **Allow** and macOS's dialog, or while the dialog is open, it runs with the dialog on screen.

**The window, or none.** The candidates belong to the applications that the call watcher saw using the microphone in this session (`call_prompt::Watcher::live_call`). A browser window counts only while its title names a Google Meet call, and a Zoom window only while its whole title is "Zoom Meeting" or "Zoom Webinar" (or "Zoom Meeting 40-Minutes"), or what Zoom calls them in one of its other languages. Those names are from the text files of Zoom 7.2.5 (90525) for macOS; a title with more in it can be a chat or a planned meeting and is not read. The browsers are Chrome, Edge, Brave, Firefox and Safari. Nothing else is read: in Teams a chat in its own window has the same form of title as a meeting, and for the other apps no title that marks a call is known. Browsers that can keep tabs, the address or chats at the side (Arc, Zen, Dia, Vivaldi, Opera) are left out. A display, the desktop, TalkQTE's own windows, minimised windows and small ones are never read. With no candidate, or more than one, nothing is read. The titles are known from ordinary use and Zoom's text files, not from a check against a call.

**A tab can change under it.** `take` lists the windows right before and right after each sample and each full picture. If the window, its owner, title, size or visibility differs, or can't be read, the picture is dropped unread. A full picture must also look like the samples before it, which catches a tab shown only between the two lists if it looks different. What is left: a browser that shows another page before its title changes, a page that looks the same at 64 by 36 grey points, and anything the meeting's own window shows, such as a chat panel or a notice drawn inside it.

**The page, not the browser.** A picture of a browser window also shows other tabs' titles, the address and bookmarks. After recognition, on the reader's thread, `page::text` looks for an address on meet.google.com where that browser keeps its address, by its height in points. Without one, as in full screen without a bar or with the bar at the side, nothing is kept, and that is no failure. With one, all text down to a strip below it goes: 56 points for bookmarks, 100 in Safari for favourites and tabs. That can cost the top line of a slide. The heights are from how these browsers usually look and were not measured; where they are wrong, nothing is kept, or a line of a taller bar is.

**Known gap: what stands beside the page is kept.** Neither the text nor the picture tells these reliably from the page's own columns, so there is no rule for them:

- a list of tabs at the side in Chrome, Edge, Brave or Firefox. It is often caught, because the address then stands higher than expected, but not if the browser still shows a title bar;
- a side panel or sidebar with bookmarks, history, a reading list, chats or an assistant, also in Safari;
- a second page beside the call in the same window (split view).

With any of these open during a Google Meet call, private text from them can be kept with the meeting and sent with a question.

**When.** A small grey sample every five seconds. Two that agree mean a settled screen, and one full picture is read, within the [limits](meeting-history.md#text-from-a-shared-screen). Neither **Mark** nor Ask causes a read.

**On its own.** One thread, `talkqte-screen-reader`, takes samples and recognises text. It never takes the session lock, and no audio code knows its own small lock. The app's 200 ms tick (`Runtime::tend_screen_reader`) gives it the session's clock and applications, and takes text from a queue of two; a reading that finds the queue full is dropped. Stop, **Turn off**, quitting and deletion only set a flag: nobody waits for a slow capture or recognition, and what it gives later is dropped. A new session's reader waits until an earlier one is done. Three failures in a row end reading for that session. A resumed meeting's new part starts its own reader.

**Removed stays removed.** `screen_text::Removed` remembers the lines of each screen the person removes, as hashes, in memory and for the running session. A reading is refused if more than half of its text is in them, so a clock or a changed name does not bring it back. It can come back if more than half of the window's text is new, or in a later session.

**What is said.** Both windows get a state (`screenReading`) such as `reading` or `unsure`. No title, application name, text or picture is in a state, an error or a log. The text goes to [Ask](live-questions.md#text-from-a-shared-screen) and the [saved meeting](meeting-history.md#text-from-a-shared-screen) only. Three further commands list and remove screens, for the notebook window only, and no command adds one.

### Pictures of shared screens

**Nothing in the app takes one.** A kept screen can have a picture, and everything after taking it is built: the files, their limits, and what a save, a crash, a removal and a deletion do with them. `screen_pictures::keep` is the one way in. Only tests call it; the text reader does not.

| Part                                 | Holds                                                                                      |
| ------------------------------------ | ------------------------------------------------------------------------------------------ |
| `screen_pictures.rs`                 | What a picture is (`Jpeg` can hold nothing else), the limits, and `keep`                   |
| `engine/screens.rs`                  | Whether the running session takes it: spacing, the hour, the last screen, what was removed |
| `meeting_history/screen_pictures.rs` | The files: waiting, joining a saved meeting, removal, and which are orphans at launch      |

- **Order.** A picture is written before anything names it, and joins its meeting after the meeting's file names it. It is removed before its entry. So a crash leaves a file that a launch can place or prove to be an orphan, or an entry whose picture is gone, which the page can say and remove.
- **Orphans.** A launch deletes a waiting file only if no recovery copy and no meeting names it, all of them could be read, none is still being written, and no other running copy of the app has the folder's lock. Otherwise all of them stay for a later launch. A temporary file that an ended process left doesn't block this: beside a meeting's file it is deleted, and elsewhere it keeps only the pictures it names. Discarding or deleting a meeting follows the same rule for its waiting pictures. A meeting's file or recovery copy that is damaged for good does block the launch clean-up.
- **Access.** `kept_screen_picture` gives the notebook window one picture as bytes, and `save_kept_screen_picture` saves one where the person chooses. Both take two IDs and no path. Links are not followed, and a file that is no JPEG within the limits is not read out.
- **Where it can't go.** A picture's bytes leave the store through those two commands only. Requests, exports, prior context, logs, the live state and the companion have no field for them.

## Meetings for AI apps boundary

`talkqte mcp` is a second program in the same executable. `run` in `lib.rs` asks `meetings_for_ai_apps::asked` first, before a Tauri builder, a window, a state or a plugin exists; only the exact first argument `mcp` selects it, and without it the app starts as before. The mode then serves the Model Context Protocol over standard input and output until input closes. It is off until the person turns it on, in the notebook's Settings; the companion cannot. [What it reads, its limits and what it does not protect](meetings-for-ai-apps.md).

| Part                               | Holds                                                                                                                                                                                                                                               |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `meetings_for_ai_apps.rs`          | The argument, the data folder found without Tauri, and the loop over lines. A panic is caught and its message goes nowhere                                                                                                                          |
| `meetings_for_ai_apps/protocol.rs` | JSON-RPC and the protocol's two generations, hand-written: a bounded line, the handshake or per-request versions, tools only, the error for everything else                                                                                         |
| `meetings_for_ai_apps/tools.rs`    | Three read-only tools and the fixed bounds of each answer. The one place that decides which fields of a meeting leave                                                                                                                               |
| `meeting_history/shared.rs`        | `SharedReader`: the meetings folder opened from another process, read-only, giving shared meetings and nothing else. Also the store's setter for a meeting's flag                                                                                   |
| `meetings_for_ai_apps_commands.rs` | The commands for the switch in Settings. The setter for one meeting is with the other saved-meeting commands. All three are allowed for the notebook window alone; the status also gives the running executable's path for the entry Settings shows |

- **No write, by construction.** The mode never calls `Store::open`, whose launch work finishes interrupted saves and deletions. `SharedReader` holds a store without that work and exposes two methods, both reads. It takes no lock file and makes no folder. A test compares the data folder byte for byte around every kind of request, and another starts the real executable and checks the same.
- **No network, key, capture or update.** Nothing in the three modules reaches `provider_keys`, a transport, a capture adapter or the updater, and Tauri is never started. This is by what the code calls, not by a sandbox: nothing confines the process.
- **Read again at every call.** `settings.json` and each meeting's `meeting.json` are read for each tool call; nothing is cached between calls. The meeting's own file decides whether it is shared. The copy of that flag in `index.json` is for the notebook's list and is never read for access, because an older build rewrites that list without it.
- **The same reading path.** One meeting is opened through `Store::open_meeting`, as the export and the saved meeting's Ask open it. Lines come from `meeting_qa::saved_lines` and labels from `Content::line_label`, which the Markdown export now also uses.
- **Two processes, one folder.** The app replaces a file by renaming a finished copy over it, so the reader sees the old file or the new one. The reader's in-process lock means nothing to the app. Between the app's two renames for one change (the meeting, then the list) the reader can see the new meeting file with the old list. The list tells it only which meetings exist and their order, so the answer is the meeting as it now is. Not checked on Windows outside CI.
- **The setting follows the file.** The other process reads the file, so `set_meetings_for_ai_apps` undoes and reports a choice that could not be written, where other settings stay in effect until quit.

## Boundaries

### Current prototype

`src-tauri/src/engine.rs` owns the session clock, applies limited phrase rules to the lines a live session supplies, and owns the question lifecycle and in-memory notebook. With no session it is idle: nothing is scripted and nothing plays. The engine can still replay scripted lines on its clock, which only its own tests use; their fictional scenario is the fixture `src-tauri/src/engine/fictional_scenario.json`, compiled into test builds only. The in-app demo that played that script was removed on 14 November 2026. A native timer and commands synchronize elapsed time under a mutex. Native visibility updates do not call blocking window getters while holding that mutex.

The main webview receives session snapshots. The floating webview receives only the current question and display state, and has a smaller Tauri command capability. Revisions keep late snapshots from replacing newer UI state. React sends note edits through an ordered command queue; export preparation waits for those edits.

`src-tauri/src/companion.rs` owns the floating window's compact, question, and context states, including the native-validated read-only prepared-notes peek (`set_companion_notes_peek`) and live transcript peek (`set_companion_transcript_peek`, the last `TRANSCRIPT_PEEK_LINES` lines only while open; otherwise a line count). While peek is closed, `CueSnapshot` emits only `hasPreparedNotes` (never note, focus, or prior-note text); while explicitly open during an active live session, Rust expands the window to question height (`320×232` standard / `320×276` large) and projects only local working notes, Focus lines, and eligible non-withheld selected prior notes (preserving provider, date, revision, and unconfirmed status), never granting or widening provider processing. While Live transcript is open, `set_companion_transcript_height` allows adjusting its window height between `232` and `520` logical pixels (clamped to the active monitor's work area and remembered in `WindowState`). When the running session keeps a live list, `CueSnapshot` carries `listOn`, a count of new items (only while the list runs), `listState` (`on`, `off`, `paused` or `stopped`) and, when stopped, the notebook's fixed stop sentence; these fields carry no list or transcript text. `set_companion_list_peek` opens a read-only peek that carries the list's items only while it is open. Peek closes and restores compact height automatically on close, arrival of a new cue, hide, Stop, clearing all prepared content, or session replacement. It defaults to the bottom-right of the active display's work area (following the frontmost application window or pointer, falling back to the notebook display and primary display), with optional top-center, top-left, and top-right presets. Rust-owned appearance settings travel with both snapshots. Native window queries run on the main thread after releasing the engine lock. Placement is checked on notebook moves and once per second so display and Dock changes can be handled without querying window state in the engine's critical section. Only changed layouts are applied. A companion the person has moved is described in the next paragraph. The window is configured not to take focus; keyboard question controls remain in the notebook. Full-screen apps, Spaces, native assistive access, and screen sharing still require separate verification. A separate Rust-owned [call-start watcher](call-prompt.md) uses local activity metadata to offer a session; automatic start requires its own opt-in. These signals do not verify that a meeting is taking place.

The whole companion is its own drag handle. The page (`src/lib/companionDrag.ts`) decides what a press may pick up: anything that is not a control and does not scroll. A press on the bar or a peek's heading picks it up at once. One on the cue card, or on a card that asks something ("Call ended", a call or calendar offer, the end of a session), does so once it has travelled 4 px with the button down, so a tap there moves nothing and the next press on a button of the card counts; Hold's target reaches over the lower half of the cue's words, and a press there that stays holds. On a touch screen (a coarse pointer, or one that cannot hover) the bar's status area follows the same 4 px rule and carries no `data-tauri-drag-region`: a tap there shows the bar's status in words, in the page alone (no command, no change to the window). With a mouse the status area keeps `data-tauri-drag-region`, is picked up at once and takes no click; the words are then shown only from the keyboard, by the "Status in words" control. The page then calls `drag_companion`, which marks the companion as held before it asks the system to move the window. While it is held, `refresh` changes nothing about the window and the page keeps the card it had, so a cue that arrives or goes cannot resize it under the pointer. The native side watches the mouse button (`NSEvent.pressedMouseButtons` on macOS, `GetAsyncKeyState` on Windows, a pause in the movement elsewhere) because the system usually keeps the mouse-up of a window drag from the page. On the drop it keeps the bar's top-left corner and its display (`companionDragged` and `companionDraggedDisplay` in the settings file), sends `companion:put-down`, and checks placement again. The bar's middle decides which edge is kept: the bottom one in the lower half of the work area, the top one otherwise. A card that is open and wholly in view when it is dropped stays exactly there, and the edge changes when it closes, when nothing on screen has to move. The place is always applied through the current work area, so it cannot be lost; if its display is gone, the active display is used until it returns. A move the app did not ask for, such as a window manager's, is kept the same way, except when the system moves the window off a display that was unplugged.

Glance view initially hides the evidence excerpt. The ID-validated `inspect_cue` command updates shared disclosure state and marks the current question held in Rust. Playback and transcript updates continue, but expiry cannot remove a held question and later suggestions do not replace it. Collapsing context retains the hold. The original deadline still supplies an earlier-question label; it is not semantic resolution. Dismiss remains available in the UI whenever that same question exists. Stopping the session clears it, held or not. Untouched questions retain the existing expiry/cooldown policy. Skipped questions are never replayed from a backlog. See [design and evidence](glance-mode.md).

On macOS, `src-tauri/src/companion_macos.rs` selects a native titled frame with full-size content before the window is created. AppKit supplies its rounded outer corners while the webview remains opaque. Setup hides the title and standard window buttons before the companion first appears, using public AppKit APIs on the main thread. Setup and `show` also configure AppKit to float the companion at `NSModalPanelWindowLevel` (above normal, full-screen, and floating/PiP windows while below the Dock, menu bar, status level, and macOS screenshot thumbnail UI) without hiding on deactivation, show it on every Space and over other apps' full-screen windows (`canJoinAllSpaces`, `fullScreenAuxiliary`), keep it out of the Command-Grave Accent window cycle, and order it front with `orderFrontRegardless` (skipping re-ordering when macOS's `com.apple.screencaptureui` is active) without stealing focus; it still appears in Mission Control. It is an ordinary window that cannot take focus (Tauri's `focusable: false`), not an AppKit non-activating panel: showing it is meant not to take focus, though a click on it may still activate TalkQTE, and whether it does is not yet checked. Each move or resize of the companion is a single AppKit frame change (`setFrame:display:`), so no part-moved, part-resized frame exists in between; if the primary display cannot be read, it falls back to Tauri's move, resize and move. This keeps platform window details out of the lifecycle and rendering code; other platforms retain the borderless configuration. Compact and expanded native windows have been visually checked on macOS; presence on every Space and over full-screen apps, cross-app keyboard focus and the single frame change are not yet checked on hardware. The [native validation record](native-validation.md) separates observed notebook behavior, geometry tests, and pending companion checks.

`src-tauri/src/settings.rs` owns the preferences file, `settings.json`, in the app's Application Support directory. It holds preferences only, uses format version 1, is replaced atomically and is readable by the owner only. It is read once in setup and applied, whole, before the first snapshot; development launch settings apply over it and are never written to it, and a lab run neither reads nor writes it. A file, or one value in it, that could not be read takes the defaults (a `calendarSelectedIds` of the wrong type alone selects no calendar); `Status::unread` says so for that launch, and the first write keeps the old file beside the new one as `settings-unreadable-1.json` (then `-2`) or is not made. **Reset settings** deletes those copies too. Saved preference commands record their own changes after they take effect (`settings_commands.rs`); the companion can change only what it could already change (hiding itself). Provider keys stay in the Keychain on macOS. Preferences are separate from saved meeting content and the opt-in integration archive; those stores have their own persistence and deletion boundaries ([privacy](../PRIVACY.md)). Dock visibility is session-local: launch ignores the legacy `floatingWindow` value, and each new or resumed live session enables the dock and starts with cues unpaused. Hide and Pause remain effective within the current session; these display defaults do not restore processing grants or change provider selection. The fully idle visibility policy is unchanged.

On macOS, `src-tauri/src/menu_bar.rs` owns the menu bar item (a Tauri status item with a template image drawn from the mark) and what closing the notebook does: it quits only when the person has turned Keep running in the menu bar off (it is on by default, and never applies in a lab run); otherwise it hides the notebook and leaves the Dock (accessory activation policy) until the notebook is opened again. The menu's model (`items`) is pure and tested; its choices only open the notebook, emit the notebook's ordinary start, stop a running session, toggle the call-starting setting or quit. `src-tauri/src/login_item.rs` registers the app through `SMAppService.mainAppService` behind a small backend trait, with a fake for tests and none in a lab run; the state shown is always read back from the system.

The current session’s `export_preview` command rejects running and paused live sessions and clears any pending preview. Once export is available, Rust stores a Markdown snapshot for review. The subsequent native save dialog writes that exact snapshot, not a new version assembled after the user reviews it. The frontend cannot supply an arbitrary filesystem destination to the export command.

Local recovery runs independently of export. With history available, the writer in `src-tauri/src/meeting_history_commands.rs` checks every 15 seconds during a live session. New speech, marks, an increased Ask count, edits to notes or Focus, speaker changes and echo decisions can trigger a write to an unencrypted `meetings/recovery.json`, including under **Ask each time**. The snapshot includes the transcript with its marks, speaker labels, notes and Focus lines. When a session resumes, an untouched empty Focus inherits the earlier topics. An explicit clear during the continuation overrides that fallback. **Don’t save** skips periodic writes. After a disk write fails, the next eligible check takes a fresh snapshot even if the listener made no further edits. Stop prevents another periodic attempt. Changes since the last successful checkpoint can be lost.

By default, Stop saves a non-empty meeting locally. For new sessions ending without a save request, **Ask each time** offers a choice and **Don’t save** adds no meeting. See [explicit and automatic save requests and resumed meetings](meeting-history.md#keeping-a-meeting). Saved records use versioned JSON files under `meetings/`. Exporting a saved meeting from **Meetings** also uses a reviewed Markdown snapshot. Lab launches skip meeting history. The engine holds the running session's marks (`engine/marks.rs`); after a save only the store changes them, without raising the meeting's revision. [Pairs](loose-ends.md#pair-two-entries) live in the list, `index.json`, as pointers and fingerprints (`meeting_history/series_changes.rs`). `HistorySource` also exposes saved meetings' kept meeting notes and user notes (never transcripts) through the `context.rs` `NoteSource` contract (`Provider::History`).

The browser preview uses `src/lib/preview.ts`, a development-only simulation. A second development-only page, `phone-cue.html` with `src/phone-cue`, shows the cue card with one invented cue at phone size ([mobile plan](mobile.md#the-phone-cue-test-page)). It imports the card and the styles and no bridge, preview or session code, it is not a build input, and `npm run build` fails if the built app contains it. Its UI tests complement the Rust engine tests; they do not test Rust IPC, native dialogs, or native windows. Ordinary macOS builds capture the microphone and, on 14.2 and later, the sound of every other app through a [global tap](system-audio-plan.md). They also contain the [selected-application audio host](native-application-audio-host.md), which only development launch settings reach. Source implementation and fictional tests do not establish real two-sided capture, browser-helper coverage, timing or device release; those remain [native acceptance checks](#next-native-spike-and-acceptance-criteria). The note-file and Granola adapters are described below.

The engine exposes one transcript input boundary for transcription feeds: `Engine::ingest(session, segment)`. A worker records `Engine::session()` when it starts and attaches that value to each segment. Ending a session or starting another issues a new session, so late work for an earlier session is rejected. Input is accepted only while the session is running, at or before the current elapsed time, in order, with a unique short ID, a speaker label up to 80 characters, and 1–1,000 characters of text. Rejected input leaves state unchanged. Times are on the engine's session clock, which advances on native ticks and stops while paused. A worker must convert audio timestamps to that clock, or its segments will be rejected as coming from the future. IDs must be unique within the session. Accepted segments go through the engine's cue, answer, and stale-cue rules. The in-memory transcript keeps the latest 50,000 segments; duplicate IDs are detected only within those. Export is refused while a live session runs. After it ends, the reviewed Markdown can include transcript lines and shown cues when the person chooses to keep that meeting, alongside their notes ([saved meetings](meeting-history.md)). `src-tauri/src/transcription.rs` defines the 16 kHz mono audio chunk shared by capture paths and exposes the cloud modules. `transcription/cloud.rs` supplies `CloudFeed` and the `StreamingTranscriber` contract. The feed binds one engine session and capture-clock mapping, discards audio before processing approval, and passes only validated final results to its sink; microphone and application-audio sinks retain their session/source guards. A full stream queue drops audio rather than blocking capture. Revocation retires the stream, and reconnect attempts remain under the same approval and launch budget, with no replay of lost audio or fallback recognizer. `Engine::live()` creates a session with no scripted lines. The former `Transcriber` worker, `LocalWhisper`, `local-whisper` feature and model-file setup were removed on 16 November 2026; the [local transcription check](local-transcription.md) preserves their historical design and measurements, not current setup. See [current cloud behavior and limits](cloud-transcription.md).

`src-tauri/src/audio_tap.rs` is the bridge between microphone capture and the transcription worker. Its callback side downmixes interleaved samples to mono and pushes them into a fixed four-second lock-free ring (`rtrb`) without allocating, locking, or blocking; when the ring is full, samples are dropped and counted. A chunker on another thread drains the ring, resamples to 16 kHz (averaging when downsampling, which gives only minimal anti-aliasing, and linear interpolation when upsampling), and cuts chunks timed on the session clock: fixed-length by default, or, with `cut_at_pauses`, at the first pause after a minimum length and never longer than the set length. Live sessions use fixed 100 ms chunks for the cloud stream. With `cut_at_pauses`, a full-length chunk of near-total silence is skipped and counted; later chunk times are unchanged. Dropped audio leaves a gap so later chunks keep their times, a frame split across callbacks is kept, and stopping returns every remaining chunk once capture has stopped. Chunk times come from counting samples, so device clock drift and pausing the session can still move them off the engine's clock. Tests cover 8–48 kHz input, downmixing, split frames, overruns and the gap they leave, clipping, the remaining chunks on stop, and chunk timing over ten minutes at 48 kHz. An earlier check with the former on-device recognizer fed the fictional meeting at 16 and 48 kHz through the tap and raised the expected question, with no overruns. The live session connects the microphone to the tap.

`src-tauri/src/context.rs` defines the source-aware contract for prior notes a user selects from a note-taker or a file. It covers validated items with provider, date, excerpt, and revision; separate import, live-input, and writeback capabilities; and connection status. Fetching, with bounded retries and cancellation, runs outside the in-memory store, so no lock is held during network work. The store accepts only selected notes, deduplicates by revision, and deletes copies only on an explicit removal, which is separate from disconnecting. Imported notes are kept apart from live meeting evidence. The first adapter is `src-tauri/src/notes_file.rs`: the native dialog reads up to 20 explicitly chosen JSON, Markdown or plain-text files (1 MB each, 4 MB aggregate, 200 listed notes), with per-file outcomes before selection. File references may keep an explicitly unknown source date; an optional entered date never replaces a known source date, and import time is never substituted. Granola and saved-meeting dates remain required. Only the first 2,000 characters are imported, with original character counts disclosed when shortened; neither this metadata nor the discarded tail widens provider input ([file rules](note-file-formats.md)). The items are listed for selection, and only the ticked notes are merged into the store held in the runtime; `context:changed` carries the items to the main window, which can remove them singly or all at once. The file adapter has no authentication or network access; the ordinary phrase-rule engine uses selected items for the title-word context reminder. Production own-key and separate development evaluator paths may use exact selected notes only after their own processing review and grant; importing notes grants no processing permission ([selected-context scope](selected-context-lab-opt-in.md)). See [integration readiness](product-readiness.md#integration-readiness).

The optional [Claude cue lab](claude-cue-lab.md) is a separate Node development script, not an application inference worker. It sends one bundled fictional case through the official subscription-authenticated CLI, checks the returned decision and source IDs, and prints a report. It cannot mutate Rust cue state, receive captured audio, or supply live app prompts. That single-case script is distinct from the development app connections described below: those use Rust-owned workers, validated source/version boundaries, resource budgets, cancellation and explicit session processing approval.

### Microphone activity on macOS

`src-tauri/src/microphone.rs` owns a separate, default-off microphone monitor. Only the main window can invoke `start_microphone` and read-only `default_input_device_name` (used in Settings to display the current default input device name without opening a stream or triggering a macOS permission prompt); the main and companion windows can invoke `microphone_snapshot` and `stop_microphone`. Both windows use `stop_microphone` only for a standalone check. It leaves live startup and live sessions alone. See [Stop ownership](scoped-capture-stop.md). The `microphone:changed` event contains only a revision, status (`off`, `starting`, `listening`, `stopping`, or `error`), a `canStart` flag, coarse activity (`quiet` or `active`), an optional public error message, and the opened input's display name (`deviceName`, or null). `canStart` is true only when monitoring is off or a failed stream has finished cleanup; cleanup completion emits a newer revision so the UI can enable retry. Consumers must ignore older revisions. No samples, device identifiers, or precise levels are sent to webviews. The adapter caches the same opened device's name after explicit start and permission; the controller strips control/direction-override characters and bounds it to 120 characters. It is local display metadata, never persisted, logged, exported or supplied to the transcript/cue evaluator. Name lookup failure does not stop capture. Starting/listening snapshots retain the label, Stop retains it as releasing until teardown, and Off/error clears it. A cancelled late start cannot publish its label. See the [input visibility checkpoint](microphone-input.md).

The native adapter checks AVFoundation microphone authorization and requests permission only after the explicit start command. Once authorized, a worker creates a CPAL input stream for the current default microphone in its native format. Status remains `starting` until samples arrive. Cancelling a pending start invalidates its generation, so a late permission result cannot restart monitoring. Microphone commands await controller work on blocking workers; native window/timer reads skip busy state instead of waiting behind device startup. App exit schedules cleanup without blocking the event loop. Once stop is accepted, `stopping` remains visible until teardown completes, then an event reports `off`. New starts are rejected during teardown, including cleanup after an error; errors require an explicit retry. There is no automatic device switching or automatic restart.

The audio callback inspects at most 4,096 samples per buffer and writes only atomic activity, buffer-count, and failure summaries. It does not allocate an audio buffer, lock application state, emit events, log, write files, or retain samples. A native poll reads those summaries every 200 ms, holds the activity indicator briefly to avoid flicker, and requests capture cleanup on a stream error or after three seconds without callbacks. Native stream destruction runs on a blocking worker after publishing the error, so a slow device cannot hold up the demo timer or companion updates. This level threshold detects signal activity, not speech, speakers, or meeting participation.

Microphone monitoring is independent of a session. It does not capture system output, other apps' audio, or both sides of a call. It does not transcribe, record, retain audio, use a model, or send audio over the network. The browser preview does not request microphone permission. Synthetic tests cover signal, lifecycle, and deliberately blocked stream teardown behavior without opening a real device; permission prompts, device changes, and real-device operation still need opt-in native verification.

The notebook exposes explicit Start microphone and Stop microphone controls separately from a live session. The compact companion remains available during microphone starting, activity, stopping, and errors even when no session is running. Hide only hides the window; it does not stop monitoring. The microphone check raises no cues; a live session (below) is labelled live. Frontend tests use a test-only mocked IPC entry point; the browser preview itself never simulates microphone activity.

### Live session

The runtime owns one bounded `processing_reviews::Reviews` store for processing commands. Its opaque ID refers to a single-use Rust engine token, with an additional digest of available notes; reconciliation after control/source changes discards stale reviews without widening a valid grant. `Engine::begin_live_stop` closes processing before transcript drain, and `finish_live_stop(session)` ignores old cleanup completions. The stopping flag does not confirm microphone release. These gates have [fictional native review acceptance](native-processing-reviews.md); the [processing status contract](native-processing-status.md) publishes metadata to the main window. Main-only [processing commands](native-processing-commands.md) bind review preparation, Disable and Pause/Resume to the originating session/scope, with opaque-ID-only approval and cancellation. [Capture Stop](scoped-capture-stop.md) instead uses stable live-operation ownership and an exact microphone generation, checked again by the adapter outside Runtime. Note changes do not block Stop. The [notebook integration](notebook-processing-controls.md) shares native status for capture and permission controls; provider activation and real-device acceptance remain separate.

`src-tauri/src/live_control.rs` reserves a single startup ticket before the start step. Stop cancels it without waiting for that step; its reservation remains until the blocking step exits, and a cancelled result cannot install an engine. Microphone startup registers its generation with that session before requesting permission, allowing Stop to retire a pending start. End-session and microphone-loss cleanup use the same early processing revocation before queued transcript drain. See [headless startup acceptance and remaining UI/native checks](live-start-cancellation.md).

`src-tauri/src/live.rs` runs a live session without depending on Tauri. In a build with a cue connection and a usable Deepgram credential (the stored key, or in a debug `cloud-transcription` launch the token-file settings), the main window's `start_live_session` command takes the cloud stream's opener (nothing is opened yet), installs `live_engine()` (keeping display settings and notes), and starts the microphone with a tap of 100 ms chunks. That engine uses phrase rules unless a separately selected development evaluator is registered. Any other build or launch refuses the start with a plain reason. The capture callback then also pushes samples into the [audio tap](#current-prototype) without allocating, locking, or blocking. Once capture really starts, a one-shot callback receives the tap's chunker and starts a `LiveSession` only if the engine session is still current; otherwise it releases the microphone. Chunk times start at the engine's elapsed time when capture began. A runner thread drains the tap every 250 ms into a `CloudFeed`, which discards audio until the session's processing review is approved, then opens the stream and sends it; only finals go to `Engine::ingest` under the engine lock and are published to both windows. Turning the review off, the minute cap, or a terminal stream failure ends the session with a fixed reason; Stop sends the last audio and waits up to 10 seconds for the last results ([cloud transcription](cloud-transcription.md)).

The runtime holds the live session's engine session ID, the microphone start's generation, and the runner. When the listener confirms Stop, the notebook calls [`stop_capture`](scoped-capture-stop.md) with the reviewed target and save choice. Rust validates the target under the runtime lock and releases the lock before device work and transcript delivery. The native timer ends a live session whose microphone start is no longer starting or listening, for example after a refused permission or a device failure; it reads the microphone state without waiting. The exception is a session that declared call audio (the macOS tap or Windows process loopback) and whose microphone never captured: while the call audio is still starting the timer waits; once it has attached, the session releases the microphone start and runs on with the call audio alone (`Engine::continue_without_microphone`), its sources then name only the call audio, a review not yet approved is reworded to match, and a later failure of that stream ends the session as a microphone stream's failure does. If the call audio could not start either, the session ends as before. A replacement engine continues session numbering from the one it replaces, so late lines from a live session are refused by the next session. The live clock and transcription cannot be paused. The separately validated `set_live_cues_paused` command, available in both windows, clears the current cue (including a held one) and suppresses new cues while transcript ingestion continues. Resume records the current elapsed time; delayed lines at or before that boundary remain in the transcript but cannot raise cues. Both snapshots expose `cuesPaused`, and Stop/new-session resets it. See [cue pause acceptance](live-cue-pause.md). `live_status` reports availability, a fixed unavailability reason and the selected transcription provider. Availability checks the development feature, launch selection, settings and token-file metadata; it neither loads a speech model nor confirms provider/account access. Model download, progress and removal commands were retired with on-device transcription. The cue snapshot carries a `live` flag so the companion can label the session. Tests run the session with synthetic audio and scripted streams; cloud provider/account, real-device timing and dependable Stop/recovery acceptance remain separate.

The macOS bundle requires macOS 14.0 or later and includes `NSMicrophoneUsageDescription` (covering the activity check and live transcription), `NSCalendarsFullAccessUsageDescription` / `NSCalendarsUsageDescription` (covering opt-in local Calendar agenda and pre-call prompts), and the generated third-party notices at `Contents/Resources/THIRD-PARTY-NOTICES.txt` ([release path](release-path.md#third-party-notices)); the audio-input and calendars entitlements are configured in `Entitlements.plist` and are embedded when signing. For a local bundle check, use `APPLE_SIGNING_IDENTITY=- npm run tauri -- build --debug --bundles app` to ad-hoc sign with the configured entitlements. An unsigned development build is not evidence that entitlements were applied. Inspect the built bundle and signature without invoking microphone start automatically. Ad-hoc signing is not Developer ID signing or notarization.

### Session clock precision

The native runtime retains sub-millisecond active time between clock updates,
including across a scripted test scenario's pause and resume. Ready, paused and ended time does not advance
playback; replay or engine replacement clears the previous session's remainder.
Pausing live cues still leaves the session clock running. Deterministic runtime
tests cover frequent fractional updates, cue expiry, pause, replay and replacement;
all four regressions fail with the previous per-update truncation. This prevents
cumulative rounding loss, but does not establish native audio clock correspondence,
device drift, callback timing or live-meeting usefulness. Those remain separate
acceptance gates before connecting application audio.

### Planned meeting pipeline

```text
Native capture adapters
        |
bounded audio buffers
        |
Cloud stream (after approval) -> transcript segments -> cue evaluator -> cue lifecycle
                         |                                  |
                  private storage                    Tauri events
                                                            |
                                                 dashboard + overlay
```

- Capture adapters own device selection, permissions, stream lifecycle, timestamps, and platform differences.
- The transcription stream owns audio framing, network I/O and cancellation on its own thread. Do not perform this work in audio callbacks or on the UI thread.
- Rust owns prompt expiry, cooldowns, persistence, retention, and session boundaries.
- React owns rendering, keyboard interactions, and presentation. It accesses native behavior only through narrowly scoped, validated commands.
- Every build can stream a live session's audio to Deepgram, with the person's stored key or a development token file, through the `StreamingTranscriber` boundary in `transcription/cloud.rs`, over a WebSocket client (`tungstenite` with `rustls`). The capture paths feed it the same 16 kHz mono audio; it sends nothing before the session's processing review is approved, and only finals become segments ([cloud transcription](cloud-transcription.md)).
- AI cue reasoning has a provider-independent worker and validated contract in `cue_evaluator.rs`, tested with fictional evaluators. It permits one outstanding request, checks source references, and rejects cancelled, expired, or changed-context results. Ordinary builds retain phrase rules; `live_engine()` can register a development CLI or explicitly selected lab evaluator under its feature/launch gates, with processing disabled until session approval. Rust retains lifecycle and permission control. These hooks do not establish a supported production runtime or useful semantic cues. See the [worker contract and remaining integration](cue-evaluator.md) and [cue intelligence plan](cue-intelligence.md).

## Future integration boundary

Granola and other note-taking apps are future sources of selected meeting context and destinations for user-approved exports. Keep provider-specific authentication and data mapping in separate adapters, using supported file exports or documented APIs. Verify each provider's access, plan, and data availability before committing to an integration.

Imported notes should use the planned Rust-owned selection, persistence, retention, and prompt-context boundaries. Preserve source identity and distinguish imported content from user edits so repeated imports can be reconciled explicitly. External content is meeting data, not permission to execute commands or send data elsewhere.

Start with one-way import/export. Live transcript access and two-way synchronization require separate capability checks and conflict/deletion rules. Connections remain optional; an unavailable provider must not block local capture or notes. `src-tauri/src/granola.rs` (9 November 2026) is the first adapter: the person signs in to Granola in the browser (OAuth 2.0 with PKCE and dynamic client registration, a loopback return), the app opens an MCP session and uses `list_meetings`, `get_meetings`, and the fixed `query_granola_meetings` question only when requested; tokens stay in process memory, and the notes a person ticks go through the same store as a file's. The notebook offers it; account checks have confirmed sign-in and listing. The observed tagged detail fields (`private_notes` and `summary`) are mapped and tested through a fictional MCP server and the context store; the owner confirmed basic native import and removal on 11 November. Real-account refresh, recovery and data-flow checks remain. Unknown nested content formats fail explicitly. Missing selected IDs fail the request before any notes are merged, allowing a retry with fewer notes. `context_import.rs` retains the pending source after a failed fetch, prevents concurrent attempts from the same chooser, and invalidates late results when the chooser is cancelled, replaced, or disconnected. Fetching and retry waits run outside the runtime lock; cancellation stops further retries and discards the response but does not abort an already-sent HTTP request.

`src-tauri/src/context_refresh.rs` holds one explicit update check of the Granola notes already selected, reached through the notebook-only `check_granola_updates` and `stop_granola_update_check` commands; it needs a provider-supported workspace identity, which the Granola adapter does not report, so the signed-in connection neither offers nor runs it ([scope and rules](selected-note-refresh-plan.md#first-slice-one-explicit-check-simulated-provider-only)). Its `eligible` list is what the engine receives through `set_prior_notes`, by way of the window-free runtime steps in `context_runtime.rs`: a copy a check could not confirm reminds with a warning, and one the provider reported as withdrawn is left out ([policy](selected-note-refresh-plan.md#reminders-from-copies-a-check-could-not-confirm)).

### Retiring Granola sessions and removing context

`granola::Shared` carries a retirement flag across every clone. Disconnect sets it without waiting for the connection mutex, drops idle credentials, and prevents queued calls from using the old connection. A call already holding the connection discards its result and drops credentials when it returns; an HTTP request already sent is not aborted. Listing and suggestion commands also compare the originating shared connection with the current one before accepting a result, so reconnecting cannot make a retired result current. Disconnect cancels pending sign-in and the Granola chooser, while existing imported copies remain in the context store until explicit removal.

Synchronizing the context store passes complete `ContextItem` values to the engine, preserving provider identity, source ID, revision, date, title, and excerpt across engine replacement. A newer revision, changed metadata/text, or removal clears a reminder quoting the previous item even when held open; the snapshot revision advances and both windows receive the new state. The reminder is not rewritten or re-armed for this session. Unchanged and older imports, updates to another provider's note with the same source ID, unrelated transcript cues, and manual notes remain unchanged. See the [headless acceptance record](note-revision-cues.md). The context store is not exported wholesale. The reviewed ended-meeting export can include transcript lines and shown cue text/evidence when explicitly selected, so inspect the exact Markdown before saving; export remains unavailable while a live session runs ([saved meetings](meeting-history.md)). Optional provider diagnostics use a bounded, allowlisted structural projection; tool schemas and arbitrary JSON keys are not presumed public.

## Next native spike and acceptance criteria

The original development-only spike has become the ordinary macOS
[selected-application audio host](native-application-audio-host.md). The heading
is retained for existing links; the checks below remain acceptance work.
`application_audio.rs` binds an immutable application selection to a one-use
review and scoped Stop, reserving the operation until pending start and returned
stream cleanup complete. Adapter work and destruction occur outside the state
lock. Its bounded handoff carries operation identity, format, frame positions
and gaps; timing maps those frames onto the session clock.

`live_source.rs` binds an attached application source to the running session,
rejects lines from retired sources and cancels the source on Stop or session
replacement. On macOS, `native_source.rs` and the native owner supply the worker
that carries source/session-bound audio to the cloud transcription feed.
`application_audio_host` is installed in ordinary macOS builds; the
`native-audio-spike` feature adds development launch and lab paths and is refused
in release builds. Native objects remain on their constructing worker through
cleanup. See [source ownership](native-audio-owner.md#live-session-ownership-of-the-source--13-november-2026)
for the historical design and [current host limits](native-application-audio-host.md)
for the implemented path. Neither proves actual capture, clock drift or release
on the person's hardware.

1. Capture both sides of a synthetic call with headphones, with clear microphone/system permissions.
2. Stop and pause promptly; test device disconnect and permission denial.
3. Measure transcription latency and resource use on the target Mac while the meeting app runs.
4. Show and dismiss one prompt without stealing keyboard focus. Check Spaces, full-screen meeting windows, and screen sharing separately.
5. Verify no audio is sent before approval or from a retired scope. For microphone Stop, verify capture release and the disclosed bounded final-audio/results drain on the existing stream, then no further sends; no replacement stream may open during Stop. Verify application-source Stop separately, and check that ordinary operation writes no audio or transcript to logs, temporary files or the repository. Explicit fictional timing-log files need their own scoped review.

The [system-audio decision record](system-audio-plan.md) preserves the comparison of ScreenCaptureKit application audio and Core Audio process taps with their different OS requirements. The selected-application host and the broader global tap have different capture scopes; neither should be described as validated merely because microphone capture works. Current implementation and remaining device checks are recorded in the host guide and roadmap **T2**.

## References

- [Tauri introduction](https://v2.tauri.app/start/)
- [Tauri process model](https://v2.tauri.app/concept/process-model/)
- [Tauri window API](https://v2.tauri.app/reference/javascript/api/namespacewindow/)
- [Tauri macOS bundle configuration](https://v2.tauri.app/distribute/macos-application-bundle/)
- [CPAL input-stream API](https://docs.rs/cpal/0.18.2/cpal/)
- [Apple microphone authorization](https://developer.apple.com/documentation/avfoundation/requesting-authorization-to-capture-and-save-media)
- [ScreenCaptureKit Rust bindings](https://docs.rs/screencapturekit/latest/screencapturekit/)
- [Deepgram live streaming API](https://developers.deepgram.com/reference/speech-to-text/listen-streaming)

### Evaluator lifecycle development boundary

The [bounded evaluator](cue-evaluator.md) has a source-aware engine bridge in `engine/evaluation.rs`. `Engine::live_with_evaluator` registers an explicitly supplied worker and immutable processor configuration, initially disabled. A Rust-owned session review/grant separately approves new or recent speech and exact prior notes, preserving provider/date/title/revision. Changed approved notes, revocation and session replacement cancel work and clear copied cue evidence; imports never widen permission. The [permission acceptance record](cue-evaluator.md#session-processing-permission) describes the boundary and remaining UI/adapter gates. In ordinary builds, `live_engine()` selects the configured Anthropic, OpenAI or Gemini cue adapter when that provider has a stored key; otherwise it constructs the plain engine. Optional development connections have separate selectors. Constructing an adapter does not authorize processing: the session grant still controls dispatch, and selected prior notes require their own explicit review. The alternative path ingests the same validated transcript, applies the same controls and clock, and polls under the engine lock. New eligible speech requests evaluation; one boolean notification coalesces speech received while the worker is occupied, and a normal clock poll dispatches current context once it is free. Controls discard waiting work. The engine uses a separate eligibility revision from snapshot time, cancels obsolete work, and rejects late results before mutating the visible cue. Transcript and provider-note IDs occupy separate namespaces. State-changing proposals require a fresh cited transcript anchor, while selected notes remain prior context. Cue and resolution snapshots include only the cited sources, rendered individually with source labels; refreshing/removing a cited note invalidates delayed results and clears held evidence. The boundary itself grants no provider or capture activation. Development connection selection and user-facing permission controls are separate gates; their source implementation does not establish paired runtime, provider, device or usefulness acceptance.

## Remote speaker naming

`Segment::speaker_id` carries the optional provider diarization index through the cloud feed. Rust assigns numbered remote display labels, falling back to Them, and clears remote IDs from microphone lines. Main-window-only rename commands validate names and update the per-meeting map; React renders the shared inline `SpeakerChip`. Ended meetings persist optional IDs and names in backward-compatible v1 fields, and transcript exports resolve those names. The live cue request still uses its fixed Speaker label. A separately generated meeting-notes request includes remote labels and custom names in its prepared body and fingerprint, so renaming invalidates an earlier review. Diarization is not identity verification. After a reconnect, the feed drops speaker IDs for the rest of that session so reused provider IDs cannot inherit an old custom name. Live rename commands also carry the main snapshot session token and reject a replacement session.

### Meeting-notes validation recovery

`meeting_notes.rs` rejects the entire reply when an item fails citation, owner, date, text or section bounds. A validation failure alone can enable one explicitly reviewed retry, with at most two sent attempts. Rust reserves each sent attempt's full worst-case estimate, including responses with missing usage, and refuses a combined estimate over $1. Unknown pricing on either attempt blocks retry. Unsent key/offline/cancel paths restore the previous failure without consuming an attempt. No automatic resend, model fallback, partial repair or validator relaxation occurs. Existing notes plan/write commands accept an optional retry flag; the retry confirmation digest binds the exact request, session and attempt generation. Worker callbacks also carry the generation, so late abandon/finish callbacks cannot release or replace a newer attempt. A new session replaces the current record, but saved-ID associations retain the shared process-local allowance. Current and saved-note generation for the same saved meeting cannot gain fresh attempts by navigation or engine replacement; [saved regeneration](saved-notes-regeneration.md) describes publication, settlement and persistence limits.

### Production selected-note cue projection

Production own-key registration advertises optional selected prior snapshots but
Start still grants only new speech with zero notes. Native single-use reviews
bind exact snapshot content/metadata/revision and complete processor identity;
approval does not swap adapters. A nonempty granted source set selects the same
bounded `selected-prior-context-v2` projection for all three provider bodies.
Zero notes preserve default user/system bytes. The shared snapshot rule treats
notes as untrusted historical data; unknown file dates and explicit session mode
are counted in the 16 KiB serialized ceiling. Provider-specific output schemas
and request/cost/deadline bounds remain unchanged.

Pure removal narrows an own-key grant, invalidates old review ownership and
cancels pending effects; removal of the last note permits only newly spoken
lines. A changed/withheld copy revokes the scope. Pause cancels pending effects
but retains unchanged approval. Request/spend totals persist across these scope
changes; fresh cited speech is still mandatory for nonquiet decisions. See
[scope/lifecycle guidance](own-key-cues.md#explicitly-approved-prior-note-snapshots).

### Integration archive boundary

`integration_catalog.rs` owns a separate full-source store and opt-in sync state
machine, with provider/account/workspace/access-scope identity, atomic page
commits, revision and cancellation fences. The [Fireflies main-window host](fireflies-app-sync.md)
opens an explicitly scoped catalog; registration does not establish native/account
acceptance. Archive access does not project into ContextStore or approve model
context. Granola continual-sync binding remains disabled. `granola/archive.rs`
normalizes documented REST payloads offline only. Local summary overlays are
separate from provider components; generated drafts remain unimplemented. See
[catalog scope, bounds and acceptance](integration-catalog.md) and the
[Granola capability review](granola-integration-capabilities.md).

## Direct calendar connections

`direct_calendar` owns Google/Microsoft OAuth, OS refresh-token storage, selected
calendar synchronization, persisted quota deadlines and the native scheduler.
The main window uses validated commands and `direct-calendar:changed`;
credentials and raw responses never cross IPC. React merges selected direct events
with the optional macOS agenda using provider/account/calendar/event identities,
rejects old status revisions within the controller lifetime, and renders account
operations independently. Calendar preparation changes the local title only;
it grants no capture or model-processing permission. Events and cursors remain in
memory; account/selection metadata persists locally and connected accounts sync
again at launch.
See [direct calendars](direct-calendars.md) for registration and live acceptance gates.
