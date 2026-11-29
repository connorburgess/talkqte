# Granola integration capability review

Checked against official documentation on 29 November 2026. No account connection,
credential read, provider request, application installation or writeback was made.
Two deliverables remain separate: source context into TalkQTE; selected TalkQTE
cues into Granola's knowledge base/workflow. Embedded presentation is a third
capability, not a prerequisite for investigating reviewed writeback.

## Supported source routes

The [MCP guide](https://docs.granola.ai/help-center/sharing/integrations/mcp)
describes individual OAuth/metadata discovery and active-workspace access. Basic
limits notes to 30 days and excludes transcript/edit tools; paid plans expose
transcript tools. `get_account_info` describes account/active workspace, but the
page provides no machine-readable stable binding schema. `list_meetings` is hidden
for certain assistant clients; custom-client availability must be checked, not
replaced with invented `search_meetings` arguments. Basic `get_meetings` is limited
to 10/hour; paid tools generally allow 5/second, with exceptions. Reconnect is the
documented recovery action. Plan/admin/tool discovery and actual responses remain
account acceptance. The existing adapter stores only a session access token,
implements no refresh-token renewal, and must not claim unattended durable auth.

The [API overview](https://docs.granola.ai/introduction) documents bearer API keys,
Business/Enterprise access and personal/public/workspace scopes, including keys
that can only fetch known IDs and cannot list. Rates are scoped by user/workspace:
25-request burst, 5/second sustained. Expired/revoked keys, forbidden scopes and
inaccessible notes are distinct failures; a 404 does not prove deletion. No stable
account/workspace introspection endpoint is specified in the reviewed API index.
Do not substitute a note owner's email for the signed-in account identity.

[List notes](https://docs.granola.ai/api-reference/list-notes) offers creation filters,
`updated_after`, opaque cursor pagination and page sizes up to 30. Only notes with
generated summaries appear. `deleted_at` visibility is limited to keys with all
workspace-note access. A finished traversal therefore covers accessible summarized
notes under its filters, not an unrestricted archive. Future incremental sync must
commit its update watermark only after finishing every page, overlap the boundary,
and periodically reconcile; failed pages must not advance the watermark.

[Get note](https://docs.granola.ai/api-reference/get-note) supplies separate summary,
private-note, calendar, attendee, folder, attachment-reference and optional
transcript fields. Private notes may be null for shared/workspace-key reads;
transcript null is not proof of an empty meeting. Scheduled calendar start is
separate from note creation/edit time. The new offline mapper preserves these
available components and marks gaps. It neither downloads attachment bytes nor
claims complete content. Oversized content is refused, never silently shortened.

[Get transcript](https://docs.granola.ai/api-reference/get-transcript) supports
cursor pages of up to 100 items. Inline overflow uses this route; assembling all
pages must preserve speaker/timing metadata and detect repeats/inconsistency.
This pagination transport is not implemented in the current TalkQTE connection.
A full transcript is the priority even for an initial 30-day window; a notes-only
scan cannot claim to have met that requirement.

[CSV export](https://docs.granola.ai/help-center/sharing/exporting-notes) offers
owned summarized, nondeleted notes with transcripts and summaries, across selected
workspaces, including older Basic-plan history. Basic/Business enable export by
default; Enterprise administrators control it. The email arrives within hours,
links expire after 24 hours and exports are limited to one per 24 hours. The page
does not publish stable column/ID mapping. A fixture verified against an explicitly
provided export schema is needed before building safe canonical dedup across
CSV and API/MCP. Do not merge by title/date. No export was requested here.

[Webhooks](https://docs.granola.ai/webhooks) are Business/Enterprise notifications
that require a publicly reachable HTTPS destination and subsequent API fetches.
They introduce hosting, signature verification, event deduplication and recovery
requirements; no endpoint is registered here. They do not supply a live transcript
or establish that a local desktop can receive events while offline.

## Current bounded implementation

The manual MCP connection still reads selected recent notes. It now validates
meeting dates and no longer labels record creation or last edit as the meeting
date. An unknown date remains unknown; the existing selected-context store skips
undated Granola copies rather than inventing a date. No shared frontend changes
are made here.

`granola/archive.rs` normalizes documented REST listings and note payloads offline;
`integration_catalog.rs` stores full supplied components with scope/dedup/revision
and sync lifecycle controls. Neither adds REST transport, credentials, production
archive activation or background sync. See [catalog contract and acceptance](integration-catalog.md).

The exact current MCP blocker remains the structured field/interface that proves
a stable account plus active workspace on both sides of each request. The guide
names an account tool but does not establish that binding schema. The adapter's
`binding_supported=false` remains intentional; account email, workspace display
name or guessed parser fields are insufficient. A verified supported schema can
unblock already authorized implementation, without another generic approval gate.

## TalkQTE cues into Granola

The MCP guide above documents paid `update_private_notes` prepend/append,
`update_summary`, and provider-side summary generation. A selected cue could
therefore be explicitly appended to a chosen note's private text if its actual
schema, access and response semantics are verified. That is a supported capability
lead, not an implemented TalkQTE action or an embedded live cue surface. Templates,
recipes and [Granola Chat workflows](https://docs.granola.ai/help-center/getting-more-from-your-notes/workflows-in-chat)
do not establish a third-party embedded panel or callback for incoming live cues.
The reviewed [documentation index](https://docs.granola.ai/llms.txt) identifies no
such presentation contract; this is not proof that one cannot exist.

Proposed outbound boundary, not built:

1. Select individual cues and a verified account/workspace/note destination.
2. Review exact payload and source links. Label each as a TalkQTE suggestion,
   with its cue ID, original source/revision, creation time and status (e.g.
   proposed/dismissed), never as a meeting fact, commitment or decision.
3. Bind approval to destination, payload digest and connection generation. Store
   a local delivery ledger keyed by canonical destination plus cue ID/version.
4. Confirm successful delivery through a supported receipt/readback. If a timeout
   leaves outcome unknown, do not blindly retry append: an idempotency key or
   supported marker lookup must establish whether the cue already exists.
5. Editing/removing the local cue must not mutate the remote note silently.
   Targeted update/delete needs supported exact marker/block identity and another
   reviewed action. No whole-note replacement or delete to simulate cue removal.

No append idempotency or targeted cue-block edit/delete schema was established by
this review. Those are concrete writeback blockers. A reviewed file export may be
an alternative handoff, but the current notebook export does not implement this
selected-cue/provider-destination flow. Alongside-app overlays remain separate
from both writing knowledge and embedded presentation.

## Capability and documentation review

README and affected integration guidance reviewed; README now points to this
boundary and the unknown-date limitation. Existing historical acceptance records
are not rewritten as new account evidence. No roadmap capability is marked done.
Fictional normalization/lifecycle tests are added; hosted native results belong in
the PR. Remaining gates: stable binding and schema, real transcript entitlement,
full transcript pagination, durable auth and retention UI, exact model review,
reviewed outbound idempotency, native recovery/accessibility and useful cues.
