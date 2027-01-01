# Investigating a session with no cues

An empty saved cue list does not establish that the model chose quiet. It can
also mean no evaluated processing was enabled, permission was absent or revoked,
a request failed, or a proposed cue did not pass the timing/source/display gates.
Newly saved meetings retain a [content-free session outcome summary](cue-outcome-diagnostics.md) in native metadata. Older meetings without it remain unknown. Saved meeting details shows this summary independently of current-session diagnostics.

Before restarting or starting another session, open **Settings → Privacy &
setup → Diagnostics → Show diagnostics**. Review the report before copying it.
It contains selected settings, key status and fixed codes, not meeting text or
credentials. Showing this report does not test a key or call a model.

Useful fields include Cue processor, Cue processing, Cue processing approved,
Cue processing stopped, Cues paused, Sensitivity, Companion shown, Cue requests
and estimated cue spend. A stopped issue is different from a quiet decision.
The live processing panel may show the latest quiet decision. **Show diagnostics**
also shows a session-wide outcome summary when the processing and session tokens
match. **Review outcome counts** separates quiet decisions, accepted model cues,
gated/outdated/cancelled work, failures and pre-queue blocks. When a quiet reply
carries a short reason string, TalkQTE classifies it in memory into one of five
fixed categories (`garbledTranscript`, `alreadyAnswered`, `nothingActionable`,
`tooEarly`, `other`), discards the raw string immediately, and keeps only
aggregate category counts (`quietReasons`, omitted when empty and excluded from
Markdown exports). When non-zero, **Copy diagnostics** includes a concise
`Quiet reasons:` count line with fixed labels only — never model free text or
transcript words. **Refresh** takes a
new snapshot; an unavailable summary never means zero or quiet.

The native usage counter is process-local and survives Stop until another
connection replaces it or the process exits. It has no session identifier.
Diagnostics therefore omits requests and spend for a session without a matching
own-key processor, for another provider, or for a simulated or lab session.
A dash means unavailable, not zero. Matching the provider is a display guard,
not proof of session identity. Collect the report while the relevant live/ended
session is still retained; do not attribute an old report to a reopened meeting.
A positive request count records attempts to send to the provider, not successful
decisions, shown cues, exact billing, or usefulness. No request count distinguishes
quiet, failures and display gates on its own.

## Current-session decision details

The existing **Show diagnostics**, **Refresh** and **Copy diagnostics** report
can include optional current-Engine decision details. Read them before copying.
They are held **only in memory**, not in saved meetings, recovery files,
transcript exports or provider payloads. Restarting TalkQTE, a new successful
Start or replacing the Engine loses them. An old preview/report can be stale;
Refresh reads only the currently retained session, never reconstructs an earlier
one. Absence or malformed details mean unavailable, not zero.

**Quiet with no cue in the request** and **Quiet while a cue was on screen**
split accepted quiet decisions after normalization. The second includes both
suggestions and Asked you cues. The first can include a local Mentioned you
cue, which the model never receives. These counts describe the request, so
they cannot confirm what someone saw.

Queued requests equal pending requests plus accepted decisions (quiet, shown,
resolved or withdrawn), gated decisions, stale results, cancellations and
errors, with dropped suggestions already included in gated or stale counts.

**Dropped suggestions** counts the first display gate that stopped each
proposed show. Only nonzero reasons appear. A request that became outdated
counts toward stale results. All other reasons, including a lack of fresh
cited speech, count toward gated decisions. Other actions can also be gated
or stale, so these totals can differ. Older reports omit the breakdown.
The counters use fixed labels and numbers only. Copy diagnostics puts the
displayed report on the system clipboard, where it can outlive the session.

The safe identity names a catalog model and fixed effort, or says customRedacted /
unknown. A redacted custom identity cannot establish that the same custom model
was used throughout; different observed safe identities latch mixed and suppress
a specific identity claim. No arbitrary custom model ID or its hash is copied.

Raw-action bins record a parsed action enum before adapter normalization, **not**
a valid raw decision or proof of an HTTP request. Normalized bins describe what
was observed at terminal ticket settlement, including replies later rejected as
stale; they are not accepted/shown counts. Unsupported or unobserved replies use
unknown. The accepted-quiet transition rows distinguish raw quiet from show or
withdraw rewritten to quiet while an existing cue/Asked cue was supplied.

Dispatched-input and accepted-quiet-input bins count the sources, speech sources,
newest speech age, prior-source presence and on-screen category from the actual
submitted request. They are frozen with that ticket, not recalculated from a
later transcript or display. Age bins are none, under2s, under6s, under18s,
18s-or-more and future; source-count bins are0,1,2–3,4–6,7-or-more. These are
aggregate counts, not a retained per-request log. No text, source IDs, request
bodies, response bodies, timestamps or explanations are added. Overflow is
explicitly unavailable; it never changes processing or supplies zero counts.

These details can separate normalization and input-category hypotheses for a
future session whose Engine is still retained. They cannot explain an earlier
unobserved call, establish that quiet was appropriate, recover request wording,
measure echo cancellation, or prove what the floating companion painted. The
[current microphone backend](provider-keys.md) remains a separate capture
observation, not a cue model or acoustic-quality diagnosis. Since PR #700 a saved
meeting also records which backend its capture opened with (VoiceProcessingIO,
or CPAL with the fixed fallback stage and optional numeric CoreAudio OSStatus), shown in **Meetings** under **Meeting
diagnostics** (`microphone` in `meeting.json`; `keptMicrophoneLabel` in
`src/lib/microphone.ts`); it does not say how much echo was removed.

## Source paths and scope

In the standard own-key path, Start registers the selected keyed provider and
approves new speech with no prior notes. Missing provider keys leave phrase rules
available. Capture, cue pause, processing permission, provider failures and the
companion visibility setting remain separate controls. The own-key model input
contains bounded recent speech and the selected session mode. Imported notes
are excluded by default; only a separate **Review prior-note sharing** approval
adds exact copies to the bounded selected projection. Importing or automatic
selection alone does not authorize transmission.

The development `selected-prior-v2` route is separate and requires its own
explicit selection/review. On the historical `c993d2c` source, its native selected
serializer omits interview mode. The ordinary own-key serializer includes it.
That mismatch affects which policy instructions the lab request can use; it does
not establish why an ordinary session produced no cues. Check exact installed
source and actual route before drawing conclusions. See [Interview mode](interview-mode.md)
and [own-key cue scope](own-key-cues.md).

## Existing development timing logs

Timing logs require a build containing `timing-log` and an explicitly configured
`TALKQTE_TIMING_LOG` path at launch. They cannot reconstruct a past unlogged run.
They are intended for fictional development sessions: raw logs also contain
transcript segments and some phrase-cue text. Do not enable them for real
conversations or share their raw contents as support diagnostics.

For an already authorized existing log, a local reviewer can aggregate only
closed event codes/counts without returning raw lines. Relevant events are
`evaluator`, `evaluation_requested`, `evaluation_result`, `evaluation_stopped`,
`cue_dropped`, `cue_decision` and `cue_published`. Preserve `dropped` counts and
malformed/incomplete-log limits. A returned `show` precedes source freshness,
slot, cooldown, focus, repetition and copied-question checks; `cue_dropped`
records those rejections. A `cue_decision` shows engine acceptance and
`cue_published` a companion snapshot, not proof that a window painted or a person
read it. Never include free-text fields in an aggregate report.

## Remaining acceptance

The session-owned native summary retains dispatch, quiet, failure and retired/gated
outcomes with newly saved meetings, with fictional lifecycle and redaction coverage.
The current report guard remains unchanged. The UI renders a separate allowlisted
session summary; neither this summary nor the usage guard establishes live model
quality. Consented exact-session native acceptance is still needed. Investigate the actual route and safe
counts before changing policy, scope, settings or provider behavior.

## In brief

**Local diagnostics.** Review settings, fixed error codes and applicable cue-request counts without meeting text. No saved cues does not prove model quiet; newly saved meetings retain content-free session outcome counts in native metadata; older meetings remain unknown. Diagnostics and saved meeting details explain those outcomes separately from process-global usage. [Investigating missing cues](cue-diagnostics.md).
