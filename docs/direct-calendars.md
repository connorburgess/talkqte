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
new cache/cursor. Overflow/error retains the prior copy marked stale; no partial
result is described as complete. Dates preserve all-day exclusive end dates and
explicit UTC timestamps; invalid/unknown timezones are refused, not guessed.
Descriptions, attendees, organizers, attachments and response bodies are discarded.
The one exception is a Google event a session is prepared from: with **Suggest
speaker sides from attendees** on, that event's attendee names and email domains
are read into memory to suggest speaker sides
([calendar attendees for speaker sides](calendar-attendee-sides.md)).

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

- Google: enable Calendar API in a Cloud project, configure consent/audience and
  test users, register application type **Desktop app**, and supply its public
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
  sensitive scopes needs the applicable verification; testing refresh grants may
  expire after seven days. Workspace policy can prevent consent.
- Microsoft: register a public **Mobile and desktop application**, choose intended
  audience (work/school and personal accounts for this implementation), configure
  the exact loopback callback and delegated Calendars.Read/offline_access. Supply
  public application/client ID through TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID. Do not create a secret or application permission.
  Organization consent restrictions remain possible. This slice targets global
  cloud endpoints, not sovereign-cloud authorities.

No registration/account was accessed or created during implementation. Missing
client IDs are an explicit setup-needed state, not a simulated successful sign-in.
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
account/calendar selection persists locally, with no automatic startup sync.
The status event is main-only `direct-calendar:changed`. `lastSyncedAt` uses epoch
milliseconds; `connectingProvider` identifies the active browser flow. Per-account
`resultsLimited` is true on overflow; an error retains the previous cache marked
stale. There are no partial-complete or native acceptance claims.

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

The next blocker is configuring and verifying the shipped registrations, followed
by authorized account-level and native UI tests.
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
is reconnected. The card shows only "Synced HH:MM" with a small refresh button
for an immediate sync. `direct_calendar_set_auto_sync` remains in the host but
Settings no longer offers it. What sync reads is unchanged: calendar lists,
and upcoming titles, times and recognised meeting links for ticked calendars;
a new connection still has no calendar ticked.

`autoSyncEnabled` and `nextSyncAt` expose that policy to Settings. HTTP429 captures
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
one account, not 5,000 multiplied by the selection count. Overflow refuses the
new copy and explicitly marks the previous copy stale.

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
late sign-in429 even when that connection was cancelled. A monotonic sign-in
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
for, explicit per-account calendar selection, automatic sync (at connect,
launch, return to the window and every five minutes), an optional manual
refresh, and disconnect. Selected events appear
in the Notebook calendar and Schedule glance; preparing a meeting stays local
and does not start capture or approve calendar data for model processing.
**Calendars on this Mac** remains an optional separate connection. In the calendar
date controls or week strip, Left/Right move by one day and Home/End select the
first/last visible day. Tab enters the week strip once; shortcuts leave text
editing and controls outside the calendar unchanged.

Direct sign-in requires shipped OAuth client registrations. A provider without
one is not shown at all; with neither, Settings says calendar sign-in is not
available yet and points to **Use macOS Calendar for upcoming meetings**. Normal
users will sign in rather than create a Cloud project. Maintainers create the
registrations with [calendar sign-in setup](calendar-signin-setup.md);
Google comes first and Microsoft is optional. Connected accounts sync
automatically while TalkQTE is open. See [ongoing sync and limits](#ongoing-sync-and-quota-behavior)
for scope, limits and outstanding real-account/native acceptance. Full guided
onboarding remains planned.
