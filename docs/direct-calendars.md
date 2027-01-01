# Direct Google and Microsoft calendars

## Connection and scope

This connection reads selected calendars directly from Google or Microsoft. It does
not require Apple Calendar, EventKit or a macOS permission. Each account has an
opaque local ID; provider calendar IDs and event IDs are scoped by that account.
Multiple accounts remain separate even when their calendar names match. No
calendar selection is implicit after sign-in. Connecting or syncing never starts
capture, joins a meeting, sends calendar data to a model, imports prior context or
writes provider events.

Rust owns OAuth, tokens, account selection, generation/cancellation and sync.
The webview receives status and bounded calendar/event metadata only. Auth codes,
PKCE verifier, access/refresh tokens and provider response bodies never cross IPC.
Connecting opens the system browser only after an explicit action; a random-state,
S256 PKCE flow binds a loopback callback to one pending operation for at most five
minutes. Cancel, disconnect or replacement retires the operation. No embedded
browser, pasted token or automatic sign-in is used. The only client secret is
Google's Desktop-client secret, compiled in at build time because Google's token
endpoint requires it (see below); it is never logged, shown or put in an error.

Main-only commands: direct_calendar_status, direct_calendar_connect
(provider), direct_calendar_cancel_connect, direct_calendar_select(accountId,
calendarIds), direct_calendar_sync(accountId), direct_calendar_set_auto_sync
(accountId, enabled), direct_calendar_disconnect(accountId).
Status includes configured providers, accounts with calendars and selection,
events with provider/account/calendar identity, last successful sync, stale/error
state and explicit result limits. Selection changes clear removed calendars and
retire pending results. Disconnect clears local metadata and tokens and retires
pending refresh/sync; failed token deletion stays fail-closed and is reported.

Bounds: eight accounts; 100 calendars/account; ten selected calendars/account;
31-day window; 20 pages/calendar and 5,000 retained events/account; 1 MiB/page; 30-second network
requests; one in-flight operation/account. Only complete pagination commits a
new cache/cursor. Overflow or an error refuses the update and keeps what had
already loaded, marked stale; no partial result is described as complete. Dates preserve all-day exclusive end dates and
explicit UTC timestamps; invalid/unknown timezones are refused, not guessed.
Descriptions, attendees, organizers, attachments and response bodies are discarded.
The one exception is a Google event a session is prepared from: with **Suggest
speaker sides from attendees** on, that event's attendee names and email domains
are read into memory to suggest speaker sides
([calendar attendees for speaker sides](calendar-attendee-sides.md)).
Only once the person turns on **Suggest a series for repeating meetings**, which
is off until then, the Google event list request also asks for
`recurringEventId`: one more name in its `fields` list, under the same scope. It is kept in memory with the event copies, never
written or shown, and used only to make the fingerprint described under
[a series suggested by the calendar](loose-ends.md#a-series-suggested-by-the-calendar).
Changing the setting drops the incremental cursors, so the next ordinary sync
reads the window in full; it makes no request of its own. Google says the
parameters of an incremental request should be those of the first one and does
not say whether a sync token remembers `fields`, so nothing relies on it: a
cursor is used only with the field list it was made with, cursors and event
copies are never written to disk, and an answer that carries the field when it
was not asked for has it dropped. Disconnect removes
that account's fingerprints from `meetings/index.json` and from memory, and
leaves linked series in place. What Google returns in that field has not been
checked with a real account.

Google uses openid/email for authenticated account identity plus
calendar.calendarlist.readonly + calendar.events.readonly, with offline
access. A bounded initial expanded events window yields a sync token; subsequent
pages keep the same non-time parameters. Expired token/HTTP410 clears that cursor
and requires a fresh window. Window movement also starts a fresh sync. Cancellation
and deleted instances remove cached events. Microsoft uses delegated Calendars.Read
and offline_access plus User.Read for authenticated account identity. Selected-calendar calendarView pages are complete-window
snapshots, whose successful commit removes missing/cancelled events. Do not claim
Microsoft non-primary delta support: the documented v1 calendarView delta is for
the primary calendar. No subscriptions/webhooks or background service is required.

Refresh tokens are kept only in the operating system credential store, separately
from provider API keys. Access tokens are memory-only. Refresh rotation must be
persisted before accepting its new access token; write failure retires access and
requires reconnect. A disconnected account cannot be restored by a late refresh.
Google disconnect attempts remote grant revocation after retiring local access;
a remote failure is reported separately from successful local removal. Microsoft disconnect removes TalkQTE's
local tokens, with provider-side consent removal a separate account action. Never
call broad revokeSignInSessions or imply logout revokes Microsoft consent.

## Maintainer registration required before account acceptance

Normal users sign in to a configured build; they should not create Cloud projects
or OAuth clients. The following is maintainer setup, separate from end-user consent.
The click-by-click steps, and how the two public client IDs reach a hosted or
local build, are in [calendar sign-in setup](calendar-signin-setup.md).

- Google: enable Calendar API in a Cloud project, configure consent and
  audience, register application type **Desktop app**, and supply its public
  client ID at build time through TALKQTE_GOOGLE_CALENDAR_CLIENT_ID and its client
  secret through the repository secret TALKQTE_GOOGLE_CALENDAR_CLIENT_SECRET.
  Google's installed-app page lists client_secret as optional, but on 1 December
  2026 the token endpoint answered a PKCE exchange without it with `400
{"error":"invalid_request","error_description":"client_secret is missing."}`.
  Google documents an installed app's secret as embedded and not treated as a
  secret; TalkQTE sends it on the code exchange and refresh to Google's token
  endpoint only, and a build without it hides Google. A token-endpoint OAuth
  error is named in the message ("Google refused the sign-in: …", with its
  code) and the card shows Sign-in failed with Retry; provider text is never
  shown or stored. Public use of
  sensitive scopes needs the applicable verification. Workspace policy can
  prevent consent.
- Microsoft: register a public **Mobile and desktop application**, choose intended
  audience (work/school and personal accounts for this implementation), configure
  the exact loopback callback and delegated Calendars.Read/offline_access. Supply
  public application/client ID through TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID. Do not create a secret or application permission.
  Organization consent restrictions remain possible. This slice targets global
  cloud endpoints, not sovereign-cloud authorities.

Account authorization, credential-store prompts/restart durability, recurrence,
DST, limits and revocation must be checked on separately authorized fictional
calendars before release. Automated fictional transport tests are not those gates.

## Official references checked 29 November 2026

- [Google desktop OAuth/PKCE and refresh](https://developers.google.com/identity/protocols/oauth2/native-app)
- [Google audience/testing limits](https://support.google.com/cloud/answer/15549945)
- [Google calendar-list scopes](https://developers.google.com/workspace/calendar/api/v3/reference/calendarList/list)
- [Google event pagination/sync restrictions](https://developers.google.com/workspace/calendar/api/v3/reference/events/list)
- [Google incremental sync and expired cursors](https://developers.google.com/workspace/calendar/api/guides/sync)
- [Microsoft public-client authorization code/PKCE](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow)
- [Microsoft loopback registration](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url)
- [Microsoft calendar list](https://learn.microsoft.com/en-us/graph/api/user-list-calendars?view=graph-rest-1.0)
- [Microsoft selected calendar view](https://learn.microsoft.com/en-us/graph/api/calendar-list-calendarview?view=graph-rest-1.0)
- [Microsoft primary calendar delta](https://learn.microsoft.com/en-us/graph/api/event-delta?view=graph-rest-1.0)
- [Microsoft refresh rotation/revocation](https://learn.microsoft.com/en-us/entra/identity-platform/refresh-tokens)

## First implementation slice and remaining gates

The Rust host, fixed-origin transport, PKCE browser callback, account identity,
OS refresh-token store, explicit selection, bounded pagination and generation
guards are implemented. Events/cursors are memory-only and reset on restart;
account/calendar selection persists locally, and each account syncs again at
launch.
The status event is main-only `direct-calendar:changed`. `lastSyncedAt` uses epoch
milliseconds; `connectingProvider` identifies the active browser flow. Per-account
`resultsLimited` is true on overflow. Settings and Notebook say an earlier
schedule is kept only when every ticked calendar has loaded; otherwise they say
that some, or none, have. Notebook names only the first account over its limit,
and while that notice shows it leaves out the one about another account whose
calendars have not loaded.

The Settings connection controls and Notebook/Schedule glance integration are
implemented alongside the host. The UI accepts ordered snapshots from one host
lifetime, keeps concurrent account actions independent, and excludes events from
missing, mismatched, disconnected or unselected account/calendar identities.
A provider without a client ID in the build is hidden: Settings shows no card,
badge or button for it, and Notebook Home and the agenda details name only the
providers that can be connected. With neither configured, Settings shows one line
saying calendar sign-in is not available yet and, on macOS, points to **Use macOS
Calendar for upcoming meetings** (Apple Calendar, which can include Google and
Outlook calendars added to the Mac) with a button that moves to it. Accounts
already stored for a hidden provider stay listed and can still be disconnected;
reconnecting them waits until that provider is configured again.

The next blocker is authorized account-level and native UI tests.
Concrete acceptance: connect two fictional accounts, select different calendars,
verify unselected exclusion, recurrence/DST/all-day/deletion, limit refusal, token
rotation across restart, denial/cancel/disconnect races and removal of consent.
Microsoft non-primary updates use complete-window reconciliation, not delta.

## Ongoing sync and quota behavior

**Changed 1 December 2026: connected calendars just sync.** Every connected
account syncs automatically; there is no per-account opt-in in Settings, and
nothing resets on restart. A Rust worker syncs an account when it becomes due:
at connect and at launch (due at once), at once after the calendar selection
changes (`direct_calendar_select` saves, replies, then syncs in the
background), and about every five minutes afterwards, including during a live
session without touching capture or model scope. Returning to the window syncs
any account not synced in the last five minutes. A suspended machine resumes
due work when the worker next runs; no background OS service or closed-app
sync is installed. An account that needs reconnecting stops syncing until it
is reconnected; relaunching tries its stored grant again. The card shows only
"Synced HH:MM" with a small refresh button for an immediate sync. `direct_calendar_set_auto_sync` remains in the host but
Settings no longer offers it. What sync reads is unchanged: calendar lists,
and upcoming titles, times and recognised meeting links for ticked calendars;
a new connection still has no calendar ticked.

When a Google Calendar list or event page rejects a cached access token
with HTTP 401, TalkQTE tries one silent refresh. It checks the Google account
identity and saves any rotated refresh token before retrying that page.
Subsequent pages use the new access token. The refresh and retry share the
original sync budget. There is no second refresh on a repeated refusal or
when this sync already refreshed before reading the calendar. If the refresh
fails for a network or Google server error, the account stays connected and a
later sync refreshes again. Microsoft accounts and attendee reads do not use
this retry.

A refused refresh grant still requires sign-in. TalkQTE's Google project has been
[In production](calendar-signin-setup.md#testing-and-in-production) since 22 December
2026, though calendar access is not verified. Google documents a
[seven-day expiry](https://support.google.com/cloud/answer/15549945) for projects
in Testing only, and the app cannot extend it there. Google does not say whether a
sign-in made during Testing outlives the switch, so reconnect once if you connected
before it. Still open: a connection that syncs past day seven. Connect two test
accounts with different selections and confirm new events sync after a restart
and beyond day seven. Then revoke
one account and check that only that account needs reconnection.

Google Calendar can return [HTTP 403 for a request limit](https://developers.google.com/workspace/calendar/api/guides/errors).
TalkQTE treats `rateLimitExceeded`, `userRateLimitExceeded` and `quotaExceeded`
in the `usageLimits` domain like HTTP 429. The previous schedule stays visible
while sync waits. Events are held in memory only, so after a restart, or for a
calendar ticked during the wait, nothing is loaded until the next sync; Notebook
says so rather than showing an empty day. Any other HTTP 403 asks for sign-in.

The status carries `waitUntil`, the provider's deadline, which Settings and
Notebook show while it is ahead, and `calendarsNotLoaded`, the ticked calendars
with nothing loaded. `nextSyncAt` can be later than the deadline, because it also
follows the five-minute schedule, and is not shown. HTTP 429 captures
Retry-After (seconds or HTTP date; absent header means 60 seconds). A conservative
provider-wide deadline is saved with account settings, survives disconnect and
restart, and blocks both manual clicks and scheduled requests until due. Content
from a retired operation is still rejected; its provider quota observation alone
can extend the wait. A failed quota persistence is a storage error, with the
in-memory deadline retained. Storage recovery remains a native acceptance gate.

One operation has a shared maximum of 100 HTTP calls and a two-minute dispatch
window across token refresh, profile verification, calendar pages, event pages,
410 reset and original-zone rereads. An already in-flight request remains bounded
at 30 seconds; a reply after the operation deadline cannot publish new content.
The 5,000 retained-event ceiling also applies across all selected calendars in
one account, not 5,000 multiplied by the selection count.

Microsoft all-day dates are not taken from converted UTC timestamps. The view
selects original start/end timezones; a bounded read of that exact event requests
the original zone and verifies identity, unchanged all-day/zone metadata and
midnight endpoints. The date-only result retains the exclusive end date. A moved,
deleted or changed response is removed or refused; unknown/custom/header-unsafe
zones refuse the update. These rereads consume the same operation request/time
budget. Real service recurrence/DST/zone acceptance remains open.

Scheduling rechecks the account's automatic-sync flag under the same lock that
reserves an automatic request; a previously collected due ID cannot authorize
work after the account is disabled or disconnected. The two-minute dispatch budget plus the single in-flight
30-second request gives a maximum transport window of 150 seconds, not a hard
120-second wall-clock promise. Deadline/cancel checks reject an over-budget reply
before content acceptance; fictional clock tests exercise that boundary without
waiting real minutes. Retry deadlines also gate sign-in/reconnect and retain a
late sign-in 429 even when that connection was cancelled. A monotonic sign-in
retirement floor prevents an older browser response from recreating an account
after completed disconnect; an explicit new sign-in is a new operation.

Status snapshots include `lifetime` (opaque controller-run ID) and a monotonically
increasing `revision`. UI consumers must bind one controller lifetime and reject
older event/command replies, including replies captured before disconnect. Account
selection/navigation request guards remain necessary; status ordering does not
authorize any capture or provider send. No capture provenance is relabeled by this
metadata-only addition.

## Connecting calendars in brief

**Settings → Capture & prompts** includes direct **Google Calendar** and
**Microsoft Outlook** connections for each provider the build has a client ID
for, explicit per-account calendar selection, a manual refresh and disconnect.
Accounts [sync on their own](#ongoing-sync-and-quota-behavior). Selected events appear
in the Notebook calendar and Schedule glance; preparing a meeting stays local
and does not start capture or approve calendar data for model processing.
**Calendars on this Mac** remains an optional separate connection. In the calendar
date controls or week strip, Left/Right move by one day and Home/End select the
first/last visible day. Tab enters the week strip once; shortcuts leave text
editing and controls outside the calendar unchanged.

## Google Calendar privacy boundary checks

12 December 2026, against `main` at `55131642`. The equivalent of the
[Granola privacy boundary checks](granola-import-validation.md#privacy-boundary-checks)
for the Google Calendar connection, which is configured and in daily use. Each
point below says whether it is established by a fictional test, upheld by code
without a test, or still open. All accounts, calendars, events, attendees and
tokens in the tests are fictional, served by a scripted transport; no real
sign-in, Google account or provider request was used.

**Scopes.** The sign-in asks for exactly `openid`, `email`,
`calendar.calendarlist.readonly` and `calendar.events.readonly`, and nothing
else (test: `google_sign_in_asks_for_exactly_identity_and_two_read_only_calendar_scopes`;
an older test checks that no scope can write). TalkQTE has no request that
writes to Google: its API allowlist admits only reads and the revocation
endpoint (`api_allowlist_rejects_arbitrary_next_links_before_bearer_send`).

**Tokens.**
- *Where they live.* The refresh token is kept only in the operating system's
  credential store (on macOS the login Keychain, service
  `app.talkqte.direct-calendar`, account named by a SHA-256 of the Google
  account's subject, not its address); there is no file fallback. The access
  token is held in memory only. Neither type derives `Debug`, so neither can be
  formatted into a log by accident. Established by test: neither token appears
  in the status the notebook receives or in `accounts.json`
  (`disconnected_refresh_tokens_never_reach_status_or_disk_and_failed_delete_is_fail_closed`).
  Upheld by code: no calendar module prints anything, Copy diagnostics has no
  calendar account input at all, settings.json holds calendar on/off choices
  but no Google account, token or event, and the webview keeps nothing in local or
  session storage.
- *Where they are sent.* The refresh token and client secret go only to
  Google's token endpoint in a form body, and the refresh token to the
  revocation endpoint on Disconnect; the access token travels only as a bearer
  header to the allowlisted calendar and profile addresses (existing tests).
- *Refresh failure and revocation.* When the person removes TalkQTE's access in
  their Google account (or a grant from a project in Testing expires after seven days), the
  next refresh is refused with `invalid_grant`. Established by test
  (`a_revoked_google_grant_stops_sync_asks_to_reconnect_and_reads_nothing_more`):
  sync stops with the fixed "Sign in again to reconnect" message, the account
  shows **Reconnect required**, automatic sync no longer picks it up, no
  calendar, event or attendee read follows, and no token reaches the status.
  The copy synced before the refusal stays visible in memory until reconnect,
  Disconnect or quit, and the now-useless refresh token stays in the Keychain
  until Disconnect removes it.

**Disconnect.** Established by test
(`google_disconnect_revokes_with_the_refresh_token_only_and_leaves_no_account_on_disk`
and the older disconnect tests): access and cached events are dropped first,
the Keychain item is deleted, the one request sent is the revocation carrying
only the refresh token, and afterwards `accounts.json` holds neither the account
label (the Google address), its calendar names and IDs, nor the account ID. A
failed Keychain deletion is reported and leaves the account in
**Disconnect failed** with no events, rather than claiming success. A failed
remote revocation is reported separately after local removal succeeds.
Attendees read for speaker sides are cleared too: the disconnect command
delegates to `direct_calendar_commands::disconnect_account`, which runs the
same clearing as turning **Suggest speaker sides from attendees** off as soon
as local access is retired (before remote grant revocation waits on the
network) and again after `disconnect_notifying` returns (including on remote
revocation or credential-store failure). Fictional tests cover the disconnect
command path end-to-end
(`direct_calendar_disconnect_clears_attendees_side_offers_and_leaves_no_disk_or_cue_leak`,
`disconnect_clears_attendees_on_revocation_or_store_failure_and_rejects_late_install`,
`calendar_disconnect_clears_attendees_held_for_the_prepared_meeting_and_the_live_session`,
and `in_flight_attendee_read_is_rejected_when_account_disconnects`): prepared
and live-session attendees and open speaker-side offers are dropped before
remote revocation finishes, subsequent introductions get no side suggestion,
in-flight attendee reads and late prepared-attendee installs from before
disconnect are rejected, and no attendee name or email domain reaches cue
requests, session snapshots, `settings.json`, `prepared-meetings.json`,
`accounts.json`, `recovery.json` or saved files under `meetings/`. The outer
Tauri IPC wrapper (`direct_calendar_disconnect`) itself is still checked only
by code inspection and needs a running app.

What Disconnect does not touch, by design: a meeting prepared or saved from a
calendar event is the person's own notebook content. A selected meeting keeps
its title; its notes, focus and session type stay in `prepared-meetings.json`
(which holds no title, time, link or calendar ID, keyed by a hash) until they
are saved, 30 days after the meeting, **Delete all meetings** or **Reset
settings**; and a saved meeting keeps the calendar title it was saved under until
the person renames or deletes it.

**Retention.**
- Event copies (title, start, end, meeting link, calendar and event IDs) and
  sync cursors: memory only, for the 31-day window, replaced on each complete
  sync, gone on Disconnect or quit. Descriptions, attendees, organizers and
  attachments are discarded while parsing.
- `accounts.json` (`integrations/direct-calendars` in the app data folder, mode
  600): account ID, provider, account label (the Google address), calendar names,
  IDs and selection, until Disconnect. Each provider's last retry deadline is
  also there and stays after Disconnect.
- Attendee names and email domains for one prepared event: memory only, cleared
  at Stop, on preparing another event, on Disconnect and when the setting is
  turned off (existing tests in `speaker_name_suggestions` and `lib.rs`).
- A calendar event's title becomes the default title of a session prepared
  from it, and so the saved title of a saved meeting (auto-save included) and of
  `recovery.json` while the session runs. It is kept like any meeting title.

**What leaves the Mac.**
- *Deepgram:* nothing from the calendar. Upheld by code: the streaming
  request's query string is one of two fixed constants (English or
  multilingual), and the socket carries audio and control messages only, so no
  title or attendee can be passed as a key term.
- *Anthropic (cues and the live list):* established by test
  (`a_google_calendar_title_and_its_attendees_reach_neither_the_cue_nor_the_list_request`):
  with a session prepared from a fictional event title and attendee roster,
  neither the cue request nor the live list request contains the title, an
  attendee's name or a domain. A saved meeting's notes later approved under
  **Cue processing → Review prior-note sharing** do go to the cue provider with
  that meeting's title and date, and the title may have come from an event.
- *Anthropic (Generate notes and Ask):* upheld by code: the notes request is
  built from transcript lines, optional notes and accepted speaker labels, and
  Ask from transcript lines, the question and the earlier questions and answers
  of that Ask conversation; neither builder takes a title or attendees. A
  **Teammate** or **External** label the person accepts is a speaker name and
  goes where speaker names go.
- *Exports:* the Markdown export of a saved meeting starts with its title, so a
  calendar title appears there; the person reviews the export and chooses where
  to save it. No attendee data is exported.
- *Companion and diagnostics:* the companion snapshot carries no meeting title
  (existing test in `live_control`). Established by test (`tests/diagnostics.spec.ts`):
  a calendar meeting title in the session snapshot does not appear in the
  diagnostics report.

**Still open.** A real Google account: which hosts a session contacts, what
Google returns and retains, whether revocation removes the grant at Google, and
a connection that keeps syncing past day seven. A built app after a real sync and
after quit: its data folder, Keychain item, webview storage and operating-system
logs. Microsoft Outlook (hidden) was not part of this check.
