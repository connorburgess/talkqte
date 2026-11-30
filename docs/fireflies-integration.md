# Fireflies integration

Documentation checked 29 November 2026. The follow-up [app-owned host and IPC](fireflies-app-sync.md) wires explicit native setup and scans, plus an explicit read of one selected record's stored summary from the local archive; transcript reads and account acceptance remain separate. This record separates two deliverables:
importing available meeting context into TalkQTE, and allowing Fireflies itself
to use or present selected TalkQTE cues in its knowledge base/workflow. Embedded
presentation is one separately investigated surface. Neither direction implies
the other.

## Implemented adapter slice

[The Rust adapter](../src-tauri/src/fireflies.rs) implements read-only GraphQL
account identification, bounded archive pages and individual rechecks. The follow-up
[app-owned host](fireflies-app-sync.md) provides explicit setup, macOS Keychain
storage and a scoped worker through main-window commands. A scan stores the
transcript sentences, summary, speakers and meeting information it fetched; the
host's [summary read](fireflies-app-sync.md#explicit-summary-reads) shows one
selected record's stored summary on request and does not call this adapter. The
adapter itself neither writes to Fireflies nor sends anything to a cue provider.
Its fictional transport tests are in [the adapter suite](../src-tauri/src/fireflies/tests.rs).
Their execution belongs to the reviewed commit's hosted checks; no account or
native acceptance is claimed by the source inventory.

An explicit acquisition choice selects owned meetings or all meetings accessible
to the supplied key, and separately selects the last 30 transcript-creation days
or all available creation dates. The key owner comes from the provider's `user.user_id`.
Checkpoint identity includes that account and selection, so changing either
requires a new scan. This is an account API view, not a verified team/workspace
binding. No documented stable workspace identifier was found in the reviewed
User schema. Runtime activation must preserve this distinction in its disclosure.

For the initial 30-day preference, `Last30CreationDays` sends the documented
`fromDate`/`toDate` creation filters. Both bounds are frozen in each scan's
checkpoint; a later scan advances the window. Returned creation dates are
checked against those bounds. An out-of-window or missing creation date rejects
the page instead of broadening acquisition. A 30-day checkpoint cannot resume
under the all-history selection or vice versa. This is **records created in the
last 30 days**, not proof of the last 30 days of meetings: a recently uploaded
older meeting can qualify. Existing retained records are not deleted when they
age outside the next acquisition window. Wider backfill needs its own explicit
scope and catalog choice. Last30 describes acquisition, not automatic deletion
or a complete lifetime archive. An aged-out entry keeps its full source components,
local summary edits and original per-entry `fetchedAtMs` across scans and restarts.
A successful later scan must not label that entry refreshed: the UI must show its
own last-observed time and distinguish retained archive content from records
observed in the latest scan. Scan-level success is not per-entry freshness or
confirmation that an older record remains accessible. No UI activates either scope yet.

Each call fetches at most ten records. It preserves full requested sentences,
raw text, sentence indices, speaker names/IDs, relative timing, summary fields
and meeting status metadata. It does not shorten them to the current prior-note
excerpt limit. A response over 8 MiB, missing structural fields, duplicate IDs,
unexpected shape or any GraphQL error rejects the entire page. Null components
remain explicitly unavailable. An active meeting is deferred, with its ID
reported; live captions are not archived as a complete processed transcript.

The fixed HTTPS destination uses certificate validation, no redirects and a
30-second request timeout. Keys live in a redacted, zeroizing in-memory wrapper;
response errors never carry provider text or credentials. Retirement rejects
queued calls and discards late results. Disconnect drops the retained key after
any already-running request returns. It cannot recall a sent request or revoke
the key at Fireflies. Key regeneration/removal at Fireflies is a separate action.

HTTP and GraphQL rate-limit replies yield absolute retry deadlines. A connected
adapter refuses another call before that deadline; daily waits are never shortened
to a short retry interval. There is no hidden retry or sleep. Authentication and
permission failure retire the connection. The shared sync owner must persist
backoff across restart/reconnect and schedule bounded transient retries outside
runtime locks. A recreated adapter must not evade an existing quota deadline.

## Official archive contract and limits

[Authorization](https://docs.fireflies.ai/fundamentals/authorization) documents a
user API key sent as a Bearer header to `https://api.fireflies.ai/graphql`.
This adapter uses that route; Fireflies MCP/OAuth is a different route. No
documented read-only API-key scope or programmatic key-revocation endpoint was
established here. Local read-only query selection does not narrow the key's
provider-side authority.

The [transcripts query](https://docs.fireflies.ai/graphql-api/query/transcripts)
uses `limit`/`skip`, with a maximum of 50 records per request, optional creation
date bounds and filters including `mine`. It supplies no cursor or snapshot
token. No guaranteed oldest available date, sort stability or exhaustive
historical retention was established. Page exhaustion therefore means the
accessible scan ended, not that the person's entire lifetime meeting history
was recovered. Concurrent inserts or deletions can move offsets. Repeated scans,
stable-ID deduplication and explicit incompleteness are required.

The [Transcript schema](https://docs.fireflies.ai/schema/transcript) defines
`date` as transcript creation in UTC epoch milliseconds. The adapter stores it
as `provider_created_at_ms`; it never substitutes it, import time or fetch time
for meeting start. `dateString` is retained separately. Actual meeting date and
original timezone remain unknown. No provider update timestamp is invented.
The schema distinguishes live sentences from processed postmeeting sentences.
Its AI App preview contains only five recent outputs; treating that preview as
complete would lose content.

The [Summary schema](https://docs.fireflies.ai/schema/summary) includes generated
notes, action items, summaries, topics and transcript chapters. These remain
provider-generated content, distinct from the person's own notes and actual
transcript evidence. This first slice excludes custom summary sections, AI App
outputs, media and attachments. Complete available context remains a follow-up
acceptance target, not a claim made by this bounded implementation. AI App output
backfill requires its own [paginated query](https://docs.fireflies.ai/graphql-api/query/apps).

Current [API quotas](https://docs.fireflies.ai/fundamentals/limits) are Free
30/minute and 500/day; Pro 60/minute and 5,000/day. Business and Enterprise pool
60/minute per paid seat, capped at 1,200 and 2,400 respectively, with additional
per-user bounds. Free users initially receive a 14-day Pro-rate trial. MCP and
GraphQL share quota. Daily windows reset at midnight UTC. `Retry-After` and
`X-RateLimit-Reset` are seconds; GraphQL `extensions.metadata.retryAfter` is an
epoch timestamp in milliseconds. Account entitlement and available historical
content have not been tested. Provider [storage limits](https://guide.fireflies.ai/articles/2631950139-Learn-about-transcription-credits-storage-and-rate-limits-for-meetings)
and missing/unprocessed old meetings can further limit acquisition; API plan
availability does not establish complete history.

## Continual reconciliation and catalog handoff

The [shared catalog](integration-catalog.md) owns durable storage, local
imported/checked timestamps, opt-in state and generation tickets. `fetch_ticket`
maps a scoped adapter page into that catalog's transaction. Records commit
atomically; the in-memory offset advances only after success. Restart begins a
fresh scan and deduplicates retained IDs rather than claiming a durable provider
cursor. Rate-limit deadlines persist across disconnect and restart.
The adapter's source ID plus account and acquisition scope form identity. Repeated
observations reconcile content under that identity; changed text must invalidate
an approved cue snapshot rather than silently widening it. Because this endpoint
does not expose a revision, a later local fetch is an observation, not proof of a
newer provider revision. Serial page/recheck work prevents local reply reordering;
provider consistency remains unverified.

Catalog component kinds are `transcriptJson`, `summaryJson`, `speakersJson`,
`meetingInfoJson` and `providerDateString`. Structured JSON retains source
sentence IDs/timing and summary sections without lossy flattening. A later cue
selection or regeneration adapter must explicitly decode and validate the
appropriate component; it must not treat JSON as already approved prompt text.
The provider summary remains separate from the catalog's editable local summary
overlay. Sync updates the original provider component without replacing local
edits. Regeneration remains unimplemented: its reviewed draft must bind source,
full-transcript and local-summary revisions, model/data/cost approval and
citations, with review before replacement and original/revert preserved. Missing
transcripts cannot be presented as full-transcript regeneration. Neither local
editing nor regeneration authorizes provider writeback.

Never delete by omission. A null detail result, `object_not_found`, forbidden
result or failed recheck cannot distinguish deletion from lost access. Retain
the local copy with unavailable/not-verified state and exclude it from newly
approved context until reconciled. Owned-only and 30-day direct-ID refresh is
refused because the detail query does not carry these filters; those scopes use
filtered repeat scans. User removal and stop/disconnect must retire outstanding
tickets so a late page cannot recreate a removed copy. The host's
[local archive deletion](fireflies-app-sync.md#deleting-the-local-archive)
removes every stored meeting at once and is refused while a page is in flight;
removing one record is not built.

[Webhooks V2](https://docs.fireflies.ai/graphql-api/webhooks-v2) supports
transcribed, summarized and bot-joined events. Optional resend-on-change delivers
transcript/summary edits. `reprocessed_at` orders changes; the delivery timestamp
changes on retries and must not be used as the source revision. Webhooks normally
cover owned meetings, with Enterprise Super Admin escalation. They require an
HTTPS receiver and support HMAC-SHA256 over the raw body. No deletion event is
listed in the reviewed event table. This desktop adapter creates no receiver or
webhook registration. Adding a relay needs a separate data/operating boundary,
signature verification, replay handling and scope checks.

The full local archive is separate from bounded provider context. Importing it
grants no model access. A later catalog selection must prepare exact, bounded,
source-labelled snapshots for the existing explicit processing review; never
serialize the whole archive into a cue request. Preserve removal, revision,
revocation and session guards. The adapter does not modify `ContextItem`, Ask,
the engine, or existing processing grants.

## Live transcript input is separate

The official [Realtime overview](https://docs.fireflies.ai/realtime-api/overview)
still labels the stream beta. The [connection guide](https://docs.fireflies.ai/realtime-api/getting-started)
uses Socket.IO at `wss://api.fireflies.ai`, path `/ws/realtime`, with a Bearer
token and transcript ID; active-meeting discovery is documented. The
[event schema](https://docs.fireflies.ai/realtime-api/event-schema) reuses a
`chunk_id` for revisions and supplies relative seconds. It documents no final
flag, replay cursor or ordered revision counter. Reviewed pages do not establish
Realtime-specific quotas/entitlement, reconnect replay, latency, or which
bot-free captures are available to API clients. No stream is implemented here.
Any future live adapter needs an explicit session/source grant, clock mapping,
revision/withdrawal behavior and measured loss/reconnect acceptance.

## Fireflies using or presenting TalkQTE cues

Two documented outbound candidates merit a separately reviewed implementation:

- [Knowledge Base file import](https://guide.fireflies.ai/articles/9542340703-setting-up-your-knowledge-base-for-live-suggestions)
  supports Markdown/TXT and other formats, up to 1 MB per file, and website
  crawling. Users can create a named knowledge base, upload replacement files
  and delete old files. Sales Assist and Voice Agents can use its content. No
  public Knowledge Base create/update/delete API was found in the reviewed API
  index; the supported first path is a user-reviewed local file followed by
  manual upload, not automatic synchronization. Account access, visibility,
  ingestion results and suggestion treatment still require verification.
- [AskFred Custom MCP Connectors](https://guide.fireflies.ai/articles/7673197830-connect-a-custom-mcp-server-to-askfred)
  let Fireflies consume tools from a remote MCP server, authenticated with OAuth
  2.0 or an API key. Users control enabled connectors and tool permissions and
  can disconnect. This supports investigating a narrow read-only selected-cue
  tool in AskFred, distinct from Fireflies' inbound-data MCP server. It requires
  an approved remotely reachable service and its data/auth/retention operating
  plan; no local server is assumed reachable. The guide does not establish live
  push, automatic withdrawal, custom rendering or tool-result fidelity.

Proposed outbound acceptance contract (not implemented): a one-use review freezes
only selected cue IDs/revisions, suggestion text, source references, source dates
or unknown-date labels, generated time, and current/dismissed/expired/withdrawn
status. Display the exact file or payload and named Fireflies destination and
audience before approval. Every item says it is a TalkQTE suggestion, not an
established fact, commitment or decision. Include no unselected transcript or
archive content. A source change/removal, changed destination or expired review
invalidates approval. Repeated export uses stable cue IDs and a manifest/revision
digest; it does not pretend the manual importer supplies an idempotency key.

For manual Knowledge Base export, retain an explicit receipt of the selected
manifest and intended destination, but mark remote delivery unconfirmed until
the user verifies it. Updates require replacing the old document in Fireflies;
local deletion/disconnect does not delete a remote copy. Explain that expired or
withdrawn suggestions can remain in an already uploaded file and need removal.
For a future MCP route, serve only the approved versioned subset and current
status; revocation blocks new reads but cannot recall prior answers or caches.
No supported behavior guarantees that Fireflies treats a suggestion as a
suggestion merely because the exported file labels it; that is an acceptance
check before using real content. Source links must be valid for the destination
audience; never publish private local filesystem paths or assume local IDs resolve
inside Fireflies. No file export, remote service or writeback is enabled here.

The reviewed API index does not establish an arbitrary third-party transient
cue renderer inside Fireflies. This is a documentation finding, not proof that
no private partner surface exists. A TalkQTE overlay is not embedded integration.

Fireflies [Live Assist](https://guide.fireflies.ai/articles/7077919424-explore-the-real-time-pane-on-the-fireflies-chrome-extension)
already presents its own notes, suggestions and AskFred answers in its extension.
That end-user feature does not document a renderer API for our cues.
[Create Live Action Item](https://docs.fireflies.ai/graphql-api/mutation/create-live-action-item)
uses a prompt through Fred, consumes AI credits and is limited to ten requests
per hour. It creates meeting content, not an ephemeral TalkQTE cue; unused cues
must never be written there automatically. AI Apps output reads likewise do not
establish a custom UI extension or cue writeback.

The [Developer Program](https://docs.fireflies.ai/getting-started/developer-program)
offers integration support and a partner listing application after implementation,
with documented requirements including a SOC2 report, public setup guidance and
support contact. Partner listing is not permission or proof of an embedded UI.
No application or outreach has been sent. The concrete next question for an
authorized provider inquiry is whether a supported live surface accepts external,
short-lived, source-cited cue content with update, dismissal and expiry semantics,
and whether that differs across desktop, web and extension clients.

## Acceptance and remaining blockers

The first acceptance is hosted Rust execution of fictional transport tests for
scope-bound pagination, full text, unknown dates, quota deadlines, revoked access,
partial errors, oversize responses, edits and late disconnect, plus the catalog
bridge's page-overlap deduplication, atomic stop rejection, restart and preservation
of local summary edits, plus aged-out archive retention without false freshness. Next: validate the app-owned worker and finish the designer-owned
opt-in/disconnect/retention flow, single-record deletion, component coverage and
separately approved exact-snapshot cue selection.

Before claiming supported continual import: independently authorize and verify
one account's entitlement/history, source dates and limitations, edited and
inaccessible records, interrupted backfill, restart/reconnect, quotas, retention
and removal, without exporting content to a model. Useful cues and native
accessibility require separate acceptance. No roadmap item closes here.

Documentation review: README now identifies the development native integration
and its missing UI/account acceptance. This guide and the host guide distinguish
archive acquisition from processing approval and outbound capabilities.
