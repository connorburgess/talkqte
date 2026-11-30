# Confirmed speaker-name suggestions

This change proposes a local suggestion beside the original live transcript line:
**Use River for Speaker 1?** The quote and timestamp remain inspectable. **Use name**
applies the name only after confirmation; **Dismiss name suggestion** hides further
suggestions for that speaker for the rest of the session. **Rename manually** opens
the existing inline editor. Naming/resetting manually takes precedence.

A suggestion is an unverified transcript assertion. Transcription, diarization,
rehearsed speech or a false introduction can all be wrong. Confirmation is necessary;
it does not verify a person's identity. No calendar attendee, previous meeting,
imported note, voice identity or model output is used to infer a name.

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
Existing kept meetings still support manual naming; suggestions are live-only and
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
