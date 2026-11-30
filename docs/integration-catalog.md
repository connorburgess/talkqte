# Durable integration catalog boundary

Status: backend foundation, now used by the [Fireflies native host](fireflies-app-sync.md)
for explicitly scoped archive acquisition. Granola archive mapping remains offline
and its continual-sync binding gate remains disabled. Existing selected-note
imports remain memory-only; archive access never grants model access. Native UI
and account acceptance remain separate.

The owner requested importing available source context, prioritizing full
transcripts and retaining summaries, with a last-30-days initial window. Wider
history is a separate supported scope, not a prerequisite. Missing transcripts
must remain visible even when the chosen time window has been scanned.

## Contract and ownership

`integration_catalog.rs` owns storage and sync lifecycle. Provider adapters own
verified binding, transport and mapping. The UI renders metadata and eventually
uses narrow main-window commands. The shared catalog defines none; the Fireflies
host owns its provider-specific commands.

`Scope` contains provider, provider-supported account/workspace IDs and a stable
`access_scope` selection (including filters/window). All fields participate in
identity. A different scope cannot open or resume the same catalog. Caller-supplied
labels do not prove provider binding: adapters must verify binding before and after
requests. Granola's current MCP binding remains unsupported.

One `Entry` holds one source ID within that scope. Titles/dates never determine
identity. Summary, private notes and transcript are components of that record.
Repeated or overlapping pages upsert it, retaining the first import timestamp.
Conflicting duplicate IDs within one page fail the page. Unknown identity must
fail rather than merge similar titles. Future CSV/manual adapters must use the
same canonical provider ID or explicitly report that identity is unresolved.

`SourceRecord.meeting_date` is a validated source ISO date/RFC3339 value, retaining
its supplied offset, with `date_basis`. Unknown dates remain `None`; record creation,
provider update, local import and last accepted fetch are separate fields. UTC
instants do not prove the original meeting timezone. No local clock fills gaps.

The whole page commits atomically, with local content revisions on change. Known
older or unknown provider revisions cannot replace a known newer copy. Unversioned
sources can update by content when both versions are unknown. A response omitting
a previously retained component preserves it and adds
`retainedComponentsNotConfirmed`; retained text is not freshly confirmed evidence.
Empty strings and empty/null JSON placeholders also preserve a previously nonempty
component as unconfirmed. Authoritative per-component deletion is not implemented;
it requires a distinct provider withdrawal contract. An explicit provider withdrawal keeps the copy but marks the entry unavailable and
increments its revision. No omission, even a finished listing, proves deletion.

## Storage and lifecycle

An explicitly supplied application-data directory holds versioned `catalog.json`;
source IDs never become paths. Exclusive file locking prevents another catalog
owner from overwriting it. Writes use a new temporary file, flush and atomic
rename; rejected writes do not mutate memory. Unix permissions are 0700/0600.
The file is unencrypted. Windows ACLs and crash/power-loss recovery require native
acceptance; atomic replacement is not a power-loss durability guarantee.
Corrupt/newer/scope-mismatched files fail closed without overwriting content.

Bounds are 10,000 records, 64 MiB serialized store, 4 MiB source component text per
record, 100 records per page, 32 components and 1,000 pages per scan. Overflow
fails rather than truncating. These are local limits, never a claim that an archive
contains everything a provider stores. Storage/database scaling beyond them is a
follow-up dependency, and the UI must report the stopped/partial result.

`Sync::new` is paused, including after restart. Explicit `enable` binds a verified
scope and starts reconciliation from the first page. No cursor is persisted; pages
already committed deduplicate on replay. The host drives `begin`/`finish` outside
network locks. One request may remain outstanding after Stop/Disconnect; late
results cannot commit, and re-enabling waits for settlement. Scope changes require
reconnection. Success schedules another scan after five minutes; adapters may
restrict cadence further for provider quotas. Retry deadlines persist atomically and survive Stop, re-enable and process
restart; provider rate-limit deadlines are never shortened. Transient failures back off exponentially and stop after five failures;
authentication/unsupported failures do not automatically retry. Cursor cycles stop
without committing the repeated page. A host timeout must call Stop and eventually
settle the ticket, not start overlapping work.

Status exposes state, retained/unavailable counts, last finished accessible scan,
next attempt, pages and coverage reasons. `last_scan_at_ms` means traversal ended,
not complete provider history. `scanIncomplete` remains visible during a scan.
Provider reasons remain conservative across scans in this first slice; resetting
coverage requires a later verified reconciliation design. No raw provider error
text, account identity, credentials or meeting content appears in Status.

Disconnect and local deletion are distinct. The backend supports consuming a
standalone catalog to delete retained content; the application deletion flow and
its request fence still need wiring. No local deletion propagates to a provider.

## Summary edits and processing boundaries

Each entry has a separate `local_summary` overlay and monotonically increasing
`local_summary_revision`. Editing/reverting checks both the source entry revision
and local revision, so a stale editor cannot overwrite a newer edit or source.
Sync updates provider components without replacing local edits. Revert removes the
local overlay; it does not erase the latest provider summary. Historical provider
versions are not retained in this first format; current source provenance and local
revision are retained. UI editing is not wired yet.

Generated summary drafts remain a separate planned slice: require an available,
confirmed full transcript, exact source/transcript/local-summary revisions,
provider/model/data scope and cost review, citations, cancellation on source/edit/
delete changes, and review before replacing the local summary. Summary-only input
must never be labeled full-transcript regeneration. No model call or generation
acceptance method is added here.

The catalog has no conversion into `ContextItem`, no retrieval/model grant, and no
provider keys. Selecting bounded prior context must still use the existing exact
snapshot review. Any future projection must reconcile source/local revisions,
withdrawal and removal through `context_runtime` before allowing cues; copying
bytes into an archive does not authorize sending them to a model. Outbound selected
cue sharing is another review, described in [Granola capability review](granola-integration-capabilities.md).

## Acceptance and next blocker

Fictional Rust tests cover full-content restart/dedup, identical-title/different-ID
records, full transcript preservation under partial updates, source-date/offset
preservation, revision ordering, local edit/revert conflicts, missing/withdrawn
records, cancellation/account changes, retry deadlines/exhaustion, cursor loops,
capacity/invalid pages, disk failure, version protection and exclusive ownership.
Tests are intended for hosted native checks; no account or native acceptance is
implied. No roadmap item is checked off.

Next blocker: verify the provider's stable identity and actual response schema,
then connect the already authorized native retention/sync/review flow. Acceptance
must use fictional account content: 30-day initial scan with full transcripts when
entitled, summaries alongside them, repeated/restarted sync without duplicates,
changed/revoked access and source edits, visible coverage and no model-scope growth.
No live account or credential access was performed for this slice.

## Otter: not a catalog provider

Checked 30 November 2026 against Otter's official pages (details and links in
[note file formats](note-file-formats.md#otter-checked-30-november-2026) and
[live input options](live-input-options.md#otter-fathom-and-tldv)). Otter is
not in `ProviderId` (`src/lib/integrationCatalog.ts`) and has no adapter, because
no documented access path fits the people TalkQTE serves without an account check:

- The Public API (beta) and workspace webhooks are Enterprise only. The API
  lists conversations with a cursor and returns one conversation's transcript,
  action items, insights and outline; webhooks report `conversation.completed`
  and `conversation.shared`, are created by workspace admins, and need a public
  HTTPS receiver that a desktop app does not have. A Fireflies-style archive sync
  would therefore poll the API with a person's own Enterprise key.
- The Otter MCP server (`https://mcp.otter.ai/mcp`, OAuth, tools to get user
  info, search and fetch) is listed among Basic features on the pricing page, so
  it is the only documented route for Basic, Pro and Business. Whether a custom
  desktop client may register, what `fetch` returns, its limits and whether a
  conversation ID is stable across calls are not documented.

Until an account check answers those questions, Otter notes come in as files
through the selected-note chooser, labeled **From a file**. Stable identity
for a future adapter would be Otter's conversation ID, never a title or date.
