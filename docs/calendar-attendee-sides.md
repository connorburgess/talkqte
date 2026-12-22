# Calendar attendees for speaker sides

Status: **approved by the owner on 5 December 2026; built for Google Calendar
events only** (PR 662). The Apple Calendar agenda and call prompts still read no
attendees, and their "never reads attendees" statements stay true; Microsoft
Outlook (hidden) reads none. An account on a public mail domain gets no side
suggestions. Fictional Rust tests and a fictional browser test
(`tests/calendar-attendee-sides.spec.ts`) cover it; real Google accounts are
not yet validated. The design below was written before the build; where it
names Apple Calendar or call prompts, those parts are not built. The
[statement list](#statements-the-implementation-must-change) says which rows
PR 662 changed.

## Why

After a real call that showed only numbered speakers, the owner asked for a
lightweight way to tell "us" from "them" without Teams or Meet integrations,
and warned that coworkers can be on the call too, so one counterparty name must
not be stamped on every remote speaker. The manual **Teammate** and **External**
chips (`src/lib/speakerQuickLabels.ts`) exist already. The event's attendee
list is the cheapest signal for suggesting them.

## What would be read

Only for **the one event a session is being prepared from**: the meeting you
select on Notebook Home (connected Google calendar or the Apple Calendar
agenda) or the event a call prompt opens with **Prepare session**. Nothing is
read for any other event, during background sync or for the agenda list.

From that event's attendee list, organizer included:

- each attendee's **display name**, cut to the existing 80-character speaker
  name limit;
- the **domain** of each attendee's email address (`example.org`), lower-cased.
  The part before `@` is dropped as soon as the domain is taken; full email
  addresses are never kept.

Rooms and resources (Google `resource: true`, EventKit room participants),
response status, optional/required flags, comments and attendee counts beyond
100 are not read. The account's own domain comes from the verified account
email the Google connection already reads. No new OAuth scope or macOS
permission is needed: `calendar.events.readonly` and the existing Calendar
access already cover the list, which current code discards.

The list is read in the background after the meeting opens. If you start the
session before it arrives, that session has no attendee-based suggestions; a list
that arrives late is dropped and never reaches another meeting or session.

## Where it stays

On this Mac. The name and domain list is held in memory for that prepared
session only, and is cleared at Stop, when another event is prepared, on
calendar disconnect, and when the setting is turned off. It is not written to
the local store, logs or crash reports. Only a **Teammate** or **External** label you accept is saved, as speaker
labels are saved today, with that meeting.

## What is never sent

The attendee list and domains are never sent to the transcription provider,
the cue provider, Ask, Granola, Fireflies, TalkQTE's server or the floating
companion. A label you accept becomes that speaker's name, and speaker names
already go where the existing disclosures say: **Generate notes** sends
assigned speaker names after its own review, and Markdown export includes
them. That is the only way attendee-derived text leaves the Mac, and it needs
your action twice (accepting the label, then sending or exporting).

## What it is used for

Only to suggest which speakers are on your side:

- an attendee whose domain matches your account's domain suggests
  **Teammate**; another domain suggests **External**;
- public mail domains (for example personal webmail) suggest nothing, since a
  shared domain there says nothing about sides;
- a suggestion attaches to a speaker only through evidence TalkQTE already
  uses for names (a confirmed name or an introduction that matches an attendee
  name); attendee names are not offered or applied as speaker names;
- nothing is applied until you pick it, a manual label always wins, and
  dismissing holds for the session, as with [name suggestions](speaker-name-suggestions.md).

It is not used to rank meetings, pick prior context, build cues or identify
anyone, and suggestions can be wrong (aliases, shared domains, contractors).

## How to turn it off

One setting in **Settings → Capture & prompts**: **Suggest speaker sides from
attendees**. Proposed default: **on** for calendars you have already chosen,
in line with the owner's "defaults should just work" rule; the owner may
choose off instead. Turning it off stops all attendee reads at once and clears
the in-memory list and any pending suggestions. Disconnecting the calendar or
turning off the agenda and prompts does the same.

## Statements the implementation must change

These are the current promises. Each stays as is in this proposal; the pull
request that builds the reading changes them together, with its tests.

| File and line (at `2282bdbc`)                                                                                                                                                                                                     | Current promise                                                                | Proposed wording                                                                                                                                                                                                                                                   |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `PRIVACY.md:15`                                                                                                                                                                                                                   | "No attendees, event descriptions or attachments enter the agenda projection." | Keep for the agenda projection; add: "If **Suggest speaker sides from attendees** is on, preparing a session from one event reads that event's attendee names and email domains into memory on this Mac, as described under Calendar attendees for speaker sides." |
| `PRIVACY.md:16`                                                                                                                                                                                                                   | "agenda reads never inspect event notes, attendees or organizers"              | "agenda reads never inspect event notes; attendees and organizers are read only for the event you prepare, when side suggestions are on"                                                                                                                           |
| `PRIVACY.md:17`                                                                                                                                                                                                                   | "Attendee lists and organizers are never accessed."                            | "Attendee lists and organizers are read only for the event you prepare, when side suggestions are on."                                                                                                                                                             |
| `src/components/CalendarSettings.tsx:344-347`                                                                                                                                                                                     | "…and never uploads your calendar or reads attendees."                         | "…and never uploads your calendar. Attendees of a meeting you prepare can suggest speaker sides, on this Mac only."                                                                                                                                                |
| `src/components/CalendarSettings.tsx:397`                                                                                                                                                                                         | "Never uploads your calendar or reads attendees."                              | "Never uploads your calendar. Attendee names and domains of a meeting you prepare stay on this Mac and only suggest speaker sides."                                                                                                                                |
| `src/components/DirectCalendarSettings.tsx:153-156`                                                                                                                                                                               | "…—never attendees or descriptions."                                           | "…—never descriptions. Attendee names and domains are read only for a meeting you prepare, to suggest speaker sides."                                                                                                                                              |
| `src/lib/directCalendar.ts:280`                                                                                                                                                                                                   | Google: "Never reads attendees, descriptions, or writes to your calendar."     | "Never reads descriptions or writes to your calendar; reads attendees only for a meeting you prepare."                                                                                                                                                             |
| `src/lib/directCalendar.ts:281`                                                                                                                                                                                                   | Microsoft: same sentence                                                       | Same change while Outlook stays hidden.                                                                                                                                                                                                                            |
| `src/components/CalendarAgenda.tsx:53-55` (code comment)                                                                                                                                                                          | "never descriptions or attendees"                                              | Note the prepared-event exception.                                                                                                                                                                                                                                 |
| `src-tauri/Info.plist:10,12`                                                                                                                                                                                                      | Calendar usage strings name agenda and prompts as the only uses                | Add: "and, if you allow it, suggest which speakers are on your side from a prepared meeting's attendees."                                                                                                                                                          |
| `tests/settings-clarity.spec.ts:90`                                                                                                                                                                                               | Asserts "Never uploads your calendar or reads attendees."                      | Assert the new sentence.                                                                                                                                                                                                                                           |
| `docs/direct-calendars.md:39`, `docs/calendar-agenda.md:24-25`, `docs/calendar-prompts.md:15`, `docs/notebook-calendar-design.md:52`, `docs/speaker-name-suggestions.md:11`, `docs/speaker-names-and-shared-screen-context.md:14` | Attendees discarded or never accessed                                          | Point to this note for the prepared-event exception.                                                                                                                                                                                                               |
| `src-tauri/src/calendar.rs:9-11,1014`, `src-tauri/src/calendar_agenda_macos.rs:1` (comments)                                                                                                                                      | Attendees never accessed                                                       | Name the single prepared-event read.                                                                                                                                                                                                                               |

`docs/prepared-meetings.md:20` and `src-tauri/src/prepared_meetings.rs:8` do
not change: prepared-meeting records still keep no attendees.

### Done in PR 662 (Google Calendar only)

- **Done:** `PRIVACY.md:15` (sentence added, scoped to Google Calendar), the
  PRIVACY section's status, `src/components/DirectCalendarSettings.tsx` (boundary
  note and the new setting), `src/lib/directCalendar.ts:280` (Google scope
  summary), the `src/components/CalendarAgenda.tsx` comment,
  `docs/direct-calendars.md:39`, `docs/speaker-name-suggestions.md:11`,
  `docs/speaker-names-and-shared-screen-context.md:14`.
- **Unchanged, still true:** `PRIVACY.md:16-17`,
  `src/components/CalendarSettings.tsx:344-347,397`, `src-tauri/Info.plist:10,12`,
  `tests/settings-clarity.spec.ts:90`, `docs/calendar-agenda.md`,
  `docs/calendar-prompts.md`, `docs/notebook-calendar-design.md`, and the
  `src-tauri/src/calendar.rs` / `calendar_agenda_macos.rs` comments: these
  describe the Apple Calendar paths, which read no attendees.
  `src/lib/directCalendar.ts:281` (Microsoft) stays true: Outlook reads none.

## Fictional acceptance for the implementation

A fictional event with "Ada Park" and "Ben Ortiz" at `example.com` (the
account's domain) and "Cleo Ruiz" at `example.org`. Expected (covered by
fictional Rust tests in PR 662): Ben's introduction offers **Teammate**; Cleo's
offers **External**;
nothing is applied without a click; with the setting off, no attendee field is
read (asserted at the adapter); after Stop, the in-memory list is empty; no
request body to any provider contains an attendee name or domain unless a
label was accepted and **Generate notes** was sent.

The browser test (`tests/calendar-attendee-sides.spec.ts`, authored native
replies) checks the window's half: for a prepared Google meeting, **Use
Teammate** and **Use External** appear beside **Use name** with the side note,
send `side: true`, and apply only on click; a conflicted, shared or unmatched
offer has no side button; neither surname nor domain appears in the notebook,
speaker labels or rename chips; the setting shows only with a Google account,
is on by default, saves, says when it was not changed, and turning it off
removes the side offers; preparing a Microsoft Outlook or Apple Calendar
meeting, the setting being off, or an ad-hoc session offers no side. Which
speaker matches which attendee, and the public-mail-domain rule, are native
and covered by the Rust tests only.
