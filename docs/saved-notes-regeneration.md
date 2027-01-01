# Saved meeting notes regeneration boundary

In **Meetings**, **Review regeneration** prepares a request without sending. For
a meeting that has no meeting notes yet, the section is **Generate meeting
notes** and its buttons are **Review request** and **Save notes**; the request and
its limits are the same.
Review its saved ID/revision, title, whole available transcript count, optional
written notes, provider/model/destination, serialized request size and estimates.
**Send reviewed request** sends only that frozen scope. If the chosen notes model was retired, it stays off until you keep the model that replaces it. There is no automatic
send, refreshed-plan resend, provider fallback or repair call.

Generation leaves the existing summary unchanged. Inspect its cited sources,
edit the draft if needed, and explicitly **Replace saved notes**, or discard it.
Edited wording is not citation-validated. Known capture truncation refuses the
request; legacy absence means unknown completeness, never a complete meeting.
Local saved-summary editing and Revert remain available as described in
[saved meetings](meeting-history.md).

The first boundary shares one process-local notes allowance between an ended
notebook and the saved ID created from it. Keep captures the source and account
in the same Rust runtime snapshot. Manual Keep, automatic Keep and the ended
companion's Keep use the same publication fence: the store mutation lock is
acquired before the saved account registry, and the association is established
before a saved reader can observe the committed index. No counters are copied.
Repeated opens and metadata revisions cannot create another allowance. Deleted
ID associations remain until process exit; the registry refuses a new
association at its 1,000-ID limit without evicting an older account.

At most two sent attempts share the existing $1 worst-case reservation. A held
current request blocks a saved attempt. Settling an old operation affects only
its exact reservation, even after cancellation or engine replacement. Unknown
transport outcomes retain the worst-case reservation; only a confirmed unsent
outcome releases it. Unpriced first current requests retain their existing
behavior and block further attempts; saved regeneration requires known
pricing. This is process-local accounting, not an account bill or lifetime
historical spending guarantee. Restart starts a new process-local allowance.

Keep prepares both content and index writes before attempting canonical commits.
The index rename publishes the record. Failure before any canonical attempt can
roll back a new provisional association. After an attempted commit or panic,
conservative retention/poison prevents allocating a replacement allowance. A
failed index commit can leave a canonical file and is not a crash-atomic
transaction. Existing native persistence/recovery gates remain open.

Request bounds and conservative estimates count the actual serialized provider
body, including JSON escaping and schema, before key access. Optional saved
truncation metadata records known capture loss; old files without it have
unknown completeness. The flow says **whole available saved
transcript**, refuse known truncation and oversized sources, and never silently
send a tail. Prior summaries, imported notes, Q&A, other meetings and Calendar
content are not transcript evidence. Lines still marked as likely echoes are
left out, as cues and the live list leave them out during the meeting; a line
kept with **It was me** is sent as the person's, and citations keep the saved
line positions (PR #700, `src-tauri/src/saved_meeting_notes/lifecycle.rs`).

Navigation (including opening Settings), source mutation/deletion or cancellation
retires the frozen ticket/draft. Requests and replacement also require the current
provider/model to match the reviewed target; this is target matching, not a claim
of permanently detecting an external A → B → A settings change. A late response settles only its original
reservation; credential rejection applies only behind the matching source and
operation guards, with an immutable app-managed credential revision. External
Keychain changes are outside that receipt guarantee. No key read or transport
runs under the store/registry lock. Replacement holds Store → registry through
its bounded disk commit; other saved-source operations can wait for that write.

The original kept summary stays separate from the effective replacement. It may
already have been edited before Keep, so it is not described as a pristine
provider original. Regeneration provenance records provider/model, source
revision and the checked generated Markdown separately from the person-reviewed
replacement. Later edits are explicitly not citation-validated. A failed final
index write can mean the notes file committed: reopen to check the saved revision
instead of assuming rollback. A failed replacement retains the local draft. If the saved revision is unchanged,
Replace can be retried without another provider request. Copy the draft before
reopening: navigation/reopening discards that local draft. After an ambiguous
index failure, a changed source revision refuses the old replacement ticket.
Replacement invalidates a previously reviewed export even on a failed/ambiguous
mutation; review fresh Markdown before choosing a destination.

Next acceptance: exact hosted native transport/accounting/persistence checks and
fictional browser/rendered review, then separately authorized native keyboard,
cancellation/recovery and provider request/quality acceptance. Fictional
tests establish boundary behavior, not provider accuracy, real cancellation,
native accessibility or user benefit. No provider call is authorized by this
document.
