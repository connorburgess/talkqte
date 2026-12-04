# Saved cue outcome evidence

Saved meetings and recovery can carry optional `cueOutcomeHistory` version 1.
This is bounded, content-free evidence of the existing engine's worker tickets
across live-session continuations. It is not a measure of cue usefulness, HTTP
attempts, provider billing, captured speech or listening benefit. It changes no
capture or processing permission, provider request, export or retention setting.

## Identity, snapshots and accounting

`Engine::start` resets the existing counters and creates one random 128-bit
`partId`. Resume starts through that same reset boundary. Reading evidence does
not create identities or append sessions. A private observation cache retains the
same revision for identical observations and increments it when counters,
relative duration or finality change. No wall-clock timestamp, model name, key,
source identifier, request/response body, transcript or notes enter the extension.
Processor kind and issues are closed enums; unrecognized registered adapters use
`otherRegistered` without copying their identity.

Each part retains a whole snapshot, not a difference to add to earlier counts:

`dispatched = pending + quiet + shown + resolved + withdrawn + suppressed + stale + cancelled + errors`

`pending` is zero or one. `blocked` counts refusals before worker acceptance and
is separate. Dispatch means accepted by the single worker, not an HTTP request.
Counters and revisions must fit JavaScript's safe integer range; overflow or an
invalid equation makes this optional evidence unavailable. Primary legacy
`cueOutcomes` remains unchanged and absent for merged sessions. No combined
counter is invented.

| Observation                                 | Evidence state | Meaning                                                                                                      |
| ------------------------------------------- | -------------- | ------------------------------------------------------------------------------------------------------------ |
| Active session                              | `inProgress`   | Snapshot through the observed relative duration                                                              |
| Ended, pending ticket or occupied worker    | `incomplete`   | Cancellation accounting may be settled while the adapter is still returning                                  |
| Ended, no engine ticket and worker not busy | `finalized`    | No remaining ticket can alter this session's accounting; no native or provider completeness claim            |
| Recovery read of `inProgress`               | `incomplete`   | Preserve every counter including pending; never turn an interrupted ticket into quiet, cancelled or an error |

Stop/revoke already retires an engine ticket exactly once as cancelled. The
worker's pending/active fence additionally prevents claiming finality while its
adapter remains occupied. Late results cannot affect the retired ticket or a
new session. A crash snapshot may permanently retain pending evidence.

## Continuations and reconciliation

A continuation shifts only its own evidence by the same offset as its transcript:
the larger of the prior duration and the difference in session start times.
Earlier offsets stay fixed. Unavailable earlier evidence becomes an explicit
unknown prefix with its original fixed issue; valid later parts cannot repair or
clear that missing coverage. A legacy prefix records its extent and an optional
valid, unscoped legacy snapshot; absence means unknown, never zero or quiet.

Repeated updates match exact part IDs. Higher revisions replace whole snapshots;
stale revisions are ignored. Equal-revision disagreement, changed processor or
offset, decreasing cumulative counters/duration, and mutation of a finalized
snapshot preserve known evidence and report a fixed conflict. A kept copy's
speaker/notes edits remain authoritative on resume; newer valid engine evidence
can be overlaid without replacing those edits. Missing or malformed incoming
evidence cannot erase known rows when their primary meeting scope still fits.
If changed primary scope cannot hold them, primary save keeps its existing rules
and reports unavailable evidence with `scope` instead of inventing a relationship.

## Bounds, failures and status

The primary meeting/recovery format remains version 1, with its existing field
validation, count limits and 16 MiB outer bound. Optional evidence is limited to
101 parts and 128 KiB. Unknown version, malformed fields, duplicate/overlapping
parts, invalid accounting or excess bounds become a validated unavailable
envelope. Unknown raw JSON is never re-emitted. If optional evidence would push
an otherwise valid primary file over 16 MiB, omit it and complete the primary
write. Never truncate transcript/notes to make room for diagnostics. Existing
primary validation and atomic write failures still fail normally.

Saved-content and recovery writers return an internal diagnostic write outcome.
The existing notebook-only `meeting_history_status` adds optional fixed-enum
`cueOutcomeHistoryIssue`. It describes the latest completed diagnostic-bearing
content/recovery write by that Store during this app launch, **not** the selected
meeting or all meetings. A successful complete evidence write clears it;
no-evidence legacy writes and reads leave it alone. Failed primary writes leave
the prior outcome intact. Recovery uses the same managed Store and status;
there is no additional command, event, permission or UI workflow. Index and
Summary bytes/schema are unchanged. After relaunch this process-local status
starts absent; validated saved unavailable envelopes remain on their own files.

Older binaries can read primary version 1 while ignoring this optional field.
Rewriting with an older binary may lose evidence. This change does not migrate
owner files or promise preservation across such a downgrade.

Empty sessions, Off and lab behavior retain their existing rules. Evidence does
not create an independently retained file, bypass a save choice or escape the
saved meeting/recovery deletion lifecycle. It is excluded from Markdown, prior
context and provider envelopes, and is not added to live/companion snapshots.

## Evidence and remaining acceptance

Synthetic unit coverage exercises whole-snapshot upserts, A → B → C offsets,
repeated save/recovery, kept edits, malformed and legacy data, conflict and stale
snapshots, accounting, finality, size pressure, atomic failure preservation and
status scope/clearing. The tiny offline harness includes the exact optional
history module and production slices for counter/issue types and ID validation;
it does not execute Store I/O, engine integration or Tauri. Hosted Rust checks
are required for those regressions. A separately authorized fictional desktop
session must still verify save/resume/recovery through the real runtime, consent
withdrawal, Stop and native capture release. No native or user-benefit gate closes
from synthetic or hosted tests alone.
