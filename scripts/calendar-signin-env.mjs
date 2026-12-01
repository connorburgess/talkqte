// The two public OAuth client IDs that turn on direct Google Calendar and
// Microsoft Outlook sign-in (src-tauri/src/direct_calendar/oauth.rs reads
// them at compile time). They identify a PKCE desktop app; they are not
// secrets, and no client secret is ever read or accepted.
//
// Hosted builds get them from repository variables. A developer build reads
// them from the environment or, when a variable is unset or empty, from the
// untracked file `.env.calendar` at the repository root (ignored by `.env.*`
// in .gitignore). The file is never read in CI. Nothing here prints a value.
// See docs/calendar-signin-setup.md.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

export const CALENDAR_CLIENT_ID_VARIABLES = [
  ['Google Calendar', 'TALKQTE_GOOGLE_CALENDAR_CLIENT_ID'],
  ['Microsoft Outlook', 'TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID'],
];

/** Google's "Desktop app" client also needs its client secret at the token
 * endpoint (Google answers 400 invalid_request "client_secret is missing."
 * without it). Google documents an installed app's secret as embedded and
 * "not treated as a secret"; it is still a repository secret, never logged:
 * the build log says only whether it is set. */
export const GOOGLE_CLIENT_SECRET_VARIABLE =
  'TALKQTE_GOOGLE_CALENDAR_CLIENT_SECRET';

export const LOCAL_CALENDAR_FILE = '.env.calendar';

/** The same rule as `Registration::from_values` in oauth.rs. */
export function validClientSecret(value) {
  return (
    typeof value === 'string' &&
    value.length >= 8 &&
    value.length <= 256 &&
    /^[A-Za-z0-9._-]+$/.test(value)
  );
}

/** The same rule as `Registration::from_value` in oauth.rs. */
export function validClientId(value) {
  return (
    typeof value === 'string' &&
    value.length > 0 &&
    value.length <= 256 &&
    /^[A-Za-z0-9._-]+$/.test(value)
  );
}

/** `NAME=value` lines for the two known names only; comments, blank lines,
 * `export ` prefixes and surrounding quotes are allowed. */
export function parseLocalFile(text) {
  const known = new Set([
    ...CALENDAR_CLIENT_ID_VARIABLES.map(([, name]) => name),
    GOOGLE_CLIENT_SECRET_VARIABLE,
  ]);
  const values = {};
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    const match = /^(?:export\s+)?([A-Z0-9_]+)\s*=\s*(.*)$/.exec(line);
    if (!match || !known.has(match[1])) continue;
    values[match[1]] = match[2].trim().replace(/^(['"])(.*)\1$/, '$2');
  }
  return values;
}

/** The build environment with the client IDs (and Google's client secret)
 * filled in, one report entry per provider saying where its ID came from,
 * and whether the Google secret is set. Values are never reported. */
export function calendarSignInEnvironment(env, localText) {
  const local = localText == null ? {} : parseLocalFile(localText);
  const next = { ...env };
  const secretName = GOOGLE_CLIENT_SECRET_VARIABLE;
  const givenSecret = env[secretName]?.trim();
  let secret;
  if (givenSecret) {
    if (givenSecret !== env[secretName]) next[secretName] = givenSecret;
    secret = { source: 'environment', set: validClientSecret(givenSecret) };
  } else if (secretName in local) {
    const valid = validClientSecret(local[secretName]);
    if (valid) next[secretName] = local[secretName];
    secret = { source: 'local file', set: valid };
  } else {
    secret = { source: 'not set', set: false };
  }
  const ids = CALENDAR_CLIENT_ID_VARIABLES.map(([provider, name]) => {
    const given = env[name]?.trim();
    if (given) {
      if (given !== env[name]) next[name] = given;
      return {
        provider,
        name,
        source: 'environment',
        configured: validClientId(given),
      };
    }
    if (name in local) {
      if (validClientId(local[name])) {
        next[name] = local[name];
        return { provider, name, source: 'local file', configured: true };
      }
      return { provider, name, source: 'local file', configured: false };
    }
    return { provider, name, source: 'not set', configured: false };
  });
  // Google needs both: without the secret, the app hides Google.
  const report = ids.map((entry) =>
    entry.provider === 'Google Calendar' && entry.configured && !secret.set
      ? { ...entry, configured: false, missingSecret: true }
      : entry,
  );
  return { env: next, report, secret };
}

/** One line per provider for a build log, then whether the Google client
 * secret is set. No value is ever printed. */
export function describeReport(report, secret) {
  const lines = report.map(
    ({ provider, name, source, configured, missingSecret }) =>
      configured
        ? `${provider} sign-in: configured (${name} from ${source})`
        : missingSecret
          ? `${provider} sign-in: not available in this build (${GOOGLE_CLIENT_SECRET_VARIABLE} not set)`
          : source === 'not set'
            ? `${provider} sign-in: not available in this build (${name} not set)`
            : `${provider} sign-in: not available in this build (${name} from ${source} is not a valid public client ID)`,
  );
  if (secret)
    lines.push(
      secret.set
        ? `Google Calendar client secret: set (from ${secret.source})`
        : secret.source === 'not set'
          ? 'Google Calendar client secret: not set'
          : `Google Calendar client secret: not set (the value from ${secret.source} is not valid)`,
    );
  return lines;
}

/** Reads `.env.calendar` unless running in CI. */
export function readLocalCalendarFile(root, env = process.env) {
  if (env.CI === 'true' || env.GITHUB_ACTIONS === 'true') return null;
  const path = join(root, LOCAL_CALENDAR_FILE);
  return existsSync(path) ? readFileSync(path, 'utf8') : null;
}
