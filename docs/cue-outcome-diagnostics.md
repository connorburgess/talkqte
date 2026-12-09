# Session cue outcome diagnostics

The native processing snapshot includes `outcomes`, a fixed-size, session-owned
operational summary. Saved meetings created by this build also carry optional
`cueOutcomes`. Older meetings and older/browser snapshots without this field
have **unknown diagnostics**; an empty cue list never establishes a quiet model
decision. Diagnostics and saved meeting details present these counts in a readable summary,
with expandable details. The existing process-global provider usage display guard
remains separate and unchanged.

- `registered`: whether this engine has an evaluator. Registration is not approval.
- `dispatched`: requests accepted by the evaluator worker. This is not a count of
  HTTP requests, paid calls or successful provider responses. An adapter may
  refuse before transport; provider usage/budget accounting remains separate.
- `pending`: the one outstanding engine ticket, or zero. A cancelled adapter may
  still be unwinding after its ticket is retired; this is not network-stop proof.
- `quiet`, `shown`, `resolved`, `withdrawn`: validated, current decisions the engine
  actually accepted. Rule-based Asked you cues do not increment model outcomes.
- `suppressed`: a validated current decision the engine did not apply, including
  copied-question, repeat (same words, or citing only an earlier cue's lines),
  echo overlap (meeting mode with the running list on; owner-or-date
  questions exempt), conflict wording
  (meeting mode),
  slot and fresh-anchor gates. It is not quiet or error.

  The two wording guards rest on blind, independent judgements of replayed
  cues (anonymized). Lab packet 03 had two judges who agreed on 77% of
  three-class judgements (Cohen's kappa 0.56). With the running list, both rules
  and both guards, they found 40% and 55% of shown cues useful or partly useful
  (36% where both agreed), against 8%, 22% and 8% for the app as it was.
  Clearly useful cues remain rare. `echo_overlap` runs only with the running
  list on, which stays off by default pending the owner's decision.

- `stale`: a ticket retired because its result/input was stale, not a quiet choice.
- `cancelled`: tickets retired by controls/new speech, or cancelled/busy worker
  results. Revocation and Stop can retire a ticket before its adapter returns.
- `errors`: terminal worker failures, including timeout, invalid reply, transport
  and provider refusal. A skipped first timeout still counts as an error even
  though processing may continue under the existing policy.
- `blocked`: failures before worker submission, including input/call limits.
  These do not increment `dispatched` or consume a new worker outcome.
- `lastIssue`: the last fixed stopping-issue code, retained after controls/end.
  It is not raw provider error text and may be absent when a skipped failure did
  not stop processing.
- `quietReasons`: optional aggregate counts by fixed category
  (`garbledTranscript`, `alreadyAnswered`, `nothingActionable`, `tooEarly`,
  `other`), omitted when empty. Each count is classified in memory from an
  optional short quiet reason string, which is immediately discarded; no free
  text or transcript words are stored, serialized, copied, or exported to
  Markdown. Its sum never exceeds `quiet`.

For normal, non-saturated counters, every dispatch has exactly one disposition:
`pending + quiet + shown + resolved + withdrawn + suppressed + stale + cancelled + errors`.
Counts saturate at the integer maximum. No event list, transcript, question,
model explanation, source identity, note excerpt, credential, request body or
wall-clock timestamp is added to this summary. Counters alone cannot establish
cue correctness, relevance, usefulness or the reason no eligible speech arrived.

The owner is the Rust engine's session, not a webview/component or processing
permission grant. Pause, revocation, reapproval and end do not reset the counts.
A successful new Start resets them after old pending work is invalidated; late
callbacks cannot increment the new session. An engine replacement is a distinct
engine owner; existing runtime session-numbering guards remain in force. The
summary is kept only with the existing explicit/automatic meeting-retention
policy, and deleted with that meeting. No separate diagnostic log is written;
ordinary export and provider payload projections are unchanged.

## Evidence and next blocker

Fictional worker regressions cover no evaluator/no dispatch, explicit quiet,
copied-question suppression, invalid reply, cancelled work, late old replies,
new-session reset, pause/end retention, pre-dispatch call limit, stale lab
results, history compatibility and a content-free serialization allowlist.
These are offline behavior checks, not live provider or native capture proof.

The UI rejects a mismatched current-session token, malformed/unsafe counts and
unknown issue codes as unavailable. The report copies only the allowlisted counts
and codes after review. It does not infer that worker dispatch reached a provider.
The summary is a snapshot taken when diagnostics is shown/refreshed, not a live
event stream. Saved details reads only the selected record; navigation cannot
carry another record’s outcome into it.

Next acceptance: compare the rendered exact-session token and counts with a
consented native run. Keep native permission/capture/Stop, provider credential behavior and human
cue-usefulness acceptance separate. No Sessionpipe or Antigravity integration is
introduced by this projection.

## Optional decision details are not saved outcome history

The processing snapshot can also carry `decisionDiagnostics`, a separate,
strictly projected current-Engine memory object. It does **not** add fields to
`CueOutcomes`, `cueOutcomes` in a saved meeting, or any Store/history schema.
Older snapshots omit it and remain compatible. See [current-session details](cue-diagnostics.md#current-session-decision-details).

Its terminal histogram totals count each existing worker ticket once, separately
from its accepted engine outcome. Retirement without observed metadata records
unknown; a late reply cannot amend a retired or replacement session. Accepted
quiet profiles count only actual accepted quiet. For non-overflowing diagnostics,
dispatch profile totals equal dispatched, terminal histogram totals equal
terminal, terminal plus pending equals dispatched, and accepted-quiet profile
and transition totals equal quiet. Unsupported raw observation is explicit.

The snapshot is typed and fixed-size. Copy diagnostics rejects extra fields,
unsafe counters, mismatched current-session tokens, malformed arrays, invalid
catalog/provider combinations and inconsistent totals. The model value is drawn
only from the curated catalog or a fixed redacted/unknown label; no arbitrary
strings or custom-model hashes. This metadata is not a complete evidence archive,
HTTP/billing telemetry, cue-quality score or semantic reason for choosing quiet.
Fictional regressions must separately establish normalization/error equivalence,
worker retirement ownership, reset/loss behavior and strict projection; neither
source wiring nor those tests establishes real-service or native UI behavior.
