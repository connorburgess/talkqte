# Selected snapshot wire format

This page began as an inert preparation; the format is now in use. One
serializer, `selected_input` in
[`selected_snapshot.rs`](../src-tauri/src/cue_evaluator/selected_snapshot.rs),
builds two projections with the same fields and byte caps:

- `selected_prior_context_input` (`selected-prior-context-v2`) is used by the
  lab path: [`lab_evaluator.rs`](../src-tauri/src/lab_evaluator.rs) sends it
  to the worker when the launch selects prior context (processor
  `lab-api-selected-prior-v2`), and the JS side checks it in
  [`cue-selected-context.mjs`](../scripts/cue-selected-context.mjs), called from
  the lab broker, launcher and Anthropic worker. Own-key cue requests also use
  it through `own_key_prompt_input` when the request holds approved prior
  notes (the Anthropic, OpenAI and Gemini adapters and the engine's
  evaluation path); with no notes they keep the legacy `prompt_input` bytes.
  See [selected prior context in the lab](selected-context-lab-opt-in.md).
- `selected_snapshot_input` (`selected-snapshots-v1`) and
  `selected_snapshot_frame` remain inert: only tests call them.

Default registrations retain `without_notes()` and the legacy serializer still
refuses prior notes. Importing a snapshot does not grant processing
permission. No Tactiq adapter or provider support is added.

`Request::selected_snapshot_input` serializes only the immutable request built
by the existing permission bridge, keeping current conversation in `events`
and historical context in `priorNotes`. The latter carries its existing ID,
provider, title, date, excerpt and an exact decimal-string snapshot revision.
Zero and the unknown-version sentinel one stay opaque values, not evidence of
provider freshness. All snapshots are labeled `not_verified`; no date, revision
or last-confirmed time is invented.

The new mode caps the complete serialized input at 16,384 UTF-8 bytes, including
escaping and metadata. Its frame preparation caps the complete envelope and
newline at 65,536 bytes. Existing source/count/component bounds remain; an
oversized exact selection fails rather than dropping selected notes. These are
input policies, not token, cost or latency guarantees. New optional transcript
history is not enabled or combined with this mode.

The shared synthetic fixture in `scripts/fixtures/selected-snapshot-input.json`
is also consumed by the separately based JS validator's tests. Native tests
cover exact u64 strings, malformed namespace/date/source classes, Unicode and
input/frame byte boundaries. The runtime handoff tests run the serializer
inside their gated scripted worker, preserving checks of explicit approval,
source changes/removal, Stop/revoke, held evidence and no rollback. Execution
results belong to the exact reviewed commit; adding tests alone is not a pass.

When the v1 helpers were added, the next blocker was to explicitly align and review the real API broker/request-builder
ancestry, then review the input policy, prompt identity, data disclosure and
source/citation validation before any activation assignment. The JS API
contract is a separate change on a distinct source baseline. No real account,
provider effectiveness, native IPC delivery, latency or listening outcome is
established by these inert helpers. Granola identity/refresh/account acceptance
and Tactiq source mapping remain open. See [the processing handoff](selected-context-handoff.md).

Selected-mode strings reject Unicode Cc controls except LF/TAB in text,
titles, names and cue metadata; IDs reject all Cc. Invalid content is rejected
atomically, never sanitized. Shared LF/TAB/astral positive and
CR/U+0001/DEL/C1 negative fixtures distinguish real Request construction
(metadata) from new serializer rejection (source text). Legacy validators
are unchanged.
