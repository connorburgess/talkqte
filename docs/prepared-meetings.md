# Prepared meetings

Selecting a meeting on the Home agenda opens its preparation in place (see
[calendar agenda](calendar-agenda.md)). While it is selected, the notebook's
**Notes**, **Focus**, and **Session type** belong to that meeting. Each change is
saved for the meeting on this Mac. Selecting the meeting again brings them back,
and Start carries them into its session.

## What is kept, and where

- **One file:** `~/Library/Application Support/com.talkqte.desktop/prepared-meetings.json`
  on macOS (in the Windows and Linux test builds, the same file name in
  `%APPDATA%\com.talkqte.desktop` or `~/.local/share/com.talkqte.desktop`),
  readable by your account only (mode 600; on Windows, the profile folder's
  permissions) and replaced whole on each change (`src-tauri/src/prepared_meetings.rs`).
  In a lab run, or when macOS gives the app no data folder, there is no file and
  preparation lasts until you quit.
- **The key:** each entry's key is a SHA-256 of the agenda occurrence key and the
  meeting's start time. The file holds no calendar, account or event ids, and a
  recurring meeting keeps preparation per occurrence.
- **What an entry holds:** the notes text, the focus lines, the chosen
  **Session type** when set to **Interview** (`sessionMode`, omitted for default
  **Meeting** mode), and when the meeting ends (for expiry). It holds no
  titles, times, links, descriptions or attendees, and it is never sent anywhere.
- **Reserved field:** `description` is kept for calendar event notes in case the
  owner later decides TalkQTE may read them. Nothing writes it today.

## When it goes

- **When the session is saved to Meetings.** The notes and the focus lines are each
  dropped only after the saved meeting is written, and only if that saved meeting
  holds them (saved meetings keep focus lines in an optional `focus` field). What
  was deleted during the meeting therefore stays in the preparation until it
  expires. Its prepared session type clears at the same time once the saved
  meeting is written (saved meetings do not store session type).
- **30 days after the meeting ends**, checked whenever the file is read or written
  (already-expired entries are removed rather than written).
  At most 200 meetings are kept; beyond that the oldest go first.
- **On Delete all meetings** (Settings → **Meetings & storage**).
- **On Reset settings.**
- **Without a separate setting.** Settings → **Meetings & storage** → **After a
  live session ends** → **Don’t save** does not stop preparation: these are notes,
  focus, and session type set before the call, kept until one of the events above.
  To keep nothing, unselect the meeting before editing.

## The free working copy

Selecting a meeting sets the notebook's notes, focus, and session type aside.
They come back when you press **Unselect**, **Ad-hoc session** or **Clear**, and
editing the title keeps the meeting selected. Switching straight from one meeting
to another keeps the first free copy. If you start a prepared meeting's session,
the free copy returns when you go back to Notebook home, or at the next session
that does not start from a prepared meeting, whether you start it here or it
starts from a call or automatically. If a session ends with nothing heard and no
notes, the notebook is ready again and shows the free copy at once, with two
exceptions, where the ended session stays open and the free copy waits as above:
a session of an application's audio alone, when that audio stops by itself, and
**Resume this meeting** when the earlier part, or its last update, had not been
saved.
Whenever the notebook is ready with no meeting selected, the notes on screen are
your own and no other copy waits.
Notes, Focus and Session type show it from that moment. Like other working notes, the free copy stays in memory until you quit.

## While a meeting opens

Notes, Focus and the meeting title are read-only from the moment you select a meeting, unselect it
or return to Notebook home until the other text is shown, so nothing typed for
one meeting is saved for another. This is normally too short to notice. After
0.4 seconds the Notes footer, the Focus help and a screen reader announcement say
why, and the reason is part of each field's description throughout. A key pressed
just as a field turns read-only changes nothing and leaves the cursor in its place
(browser tests only).

- **Before the switch:** dictation is ended and its last words are saved where
  they were spoken, for up to eight seconds, and an unsaved Focus line is submitted
  once, before the first of several switches.
- **Together:** the meeting's name, notes and focus change at the same moment.
- **If it fails:** nothing changes, the reason is shown and the fields are free
  again. A switch that is still behind earlier saves after five seconds fails this
  way and is never sent. Once sent, it is waited for however long it takes,
  because the notebook may already hold the other text; Stop and Cancel start keep
  working and the text can still be copied.
- **Start pressed meanwhile:** it waits and can be cancelled. It is for the meeting,
  or your own notes, chosen when you pressed it, or chosen by you since, such as by
  answering a calendar prompt. Just before it is sent this is checked: if a
  calendar sync, a disconnected account or a deletion took that meeting away,
  nothing starts and the reason is shown. Nothing starts either if the meeting
  does not open. The same holds while Start waits for dictation to end.
- **An event removed once Start is sent:** the meeting stays selected until the
  start has its answer. Your own notes return only if it failed.
- **Clicking the meeting still shown** while another opens selects it again.
- **Session type:** a change made meanwhile is refused with the same reason.
- **Early clicks:** until the reason shows at 0.4 seconds, Dictate, Export, Clear and
  Add suggestions look available but ignore a click.
- **What it does not wait for:** the meeting's attendees and the ranking of
  earlier meetings for prior context are read afterwards. A start waits for the
  ranking but not for the attendees, so its session can go without
  [speaker sides](calendar-attendee-sides.md).

Known gaps:

- Dictated words that have not come back yet when a session starts by itself, from
  a call or from the companion are dropped.
- A waiting Start still goes ahead after a session started from the companion has
  both begun and ended meanwhile.

## When a start opens other text

A start after a prepared meeting has ended brings the free working copy back in
place of the ended meeting's notes and focus.

- **While it is pending**, a Start pressed in the notebook makes Notes and Focus
  read-only from when it is sent until it begins, fails or is cancelled, and says
  so. What you typed before is the ended meeting's. **Resume this meeting** and a
  start that is not from an ended session do not do this.
- **Last edits.** What you changed in the ended meeting's notes and focus after it
  was saved goes into its saved meeting, which is otherwise left alone. Nothing
  is written if the meeting is not saved, or if its notes or focus no longer say
  what the session stored there. A field you emptied is emptied there too.
- **Not saved.** If a field holds anything that is then in neither the saved
  meeting, its preparation nor the
  [recovery copy](meeting-history.md#keeping-a-meeting) of a meeting that could
  not be saved or updated, it goes on showing that, read-only and marked
  **Not saved**, with **Copy text** and **Show current notes** (or focus). This
  includes sessions that are not kept, words typed at the moment a session starts
  by itself or from a call, Focus lines that were refused, and Focus typed in a
  session that ended with nothing heard and no notes. The session, or the
  notebook, already has its own notes meanwhile. The ended session's own line,
  **Not saved — …**, is about the whole meeting instead.
- **Late saves.** Every save of Notes, Focus or Session type names the text it is
  for. The app refuses one that arrives after a start, a deletion or the end of a
  session with nothing in it has replaced that text.
- **Choosing another meeting** or returning to Notebook home also keeps refused
  Focus lines on screen this way.
- **Deletion.** Deleting the saved meeting the text came from takes it off the
  screen, also refused Focus lines kept when you returned home, and
  **Delete all meetings** takes all such text. Discarding a meeting that waited
  after a failed save leaves such text on screen until you show the current one. Either brings your own
  waiting notes back if the ended meeting is among those deleted; they are not
  part of it. Reloading the window or quitting loses text that is not saved.
- The companion is sent none of this.

## Markers and prior context

- **Markers.** A row reads **Prepared** only when its meeting has notes, focus,
  or **Interview** session type saved, read through `prepared_meeting_markers` for
  the meetings shown. A meeting that was only clicked shows nothing.
- **Prior context.** Selecting a meeting gives the engine its title, so automatic
  prior context ranks earlier saved meetings by it. When Prior context already
  holds a saved meeting with the same title, the preparation says so and
  **Review** opens Prior context.
- **What leaves the Mac.** This uses the existing prior-note review flow: nothing
  is sent until you approve cue processing, as before.
