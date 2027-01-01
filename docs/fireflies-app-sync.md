# Fireflies app-owned archive sync

This slice registers a native Fireflies host and main-window-only commands on top
of the [supported adapter](fireflies-integration.md) and
[shared catalog](integration-catalog.md). Settings → Integrations and Meetings →
Imported context use it ([UX record](context-integrations-ux.md)). It does not
select archive content for cues, grant model access, or write anything to
Fireflies. No account or installed-app acceptance has been performed.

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
`fireflies_sync_now`, `fireflies_pause_sync`, `fireflies_disconnect`,
`fireflies_catalog_list` and `fireflies_body_read` require the main window. Events `fireflies:status_changed`
and `fireflies:catalog_changed` target only main. `fireflies:catalog_changed`
emits only `{ lifetime, revision }` derived from the already-captured status
snapshot as a content-free invalidation and ordering signal. The companion
receives neither credentials nor archive data.

Aging outside Last30 does not delete a retained record or change its last-observed
time. Last30 filters transcript creation, not meeting dates. Scan success must
not make an omitted/aged-out record look refreshed. Archive retention does not
approve any provider context. Transcript reads, editing or deleting single
entries, and reviewed cue projection remain separate work.

## Deleting the local archive

`fireflies_delete_local_archive` (main window only) deletes every locally stored
Fireflies meeting after the person confirms in Settings → Integrations. The
confirmation names the count; says that transcripts, summaries, speakers,
meeting details and local summary edits on this computer go, including meetings
kept from an earlier account or scope; that nothing is deleted at Fireflies;
that a running scan is stopped first; that the connection and saved key stay
(Disconnect removes the key); that TalkQTE made no Prior-context, saved-meeting
or export copies; and that backups may still hold copies.

- **What is removed.** Every catalog folder under `integrations/fireflies/`
  (each named by the SHA-256 digest of a scope, so earlier scopes go too): the
  catalog with all meeting content, any unfinished catalog write, and the
  catalog lock. Only names of that exact form are touched, and symlinks are not
  followed. On Unix the parent folder is flushed afterwards so the removal
  survives a crash.
- **What stays.** `connection.json` (retained scope with the account ID,
  whether a key is saved, and the conservative provider retry deadline, which
  stays binding) and the Keychain key. The retained scope's catalog is reopened
  empty, so the listing shows no meetings and a later explicit scan can import
  again.
- **Fencing.** Deletion is refused (`busy`) while a page, a setup or another
  deletion is in flight; the page releases within the adapter's 30-second
  timeout. Otherwise it acts as Stop in the same lock transaction: the
  generation advances, opt-in clears, the open catalog is dropped (releasing its
  lock), `busy` is held so no page, setup or scan can start, and summary reads
  are fenced (`bodyReadFence`). It then advances the revision once more when it
  settles.
- **Failure.** If any file cannot be removed, the command fails with
  `deleteIncomplete` and `Status.deleteFailures` names the kinds left behind
  (`meetingContent`, `unfinishedWrite`, `lockFile`, `otherFile`,
  `archiveFolder`, `durability`, `catalogReopen`), never paths or content. The
  reopened catalog lists whatever truly remains, and Settings shows the failure
  with **Try deleting again** until a deletion completes.
- **Limits.** Files are unlinked, not securely erased; Time Machine and other
  backups, and the file system's own free-space reuse, are outside the app's
  reach. Deleting one meeting from Meetings → Imported context is not built.

## Explicit summary reads

A scan already stores each record's transcript, summary, speakers and meeting
information in the local archive; `fireflies_catalog_list` deliberately returns
none of that text. `fireflies_body_read(request)` is the one way to see a stored
body, and it is limited to the **summary** of **one** record the person selected:

- **Explicit and scoped.** Meetings → Imported context shows, before anything is
  read, which meeting and source revision, which retained account scope, that
  only the summary (and the person's local summary edit, if any) is read and not
  the transcript, the size limit, and that nothing goes to Fireflies, Prior
  context or a cue model. The read starts only when the person confirms. The
  request names the host `lifetime`, the `afterRevision` the person was looking
  at, the exact retained `scope`, the `sourceId` and the listed `entryRevision`,
  and `part: "summary"`; any other part is refused when the request is decoded.
- **Local only.** The host reads the copy that sync already saved. It sends no
  Fireflies request, reads no credential, does not advance `revision`, and works
  while paused or disconnected, because retained copies stay readable.
- **Bounded.** At most 20,000 characters are returned across the local summary
  edit (first) and the provider summary sections, cut on character boundaries.
  The reply reports returned and stored character counts and whether it was cut.
  Returned sections are overview, short summary, action items, outline,
  shorthand bullets, bullet gist, gist, short overview, notes, topics discussed,
  keywords and meeting type; transcript chapters and other fields are not.
- **Fenced.** `Status.bodyReadFence` is the revision of the latest Stop,
  Disconnect, setup or authorization refusal. The host refuses (`cancelled`) a
  read whose `afterRevision` is older than the fence, newer than the host has
  reached, or from another `lifetime`. Text is copied out under the state lock,
  shaped outside it, and checked again before it is returned: a Stop, Disconnect
  or setup in between, or a newer sync of the record (`stalePage`), retires the
  result. A withdrawn record is refused as `withheld`; an unknown one as
  `notFound`. The view also discards a pending read's reply when the person
  cancels, a status arrives with a newer fence, the scope changes, or the host
  `lifetime` changes, and it hides a shown summary once the list reloads a newer
  revision of that record.
- **Not stored again, logged or shared.** The text stays in that view's memory
  until hidden or the view closes; the read makes no new copy, is not emitted as
  an event, and is not added to Prior context or sent to a cue model. Errors are
  the host's fixed messages, and the host types print counts only when
  formatted for debugging.

Transcript reads need a separate decision (plan entitlement, size and what the
person is shown first); this slice does not offer them.

## Acceptance

Fictional key stores, sessions and blocked worker calls cover setup without import,
paused restart without key access, one-shot pagination, account mismatch,
metadata redaction/scope/pagination, separate scoped catalogs, credential removal,
setup/disconnect cancellation, late quota persistence and paused-page retirement.
Summary-read tests cover the selected-summary-only reply without network, key or
revision change, the character bound, fencing after Stop and Disconnect, late
and out-of-order results, withdrawn records, refused transcript parts and
error/debug redaction; browser tests use a fictional fake host for the
disclosure, reading, read, failed, cancelled and retired states.
The command guard rejects companion/overlay/companion windows. Native validation uses
hosted PR checks; no local Cargo or real account calls were used during development.

Deletion tests cover removal of every scope's catalog with the connection, key
and unrelated files (including a look-alike folder, a symlink and a sibling
folder) left alone; refusal during a page or setup in flight; a stopped scan and
a summary read admitted before deletion that cannot bring content back; a
partial failure reported with its kinds and a retry that completes it; and a
deletion while disconnected. Browser tests cover the confirmation, cancel, a
refused deletion, partial failure and retry, the empty library afterwards and a
pending summary read retired by deletion.

Next acceptance: read a stored summary and delete the local archive in the
installed app with one separately authorized account, validate native Keychain refusal/recovery and one
separately authorized account's entitlement/history. Test installed Stop/restart
behavior and privacy before claiming continual import is supported. Outbound
Knowledge Base/MCP options and embedded presentation remain separate, unbuilt
capabilities described in the adapter guide.

## In brief

**Fireflies integration in development.** Native setup and scoped archive-sync commands with macOS Keychain storage, metadata-only listing, **Settings → Integrations**, and **Meetings → Imported context** are wired. Search matches titles on the current page only; filters also apply only to that page. Transcript, summary and note text are not searched. Changes received while browsing retire pending reads; an account/scope change clears the old listing and offers a reload. Stop or Disconnect retires pending setup replies; late rate limits still apply. Archive import grants no model access, and live Fireflies account and native macOS acceptance remain pending. [Implementation and limits](fireflies-app-sync.md) · [Integration UX](context-integrations-ux.md).
