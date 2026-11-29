# Saved meeting notes regeneration boundary

Regenerating a selected saved meeting is an implementation in progress. There
is no saved-meeting provider command or regeneration button in this change yet.
Local saved-summary editing and Revert remain available as described in
[kept meetings](meeting-history.md).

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
behavior and block further attempts; saved regeneration will require known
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
unknown completeness. The planned flow must say **whole available saved
transcript**, refuse known truncation and oversized sources, and never silently
send a tail. Prior summaries, imported notes, Q&A, other meetings and Calendar
content are not transcript evidence.

Next acceptance: hosted native accounting/publication tests, followed by the
separate frozen-source review/Send/draft/Replace command and UI. That workflow
must preserve the prior summary through failed generation or cancellation,
require a fresh explicit review after source/provider changes, and accept
credential observations only behind the same source/operation guards. Fictional
tests establish boundary behavior, not provider accuracy, real cancellation,
native accessibility or user benefit. No provider call is authorized by this
document.
