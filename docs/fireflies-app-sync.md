# Fireflies app-owned archive sync

This slice registers a native Fireflies host and main-window-only commands on top
of the [supported adapter](fireflies-integration.md) and
[shared catalog](integration-catalog.md). It does not mount the integration UI,
select archive content for cues, grant model access, or write anything to Fireflies.
No account or installed-app acceptance has been performed.

## Setup and consent

`fireflies_connect` requires explicit `selection` (`OwnedMeetings` or
`AllAccessibleMeetings`) and `dateWindow` (`Last30CreationDays` or
`AllAvailableCreationDates`). `apiKey` supplies a new key; null explicitly asks to
reuse the stored key. Both paths verify `user.user_id` using that exact credential.
A reused credential resolving to a different account is rejected. A newly supplied
key may explicitly select another account; it opens a separate catalog and cannot
inherit the old scan continuation. Connect saves the verified key and stays paused.
It makes the identity request, not an archive request.

The first credential backend is the macOS login Keychain, service
`app.talkqte.fireflies`, account `api-key`. Other platforms return unavailable
before connecting; Windows Credential Manager/Secret Service support for this
integration remains unbuilt. No plaintext or in-memory-only fallback is offered.
Credentials cross the webview once on entry, remain zeroized in Rust, and never
appear in replies, events, archive files or errors. Key presence is separate from
`credentialVerified`; saved does not mean currently authorized.

`fireflies_sync_now` opts into one complete bounded scan. `fireflies_set_auto_sync`
with enabled true opts into periodic scans while this app run remains connected.
The shared catalog controls five-minute scan spacing, retry backoff and scan/page
caps. The worker fetches one page at a time outside the state lock. Pause stops
further requests and discards pending content. An already-sent request cannot be
recalled. A request can take up to the adapter's 30-second timeout to release its
worker; setup/resume is refused while it is still finishing.

Restart restores the latest retained scope and metadata **paused**. It neither
reads a stored credential nor makes a network request. Reconnect and renewed
sync opt-in are explicit. This slice does not promise background import while
TalkQTE is quit. Lab launches do not initialize the integration.

Disconnect immediately retires authentication and pending content, then removes
the key on a blocking worker. Local copies remain readable. Key removal failure
is reported; local disconnect is not provider-side API-key revocation. Revoke a
key through Fireflies separately. A late setup cannot save a key after disconnect. Stop or Disconnect also retires
pending setup errors: a delayed authentication refusal cannot mark the current
credential rejected. The old worker still releases its busy state before another
explicit setup can begin.
Late rate limits remain binding even after Stop or disconnect. A conservative
provider cooldown is saved across scopes as well as the catalog's own deadline,
so changing acquisition scope cannot shorten an incurred quota wait.

## Private archive and IPC

Storage is resolved by Rust under app data, `integrations/fireflies`. Catalog
subdirectories use a SHA-256 digest of the verified scope; no caller-supplied path
or raw credential forms a path. Unix directories/files use owner-only permissions;
Windows inherits the app-data directory ACL (no strengthened Windows privacy
claim). Full source content remains unencrypted local data. Replacement files
support normal restart persistence, not a claimed power-loss guarantee.

Status returns an opaque per-controller `lifetime` (32 OS-random bytes as hex,
never persisted or account-derived), a monotonic JS-safe `revision` captured
atomically under the same state lock, key/store state, whether this process
verified the credential, the retained scope, opt-in state, fixed error codes,
conservative retry deadline, and catalog counts/coverage/timing. Read-only
status and listing queries do not advance `revision`. Admission capacity is
bounded below `Number.MAX_SAFE_INTEGER` with a dedicated retirement/settlement
reserve so Pause, Disconnect, key deletion, and in-flight settlements can always
complete even at the admission ceiling. Status contains no source IDs or record
bodies. `backendActivated` means native wiring exists, not that UI/account
acceptance passed.

`fireflies_catalog_list(scope, offset, limit, snapshot)` accepts only the exact
host-owned retained scope, including while disconnected. Scope input is a selector,
never authorization to open another path. Limit must be 1–100. It returns the
host `lifetime` and `revision` alongside the catalog `snapshot`, plus source
IDs/titles, meeting-date provenance, provider-created/updated and local
imported/fetched times, revision/availability, component kinds, local-summary
presence/revision and coverage. It returns no transcript/summary text. Follow-up
pages must supply the returned snapshot; a change rejects stale pagination.
The list currently exposes only the most recently connected scope; older catalogs
remain on disk and can be reopened by explicitly reconnecting that account/scope.

`fireflies_status`, `fireflies_connect`, `fireflies_set_auto_sync`,
`fireflies_sync_now`, `fireflies_pause_sync`, `fireflies_disconnect`, and
`fireflies_catalog_list` require the main window. Events `fireflies:status_changed`
and `fireflies:catalog_changed` target only main. `fireflies:catalog_changed`
emits only `{ lifetime, revision }` derived from the already-captured status
snapshot as a content-free invalidation and ordering signal. The companion
receives neither credentials nor archive data.

Aging outside Last30 does not delete a retained record or change its last-observed
time. Last30 filters transcript creation, not meeting dates. Scan success must
not make an omitted/aged-out record look refreshed. Archive retention does not
approve any provider context. Detail reads, editing/deleting entries, removing
archives, reviewed cue projection and the designer's frontend mounts remain
separate work. Until deletion controls exist, this wiring must not be presented
as a finished end-user integration.

## Acceptance

Fictional key stores, sessions and blocked worker calls cover setup without import,
paused restart without key access, one-shot pagination, account mismatch,
metadata redaction/scope/pagination, separate scoped catalogs, credential removal,
setup/disconnect cancellation, late quota persistence and paused-page retirement.
The command guard rejects companion/overlay/dock windows. Native validation uses
hosted PR checks; no local Cargo or real account calls were used during development.

Next acceptance: mount the reviewed setup/status/library flow, provide explicit
local deletion controls, validate native Keychain refusal/recovery and one
separately authorized account's entitlement/history. Test installed Stop/restart
behavior and privacy before claiming continual import is supported. Outbound
Knowledge Base/MCP options and embedded presentation remain separate, unbuilt
capabilities described in the adapter guide.
