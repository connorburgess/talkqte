# Calendar sign-in setup (maintainer)

TalkQTE signs in to Google Calendar and Microsoft Outlook with its own public
OAuth client IDs, one per provider. The app offers only the providers whose ID
the build has: a provider without one is hidden. With neither, Settings says
calendar sign-in is not available yet and points to **Use macOS Calendar for
upcoming meetings** instead. This page is the one-time setup for the project
owner. People who use TalkQTE never do this; they only sign in.

**Google is set up first. The Microsoft half is optional:** until its ID is set,
the app hides Microsoft Outlook entirely, and Google works on its own.

You need these values:

| Provider          | Value to copy                         | Where it goes in GitHub                                        |
| ----------------- | ------------------------------------- | -------------------------------------------------------------- |
| Google Calendar   | OAuth **Client ID** (Desktop app)     | repository **variable** `TALKQTE_GOOGLE_CALENDAR_CLIENT_ID`    |
| Google Calendar   | OAuth **Client secret** (same client) | repository **secret** `TALKQTE_GOOGLE_CALENDAR_CLIENT_SECRET`  |
| Microsoft Outlook | **Application (client) ID**           | repository **variable** `TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID` |

The client IDs are public. Google's **Desktop app** client also needs its client
secret at the token endpoint, even with PKCE: without it Google answers
`400 {"error":"invalid_request","error_description":"client_secret is missing."}`
(observed 1 December 2026; Google's installed-app page lists the parameter as
optional, but the endpoint requires it for this client type). Google's
[OAuth overview](https://developers.google.com/identity/protocols/oauth2)
says an installed app's secret is embedded in the app and "is obviously not
treated as a secret". TalkQTE still keeps it as a GitHub **secret**, never
logs it, never puts it in an error, and sends it only to Google's token
endpoint. A build with the Google ID but no secret hides Google. Microsoft's
public client never uses a secret; do not create one there.

## What the code requests

Read from `src-tauri/src/direct_calendar/mod.rs` and `oauth.rs`:

- Google scopes: `openid`, `email`,
  `https://www.googleapis.com/auth/calendar.calendarlist.readonly`,
  `https://www.googleapis.com/auth/calendar.events.readonly`, with
  `access_type=offline`. Redirect: `http://127.0.0.1:<random port>/calendar/oauth`.
- Microsoft scopes: `offline_access`, `https://graph.microsoft.com/User.Read`,
  `https://graph.microsoft.com/Calendars.Read`, against the `common` authority.
  Redirect: `http://localhost:<random port>/calendar/oauth`.

## Google Calendar: create the Desktop client

Use your own Google account at [console.cloud.google.com](https://console.cloud.google.com).

1. **Project.** In the project picker at the top, choose **New project**, name
   it (for example `TalkQTE calendar`), and **Create**. Make sure it is the
   selected project for every step below.
2. **Enable the API.** Open
   [Enable the Google Calendar API](https://console.cloud.google.com/flows/enableapi?apiid=calendar-json.googleapis.com)
   (or **APIs & Services → Library**, search **Google Calendar API**) and click
   **Enable**.
3. **Branding.** Open **Menu → Google Auth platform → Branding** (on first use,
   **Get started**). Enter the app name `TalkQTE`, your email as user support
   email and developer contact, and save.
4. **Audience.** Open **Google Auth platform → Audience**. User type:
   **External**. TalkQTE's own project has been **In production** since
   22 December 2026. A new project starts in **Testing**: under **Test users**,
   click **Add users**, enter your own Google address (and any other test
   accounts you use, up to 100), and **Save**. See
   [Testing and In production](#testing-and-in-production) before you press
   **Publish app**.
5. **Data Access.** Open **Google Auth platform → Data Access → Add or Remove
   Scopes**. Add exactly these four, then **Update** and **Save**:
   - `openid`
   - `.../auth/userinfo.email` (shown for `email`)
   - `https://www.googleapis.com/auth/calendar.calendarlist.readonly`
   - `https://www.googleapis.com/auth/calendar.events.readonly`

   Add nothing else: no full `calendar` scope and nothing that writes.

6. **Client.** Open **Google Auth platform → Clients → Create Client**.
   **Application type: Desktop app**. Name it `TalkQTE desktop`, leave the
   "AI-powered agent" box unticked, and click **Create**. A Desktop client has
   no redirect URI to enter: the app listens on `http://127.0.0.1` on a random
   port, which is how Google's installed-app flow works.
7. The dialog shows a **Client ID** ending in `.apps.googleusercontent.com`
   and a **Client secret** (it begins `GOCSPX-`). Copy both. If the client
   already exists and its secret was not saved, open it under **Clients** and
   choose **Add secret**, then copy the new one.

**Give these to the coordinator:** the Client ID goes in the repository
variable `TALKQTE_GOOGLE_CALENDAR_CLIENT_ID`; the client secret goes in the
repository **secret** `TALKQTE_GOOGLE_CALENDAR_CLIENT_SECRET` (**Settings →
Secrets and variables → Actions → Secrets → New repository secret**). Send the
secret privately, not in an issue, PR or chat log.

### Testing and In production

**TalkQTE's project is External and In production** (22 December 2026), with the
talkqte.com home, privacy and terms links and the authorised domain saved. It
has not been submitted for verification.

- **Who can connect.** Any Google account can try; nobody has to be added by
  name. Until Google verifies calendar access, at most 100 people in total can
  connect. That count covers the project's whole life and cannot be reset.
- **Unverified-app screen.** Google first warns that it has not verified the
  app. The continue link sits under the warning's advanced details; the exact
  wording is Google's and may change.
- **Connected during Testing?** Google documents the seven-day expiry for
  Testing only. It does not say whether a sign-in made during Testing outlives
  the switch, so anyone who connected before 22 December 2026 should reconnect
  once. A connection that syncs past day seven has
  [not been seen yet](direct-calendars.md#ongoing-sync-and-quota-behavior).

**If you build with your own project in Testing**, only the test users you list
can sign in, and they see the same kind of warning. Each authorization,
including the refresh token, expires seven days after consent, because the
calendar scopes are more than name, email and profile. TalkQTE then shows
**Reconnect Google Calendar**; signing in again restores the account with its
selected calendars.

Google also offers a **Personal** user type in which only the creating account
can sign in, without these limits. It cannot be changed later and excludes every
other user, so this guide uses External.

## Microsoft Outlook: register a public desktop app (optional)

Skip this section to ship Google only; TalkQTE hides Outlook until
`TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID` is set.

Use your own Microsoft account at [entra.microsoft.com](https://entra.microsoft.com)
(Application Developer role or higher in your tenant).

1. **Register.** Go to **Entra ID → App registrations → New registration**.
   - **Name:** `TalkQTE`.
   - **Supported account types:** **Any Entra ID Tenant + Personal Microsoft
     accounts**. TalkQTE signs in through the `common` endpoint, so work,
     school and personal (Outlook.com) accounts must all be allowed; the
     single-tenant default will not work.
   - Leave **Redirect URI** empty for now and click **Register**.
2. **Copy the ID.** The app's **Overview** page shows **Application (client)
   ID**, a GUID. That is the value to hand over. Ignore the tenant ID.
3. **Platform and redirect.** Under **Manage → Authentication → Add a platform
   → Mobile and desktop applications**, enter this custom redirect URI exactly
   (lower case, no port) and click **Configure**:

   ```text
   http://localhost/calendar/oauth
   ```

   Microsoft ignores the port when matching a `localhost` redirect, so this one
   entry covers the random port the app opens. Do not add one entry per port,
   and do not use `127.0.0.1`: the code uses `localhost` for Microsoft.

4. **Public client.** On the same **Authentication** page, under **Advanced
   settings**, set **Allow public client flows** to **Yes** and **Save**, as
   Microsoft's redirect-URI page asks for public apps with redirect URIs.
5. **Permissions.** Open **API permissions**. `User.Read` (Microsoft Graph,
   delegated) is already there. Click **Add a permission → Microsoft Graph →
   Delegated permissions**, tick **Calendars.Read** and, under OpenId
   permissions, **offline_access**, then **Add permissions**. The list should
   be exactly `Calendars.Read`, `offline_access`, `User.Read`, all
   **Delegated**. Add no **Application** permissions. These are read-only
   permissions people normally approve for themselves when they sign in; an
   organization can still require its admin to approve.
6. **No secret.** Do not open **Certificates & secrets**. A public desktop app
   must not use a secret when redeeming a sign-in.

**Copy this value and give it to the coordinator:** the Application (client)
ID. It goes in the repository variable `TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID`.

## Hand-off and the next build

Give the values to the coordinator. The IDs go in GitHub at **Settings → Secrets
and variables → Actions → Variables → New repository variable**, and the Google
client secret under **Secrets → New repository secret**, with the names in the
table above. Only the release workflow's non-pull-request builds receive the
secret; the build log says only `Google Calendar client secret: set` or `not
set`. The hosted builds that produce an app (the macOS and
Windows builds in `.github/workflows/checks.yml` and the release artifact in
`.github/workflows/release.yml`) pass them to the compiler. An unset variable
builds exactly as before. The build log prints one line per provider, such as
`Google Calendar sign-in: configured (TALKQTE_GOOGLE_CALENDAR_CLIENT_ID from
environment)`, and never the value. A changed variable rebuilds the app crate.

After the variables are set, a new build is still needed: an app you already
installed keeps the IDs it was built with.

## Developer builds on your own Mac

`npm run build:release` and `npm run release` take the two IDs from the
environment, or, when a variable is unset or empty, from an untracked file
`.env.calendar` at the repository root (ignored by Git through `.env.*`):

```sh
# .env.calendar — untracked; the Google secret line is Google's only
TALKQTE_GOOGLE_CALENDAR_CLIENT_ID=000000000000-example.apps.googleusercontent.com
TALKQTE_GOOGLE_CALENDAR_CLIENT_SECRET=GOCSPX-example-not-a-real-secret
TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID=00000000-0000-0000-0000-000000000000
```

The values above are fictional placeholders. The environment wins over the
file, a malformed value is ignored with a warning, and the file is never read
in CI. `npm run desktop` (`tauri dev`) and plain `npm run tauri -- build` read
only the environment, so export the variables first, for example
`set -a; . ./.env.calendar; set +a; npm run desktop`.

## Official pages checked 30 November 2026

Google pages show no "last updated" date; Microsoft dates are the pages' own.

- [Google: OAuth for desktop apps (loopback, PKCE; lists the client secret as optional, which the token endpoint does not accept for a Desktop client)](https://developers.google.com/identity/protocols/oauth2/native-app)
- [Google: Configure OAuth consent (Branding, Audience, Data Access)](https://developers.google.com/workspace/guides/configure-oauth-consent)
- [Google: Create access credentials (Desktop app client)](https://developers.google.com/workspace/guides/create-credentials)
- [Google: Audience, Testing and In production, 100-user cap, seven-day expiry (rechecked 23 December 2026)](https://support.google.com/cloud/answer/15549945)
- [Google: Personal user type](https://support.google.com/cloud/answer/15544987)
- [Google: Unverified apps (rechecked 23 December 2026)](https://support.google.com/cloud/answer/7454865)
- [Google: Verification requirements](https://support.google.com/cloud/answer/13464321)
- [Google: Calendar API quickstart (enable link)](https://developers.google.com/workspace/calendar/api/quickstart/python)
- [Microsoft: Register an application (updated 15 June 2026)](https://learn.microsoft.com/en-us/entra/identity-platform/quickstart-register-app)
- [Microsoft: Redirect URI rules and localhost port matching (updated 15 June 2026)](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url)
- [Microsoft: Desktop app registration (updated 15 June 2026)](https://learn.microsoft.com/en-us/entra/identity-platform/scenario-desktop-app-registration)
- [Microsoft: Authorization code flow, public clients and secrets (updated 15 June 2026)](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow)
- [Microsoft: Supported account types (updated 25 September 2026)](https://learn.microsoft.com/en-us/entra/identity-platform/supported-accounts-validation)

Not confirmed from the pages and to watch on the live screens: the exact
wording of Google's unverified-app continue link, which Data Access section
Google lists the calendar scopes under, and the Microsoft **Add a permission**
labels. A first real sign-in with each provider remains the release gate named
in [direct calendars](direct-calendars.md).
