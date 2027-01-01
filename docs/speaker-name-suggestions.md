# Naming speakers and confirming suggestions

## Name speakers

Open **Name speakers** above the transcript to see unnamed remote speakers in the order first heard. Each row shows the longest of that speaker’s last ten confirmed lines. With a mouse a long line is cut to one line and the rest shows under the pointer; on a touch screen the whole line is shown. New speakers join the end while you edit. Select the speaker label to type a name or use a quick label. **Save** and **Cancel** end the edit, as Enter and Escape do. **Name speakers** closes the list, as Escape outside the editor does.

In a saved meeting with audio, **Play** uses the meeting player to replay the excerpt. Older transcripts can have approximate boundaries. Without a usable end time, playback of that excerpt is unavailable. Live meetings and meetings without saved audio have no excerpt player.

Named rows stay until you close the list. When everyone is named the closed list disappears. Giving two speakers the same name keeps their identities separate. Use **Same person as** on a transcript line to join speakers. Names apply only to this meeting. The list uses existing transcript data and adds no lookup or recording.

## Individual suggestions

This change proposes a local suggestion beside the original live transcript line:
**Use River for Speaker 1?** The quote and timestamp remain inspectable. **Use name**
applies the name only after confirmation; **Dismiss name suggestion** hides further
suggestions for that speaker for the rest of the session. **Rename manually** opens
the existing inline editor. Naming/resetting manually takes precedence.

A suggestion is an unverified transcript assertion. Transcription, diarization,
rehearsed speech or a false introduction can all be wrong. Confirmation is necessary;
it does not verify a person's identity. No previous meeting, imported note, voice
identity or model output is used to infer a name. A second kind of evidence, which
participant Google Meet showed speaking, has a matcher but no reader in a session yet
([below](#google-meet-evidence-matcher-only)). A prepared meeting's calendar
attendees add evidence to an offer but never make one
([below](#calendar-attendee-evidence)).

## Conservative first slice

Only newly accepted final remote application lines with a diarized speaker ID are
eligible during a running live session. The entire line must be **My name is …**
with one to four name tokens, optionally ending with a period. Letter tokens may
contain internal apostrophes or hyphens. Names have the existing 80-character limit.
Extra clauses, questions, quotation marks, negation, role markers, controls, numeric
names and other introduction forms stay manual. Some valid names and languages are
not recognized. The grammar cannot detect an unmarked rehearsal or a false claim.

Two distinct introductions for one speaker block one-click acceptance and show both
sources. Correction markers (**actually**, **sorry**, **not**, **instead**,
**correction**) alongside **my name** withdraw the pending suggestion; replacement
naming remains manual. This literal rule does not understand arbitrary corrections.
A correction never silently changes a name the user confirmed.

## Session, source and privacy boundaries

Rust derives proposals from accepted transcript lines. Commands carry only session,
candidate ID and acceptance/dismissal, never a frontend-proposed name or source body.
Under the engine lock, acceptance rechecks the running session, original underlying
segment ID, exact text/time/speaker, pending decision and absence of a manual name.
Manual name/reset, dismissal, source removal/truncation, Stop and replacement retire
pending candidates. Duplicate/stale clicks cannot rename a new session. Cue pause or
processing-off does not revoke an unchanged local offer while capture is still
running; it adds no capture and cannot produce speech when no transcript arrives.

Reconnect retains the existing safe fallback: provider IDs after reconnect are
removed and speech is labeled **Them**. No new suggestion links that voice to an old
speaker. An offer from before reconnect can name only that original speaker's old
lines; it never names the reconnected voice.

There are at most 32 pending offers and 200 speaker decision records per session,
with at most two conflict sources per offer. Decisions are never silently evicted;
on capacity exhaustion new offers are suppressed. Suggestions and dismissals remain
in memory only, and pending suggestions are excluded from saved meetings/exports.
Confirmed names use existing transcript/meeting persistence and export behavior.
Existing saved meetings still support manual naming; suggestions are live-only and
retire on Stop. No provider call, new permission, sharing scope or identity/profile
storage is introduced. Confirming does not set the separate **Asked you** identity,
regenerate meeting notes or change model request fields.

Only the main window may query or decide suggestions. Main snapshots carry an
invalidation number, not proposal bodies. The UI queries on that number/session
changing or mount, with one request in flight, rejects stale results and coalesces
changes. Companion payloads contain neither proposal text nor invalidation metadata.
No ticking-snapshot polling, transcript rescanning in React, automatic focus movement,
new notification or companion cue is added. Opening a source or confirming/dismissing is
an explicit interaction; new speech must not move a reader away from earlier lines.

## Google Meet evidence (matcher only)

`speaker_name_suggestions/call_app.rs` matches diarized remote speakers to the
participant a call app showed speaking, as designed in
[speaker names and shared-screen context](speaker-names-and-shared-screen-context.md#google-meet-names-design-and-first-slice).
It takes speaking intervals (an opaque participant key per tile, the displayed name,
start and end on the session clock, and own-tile and presentation flags) and the
session's final remote lines. Only moments with exactly one remote tile highlighted
count. A speaker is offered a name only with at least 3 lines and 6 seconds of such
overlap, and with one participant holding at least 80% of it.

- **Line times.** Line times are capture (audio) times, so they line up with the
  call app's clock. Each remote line also carries the end time its transcription
  provider reported, converted to the session clock by the same audio clock (`Segment`'s
  `end_ms`). It is kept in memory only and never serialized to the notebook, a model,
  an export or a saved meeting. A line without one (another source, or older code
  paths) counts until the next remote line starts, up to 20 seconds, and the newest
  such line waits.
- **Same offer flow.** The offer uses the flow above with `evidence: callApp` and the
  wording "Google Meet showed this person speaking during these lines". It cites up to
  three lines.
- **Shared participant.** When one participant leads for several speakers (a room
  device, or one voice split in two), each of those speakers gets a note, "Google Meet
  showed one name, … for Speakers 2 and 3. Name them yourself.", and the offer cannot
  be accepted. Two people with the same display name have different participant keys
  and are each offered their name.
- **What still applies.** Confirmation, manual naming, dismissal, conflicts with an
  introduction, a tile renamed before confirmation (a conflict) and after it
  (ignored), Stop, source withdrawal and the pending and decision limits work as they
  do for introductions. Microphone lines and remote lines after a reconnect never
  count. At most 4,000 intervals are kept per session, names are cleaned and limited
  to 80 characters, and intervals are dropped at Stop.

Nothing calls the matcher during a session yet. `Engine::observe_call_app_speaking`
does nothing unless its caller passes the person's `meetSpeakerNames` setting. That
setting is stored, off by default, and has no control. A bounded reader of Chrome's
window and a one-press check in Settings exist
([what is built](speaker-names-and-shared-screen-context.md#what-is-built-and-what-is-assumed)),
but how Meet lays out its page is still a guess, so no session reads a call and no
name is offered from Meet.

## Acceptance evidence and limits

Fictional Rust tests cover grammar, source/session retirement, manual/reset/dismissal,
conflict/correction, bounds, Stop/replacement, truncation and companion exclusion.
Fictional browser tests use explicitly authored native replies; they test the
rendered interaction, request coalescing/staleness, errors, keyboard/IME and narrow
layout, not actual Rust detection. Report exact hosted/local results in the PR;
source/tests existing are not proof they passed.

Native command/webview accessibility and actual transcription/diarization accuracy
remain separate acceptance gates. No real transcript or provider call is needed for
these offline tests, and they do not establish semantic identity accuracy.

## In brief

In the live transcript, a remote speaker's explicit **My name is …** introduction
can offer a name with its original quote and timestamp. **Use name** requires your
confirmation; transcription and speaker attribution may be wrong. Manual rename
and reset always take precedence. Suggestions are local, live-only and introduce
no provider calls or calendar/voice identity inference. See [scope and limits](speaker-name-suggestions.md).

## Calendar attendee evidence

With **Suggest speaker sides from attendees** on (Settings → Capture & prompts, on by
default), preparing a session from a connected Google Calendar event reads that one
event's attendees: display names and the domain of each email address. The part
before `@` is dropped at once, rooms are skipped, and at most 100 attendees are kept.
Only an event already synced from a selected calendar is read, with the access the
last sync left; background sync still asks for no attendee field. The list is held
in memory, handed to that meeting's live session at start if it has arrived by then
(a later one is dropped), and cleared at Stop, when
another meeting is prepared or unselected, on calendar disconnect and when the
setting is turned off. It is never written to disk and never part of a transcription,
cue, Ask or notes request.

An attendee whose domain equals the signed-in account's is on **our side**; another
domain is on **their side**. Public mail domains (personal webmail) put an attendee
on neither side, and an account on one knows no sides at all.

Attendee names serve only to match: when an introduction or Meet name matches
exactly one attendee (the full name, or a single first name only one attendee has)
and that attendee's side is known, the offer gains **Use Teammate** (our side) or
**Use External** (their side) beside **Use name**. The offered name stays as it was
said or shown; no attendee name is ever offered, shown or applied, and the rename
chips are unchanged. A side, like a name, applies only when clicked, uses up the
offer, and is refused for a conflicted or shared offer. Nothing is stamped on every
remote speaker.
