# Granola & Fireflies Context Integrations — UX & Shared Contract Design

Status: **Partially implemented.** The Fireflies host, opt-in scheduler, metadata Settings/Meetings mount, an explicit read of one selected meeting's stored summary and confirmed deletion of the whole local Fireflies archive are built; real-account and native acceptance remain open. Production search matches titles on the current page only, and filters apply only to that page. Transcript, summary and note text are not searched. Granola continual sync, imported transcript viewing, imported-body editing/deletion, imported-summary regeneration, outbound writeback and embedded vendor-app display remain unbuilt or unverified. All fixtures and specimens use fictional data.

Rendered Direction C specimens: [context-integrations.html](brand/context-integrations.html).

## 1. Two Directions and Four Independent Capabilities

Inbound context importing does **not** establish two-way completion. TalkQTE tracks four separate capabilities with explicit boundaries:

1. **Inbound Continual Context Archive (Direction 1)** — Opt-in, stoppable sync of canonical deduplicated meetings from Granola and Fireflies into a dated, searchable local archive, prioritizing full transcripts alongside summaries. **Never sent to a cue model automatically.**
2. **Local Summary Editing & Transcript-Grounded Regeneration (Local Layer)** — Preserves provider original summaries verbatim, supports a distinct local editable summary revision that sync never clobbers, and specifies explicit pre-reviewed regeneration strictly from stored full transcripts. **Never writes back to providers silently.**
3. **Outbound Selected-Cue Sharing into Vendor Knowledge Base / Workflow (Direction 2A · Designed, not built)** — Explicitly reviewed export/append/source-linking of selected TalkQTE cues into Granola or Fireflies, always labeled as suggestions with provenance and status—never silently becoming meeting facts, commitments, or decisions.
4. **Embedded Live Cue Display Inside Vendor Apps (Direction 2B · Designed, not built · Unverified)** — Separate from both TalkQTE's standalone floating companion and knowledge-base writeback; strictly ephemeral with zero silent writeback into the host meeting record.

## 2. Three-Tier Inbound Data Separation

- **Layer 1 · Local Context Archive:** One canonical `Entry` per full 5-tuple `(provider, accountId, workspaceId, accessScope, sourceId)` (`catalogEntryKey` in `src/lib/integrationCatalog.ts`) holding full available source components (`Full transcript`, `Summary`, `Private notes`, etc.). Records from different accounts, workspaces, or access scopes with the same `sourceId` never collide. Searchable locally even when offline or disconnected.
- **Layer 2 · Session Prior Context:** Small bounded selection attached to the active meeting in Notebook → Prior context. Items marked `available: false` (provider-reported unavailable/withdrawn) stay locally inspectable until deleted, but are ineligible for Prior context or cues.
- **Layer 3 · Approved Cue Processing:** Existing separate **Cue processing → Review processing** exact-snapshot approval remains required before Anthropic, OpenAI, or Gemini receives any prior context. Automatic sync never widens model approval.

## 3. Shared Catalog Contract Alignment (`integration_catalog.rs` v1 · PR #499 `2fc7520`, PR #501 `c8df53a`, & PR #503 `e8a5a56`)

Aligned with the final backend heads of the shared catalog (`2fc7520`, PR #499), the Fireflies adapter (`c8df53a`, PR #501), and the registered 7-command Fireflies native host slice (`e8a5a56`, PR #503):

- **Bounded 7-command Fireflies host DTO (`firefliesHostStatusToProviderSnapshot` & `firefliesListingToEntryViews`):** Maps `fireflies_status`, `fireflies_connect(apiKey: string | null, selection, dateWindow)`, `fireflies_set_auto_sync`, `fireflies_sync_now`, `fireflies_pause_sync` (pause IS Stop — no separate `stop_scan`), `fireflies_disconnect`, metadata-only `fireflies_catalog_list(scope, offset, limit, snapshot)`, and the explicit `fireflies_body_read(request)` for one selected record's stored summary (see below). Preserves `credentialVerified` separately from `keyState === 'saved'` (restart stays paused with zero credential reads until explicit reconnect), merges cross-scope `retryNotBeforeMs`, restricts credentials to macOS Keychain in the first slice, and keeps unbuilt transcript-read, local-summary-edit, and delete-local-archive controls visibly unavailable. `backendActivated: true` means registered native wiring exists only, never accepted UI or auto-activation.

### Provider Sync Status

| Field | Type | UI Presentation |
| --- | --- | --- |
| `state` | `'paused' \| 'ready' \| 'fetching' \| 'backoff' \| 'reconnectRequired' \| 'disconnected' \| 'failed'` | Distinct Direction C monochrome / amber-ink / danger status chip + recovery action. |
| `retainedCount` | `number` | Tabular mono count of canonical meetings stored locally (persists across disconnect). |
| `unavailableCount` | `number` | Count of locally retained meetings marked unavailable/withdrawn by the provider. |
| `lastScanAtMs` | `number \| null` | Device local clock of last completed accessible scan (kept strictly separate from per-entry `fetchedAtMs`). |
| `nextAttemptAtMs` | `number \| null` | Next scheduled attempt or persisted `Retry-After` deadline (`retryNotBeforeMs` survives Stop, Disconnect, re-enable, and restart, including late rate limits on cancelled in-flight requests). |
| `coverage` | `string[]` | Explicit partial-coverage disclosures; UI never claims complete history. Settings → Integrations and Meetings → Imported context show each as the same sentence and never the code. |
| `pagesInScan` | `number` | Visible resumable page progress while `state === 'fetching'`. |

### Canonical Archived Entry

| Field | Type | UI Presentation |
| --- | --- | --- |
| `source.sourceId`, `source.title` | `string` | Canonical meeting identity scoped by full 5-tuple `(provider, accountId, workspaceId, accessScope, sourceId)` — never duplicated across summary/transcript components and never colliding across accounts or workspaces. |
| `source.meetingDate` | `string \| null` | ISO 8601 string retaining timezone offset when known. **Absent = explicitly shown as `Unknown meeting date`.** |
| `source.dateBasis` | `string \| null` | Provenance of `meetingDate` (e.g. `meeting_at`). **Never populated from `providerCreatedAtMs`.** |
| `source.providerCreatedAtMs` | `number \| null` | Shown strictly separately (e.g. Fireflies `Transcript created`), never substituted for `meetingDate`. |
| `source.providerUpdatedAtMs` | `number \| null` | Provider's modification time for revision ordering. |
| `importedAtMs`, `fetchedAtMs` | `number` | Local device timestamps for first import and per-entry last observation (preserved across rolling-window aging so newer provider scans never mislabel older retained entries as refreshed). |
| `revision` | `number` | Monotonic source revision (`u64`). |
| `available` | `boolean` | `false` = provider reported unavailable/withdrawn; retained locally as ineligible. Omissions never delete local copies. |
| `source.components` | `{ kind: string; text: string }[]` | Separate Full transcript, Summary, Private notes, etc. on the single canonical record. Omitted components as well as empty strings and empty/null JSON placeholders (`""`, `"[]"`, `"{}"`, `"null"`) preserve previously stored nonempty bytes with `retainedComponentsNotConfirmed` (`2fc7520`) — authoritative per-component deletion is not implemented. |
| `source.coverage` | `string[]` | Per-entry partial coverage reasons (e.g. plan-limited transcript, `retainedComponentsNotConfirmed`, excluded AI Apps/media). |
| `localSummary` | `string \| null` | Optional local edited summary overlay (v1 first slice). Sync never overwrites it. |
| `localSummaryRevision` | `number` | Monotonic local summary revision (`u64`). Edits check **both** expected `revision` and `localSummaryRevision`; revert clears `localSummary` and increments `localSummaryRevision`. |

## 4. Provider-Specific Honest Disclosures

### Granola
- **Auth & binding:** Browser OAuth 2.0 PKCE via Streamable HTTP MCP (`https://mcp.granola.ai/mcp`). Continual sync requires verified active workspace binding; workspace mismatch halts closed (`reconnectRequired`).
- **Window vs transcript entitlement (kept strictly distinct):** Initial `Last 30 days` window is acceptable for first useful slice; paid plans may expose wider history. On Basic, Granola MCP covers personal/public notes and summaries from the last 30 days and **excludes transcript tools**. Missing transcripts are labeled explicitly (`Transcript plan-limited`) and never substituted with summaries; TalkQTE never initiates plan upgrades.
- **Official manual CSV export (not yet built):** Granola documents a manual CSV export covering a user's own summarized non-deleted notes + transcripts across full history even on Basic (>30 days; default on for Basic/Business, Enterprise admin-controlled; emailed within hours, link valid 24h, 1 export/24h). Because no stable CSV ID/column schema is verified yet, a TalkQTE CSV importer is **Designed, not built** and cannot claim deduplication against MCP entries.

### Fireflies
- **Auth & binding:** GraphQL API key (Bearer token), bound to key owner `user { user_id }`. First backend slice retains the key in zeroized process memory only; OS Keychain persistence and production UI activation are **Designed, not built**.
- **Scope & creation-date window (`2abead0`):** No stable team/workspace ID verified in reviewed schema. Scope is explicitly **Account API view** with an explicit window selected at connect (`ownedMeetings:last30CreationDays`, `allAccessibleMeetings:last30CreationDays`, `ownedMeetings:allAvailableCreationDates`, or `allAccessibleMeetings:allAvailableCreationDates`) and included in catalog identity so scopes never widen silently.
- **Dating & window honesty:** Fireflies' `date` field is documented transcript creation epoch ms, not meeting start (`providerCreationDateNotMeetingDate`). `meetingDate` and timezone stay explicitly **Unknown**, while `providerCreatedAtMs` displays as `Transcript created`. The 30-day window (`last30TranscriptCreationDaysNotMeetingDays`) is acquisition by transcript creation date—labeled **"Records created in last 30 days"** (NEVER "Meetings in last 30 days")—not deletion or a complete lifetime archive. Aged-out records retain full components, local edits, and their older per-entry `fetchedAtMs`, shown strictly separately from the provider's latest scan timestamp (`status.lastScanAtMs`) so a newer scan never mislabels aged-out records as refreshed or confirmed accessible.
- **Structured components & rate limits (`fafe77a`):** Preserves complete structured fields in `transcriptJson`, `summaryJson`, `speakersJson`, `meetingInfoJson`, and `providerDateString`; the UI explicitly decodes and validates structured JSON components rather than treating raw JSON blindly as plain-text transcript. No `privateNotes` field exists; AI App outputs, custom summary sections, media, and in-progress live records are excluded (`appOutputsAndCustomSummarySectionsNotImported`, `mediaNotImported`, `liveRecordsDeferred`). Rate limits: Free 30/min & 500/day; Pro 60/min & 5,000/day; Business/Enterprise pooled—honors `Retry-After` unchanged including multi-hour daily waits.

## 5. Editable Summaries & Transcript-Grounded Regeneration

- **Preserved source version:** Provider original summary stays immutable in `source.components` at `Entry.revision`.
- **Local editable summary:** Stored in `localSummary` with `localSummaryRevision`. Editing requires matching both expected `Entry.revision` and `localSummaryRevision`. Sync updates never clobber `localSummary`; when a newer provider summary arrives, the UI alerts the user non-destructively so they can compare or revert.
- **Revert:** Clears `localSummary` and increments `localSummaryRevision`, retiring any late draft bound to earlier revisions.
- **Regenerated summary draft (Designed, not built):** Requires a stored **Full transcript** (explicitly disabled when transcript is missing or plan-limited—never pretending a summary-only rewrite used a full transcript). Requires explicit pre-send review disclosing model, provider, exact transcript revision scope, and worst-case cost ceiling; outputs verbatim transcript citations; presents review-before-replace comparison; cancels/retires on any local edit, revert, delete, or source transcript change. Zero silent writeback to providers.

## 6. Outbound Selected Cues & Embedded Display (Designed, Not Built)

- **Selected-cue export / writeback / source linking:** User selects specific cue(s) and destination, reviews exact outbound payload labeled `TalkQTE suggestion` with status (e.g. `Shown · Held`), provenance, and stable `cueDedupId`, and confirms.
  - **Granola:** Paid private-notes append tool exists, but structured schema and idempotency are unverified (disclosed as append-only until verified).
  - **Fireflies:** Official **AskFred Custom MCP Connector** supports remote custom tools via OAuth 2.0 or API key with explicit user permission toggles and instant disconnect (pull/tool-based exposure of selected suggestions; no live push renderer guarantee).
- **Embedded live cue display:** Separately tracked unverified capability for both Granola and Fireflies. Not equivalent to TalkQTE's standalone macOS floating companion; requires a documented non-focus-stealing vendor UI surface and guaranteed ephemeral lifecycle with zero silent writeback.

## 7. Disconnect vs Delete Local Archive

- **Disconnect** stops sync, retires credentials, and preserves all local copies (including local summary edits). No combined default deletion. Its question opens right under the provider's name and buttons, with the focus on **Cancel**.
- **Delete local archive** (single meeting or all entries for a provider) is a separate explicit action behind an inline confirmation banner (`--danger-surface` / `--danger` all-round border).
- **Built for Fireflies (whole archive only):** Settings → Integrations offers **Delete local Fireflies archive…** when the host supports it. The confirmation lists what goes (every stored transcript, summary, speakers, meeting details and local summary edit, earlier scopes included), what does not (nothing at Fireflies; the connection and Keychain key stay; no Prior-context, saved-meeting or export copies exist; backups may keep copies), and that a running scan stops first. **Deleting…** disables the controls; success shows the count removed; a refusal shows the host message; a partial deletion shows which kinds of file remain and **Try deleting again**, and the card keeps the true remaining count. Disconnect's confirmation now says it removes the Keychain key without revoking it at Fireflies and keeps the meetings until they are deleted. Single-meeting deletion in Meetings → Imported context remains unbuilt ([host contract](fireflies-app-sync.md#deleting-the-local-archive)).

## 8. Mounted Production Slice & Isolation Plan

- **Settings → Integrations** (`IntegrationsSettingsSection.tsx`) and **Meetings → Imported context** (`ImportedContextView.tsx`, with a quiet **Browse imported context** link from Notebook → Prior context) mount cleanly in `src/App.tsx` with zero edits to `FloatingQuestion`, `src/components/MeetingHistory.tsx`, `src/styles.css`, `src/lib/types.ts`, or `scripts/check-one-sided-borders.mjs`.
- **Wired Fireflies commands only (`src/lib/firefliesHost.ts`):** Wires only the 7 implemented PR #503 (`e8a5a56`) commands (`fireflies_status`, `fireflies_connect`, `fireflies_set_auto_sync`, `fireflies_sync_now`, `fireflies_pause_sync`, `fireflies_disconnect`, metadata-only `fireflies_catalog_list` with snapshot pagination) and main-window events (`fireflies:status_changed`, `fireflies:catalog_changed`).
- **Preserved unbuilt gates:** Granola continual sync stays explicitly disabled pending verified workspace binding; Fireflies transcript reads, local summary edit/revert IPC, single-meeting deletion, transcript-grounded regeneration, outbound cues, and embedded display remain visibly unavailable / **Designed, not built**; restart stays paused with zero automatic credential reads until explicit reconnect.

### Nothing to list

With no Fireflies account connected, **Meetings → Imported context** says one thing under its title: that it is checking, that no meetings have been imported from Fireflies yet, or that imported meetings are unavailable right now (the desktop part did not answer, as in a lab run or the browser preview). When the check itself fails, only the alert speaks. A connected account with nothing stored says so in the list instead of suggesting a search be cleared. Notes brought in from Granola go to **Prior context**, never here.

### Metadata read retirement

The production listing subscribes before its first status read. Received status
and catalog events retire pending reads, and leaving the view retires its read
ownership. An account/workspace/acquisition-scope change clears the old rows;
a same-scope disconnect retains the archive. A retired success or failure cannot
replace newer rows, erase a reload notice, or unlock a newer read. Reload remains
explicit and uses only the existing metadata commands.

### Host lifetime and monotonic revision ordering

Both **Settings → Integrations** and **Meetings → Imported context** subscribe
to `fireflies:status_changed` (and `fireflies:catalog_changed` in Imported
context) before reading their initial baseline `fireflies_status()`. When the
host includes `lifetime` and a monotonic JS-safe `revision` on `Status`,
`Listing`, and `fireflies:catalog_changed` receipts, both views discard strictly
older revisions in the same lifetime so out-of-order events or late command/read
replies cannot roll back newer state, clear listings, or cancel newer reads. An
unexpected `lifetime` is treated as a reload boundary rather than silent
adoption (Settings reloads an authoritative baseline; Imported context clears
stale rows and prompts explicit **Reload from page 1**). Action sequences and
mount ownership isolate late command failures from newer operations.

**Stored summary read (Meetings → Imported context).** The selected meeting's
Summary box offers **Read stored summary…**. It first shows the scope: this
meeting and source revision, the retained Fireflies scope, summary and local edit
only (not the transcript), at most 20,000 characters, and no request to
Fireflies, Prior context or a cue model. **Read summary** starts it; while
reading, **Cancel read** retires it. A read shows the local summary edit and the
provider sections separately, with returned and stored character counts and
whether it was cut. A failure keeps the host's fixed message and offers **Try
again…**, or **Refresh list** when the record changed or left the archive. A
read that Stop, Disconnect, setup, a host restart or Cancel overtakes is
retired: its late reply is never shown, and **Read again…** starts a newer one.
Browser tests use a fictional fake host (Chromium and WebKit); real-account,
native webview, and installed summary-read acceptance remain separate open gates.
