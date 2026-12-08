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
- **On Delete all meetings** (Settings → Meetings & storage).
- **On Reset settings.**
- **Without a separate setting.** Settings → **After a live session ends** →
  **Don't keep** does not stop preparation: these are notes, focus, and session
  type set before the call, kept until one of the events above. To keep nothing,
  unselect the meeting before editing.

## The free working copy

Selecting a meeting sets the notebook's notes, focus, and session type aside.
They come back when you press **Unselect**, **Ad-hoc session** or **Clear**, and
editing the title keeps the meeting selected. Switching straight from one meeting
to another keeps the first free copy. If you start a prepared meeting's session,
the free copy returns at the next session that does not start from a prepared
meeting. Like other working notes, the free copy stays in memory until you quit.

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
