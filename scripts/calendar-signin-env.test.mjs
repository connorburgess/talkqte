import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import {
  calendarSignInEnvironment,
  describeReport,
  parseLocalFile,
  readLocalCalendarFile,
  validClientId,
} from './calendar-signin-env.mjs';

// Fictional values shaped like real public client IDs; neither is registered.
const GOOGLE = '000000000000-fictionalclientid.apps.googleusercontent.com';
const MICROSOFT = '00000000-0000-4000-8000-000000000000';
const G = 'TALKQTE_GOOGLE_CALENDAR_CLIENT_ID';
const M = 'TALKQTE_MICROSOFT_CALENDAR_CLIENT_ID';
const S = 'TALKQTE_GOOGLE_CALENDAR_CLIENT_SECRET';
// Fictional; shaped like a Google Desktop client secret.
const SECRET = 'GOCSPX-fictional-secret-0000';

test('accepts only the public client ID shape oauth.rs accepts', () => {
  assert.ok(validClientId(GOOGLE));
  assert.ok(validClientId(MICROSOFT));
  assert.ok(validClientId('a'.repeat(256)));
  for (const value of [
    undefined,
    '',
    'a'.repeat(257),
    'fictional client',
    'fictional/client',
    'fictional&client_secret=x',
  ])
    assert.equal(validClientId(value), false);
});

test('with nothing set the build environment is unchanged and both providers stay off', () => {
  const env = { PATH: '/fictional/bin' };
  const { env: next, report } = calendarSignInEnvironment(env, null);
  assert.deepEqual(next, env);
  assert.deepEqual(
    report.map((r) => [r.name, r.source, r.configured]),
    [
      [G, 'not set', false],
      [M, 'not set', false],
    ],
  );
  assert.deepEqual(describeReport(report), [
    `Google Calendar sign-in: not available in this build (${G} not set)`,
    `Microsoft Outlook sign-in: not available in this build (${M} not set)`,
  ]);
});

test('empty repository variables behave exactly like unset ones', () => {
  const env = { [G]: '', [M]: '' };
  const { env: next, report } = calendarSignInEnvironment(env, null);
  assert.deepEqual(next, env);
  assert.ok(report.every((r) => !r.configured && r.source === 'not set'));
});

test('the environment wins over the local file and values are never reported', () => {
  const local = `# fictional developer file\n${G}=${'1'.repeat(12)}-other.apps.googleusercontent.com\nexport ${M}="${MICROSOFT}"\nOTHER=ignored\n`;
  const { env: next, report } = calendarSignInEnvironment(
    { [G]: ` ${GOOGLE} `, [S]: SECRET },
    local,
  );
  assert.equal(next[G], GOOGLE);
  assert.equal(next[M], MICROSOFT);
  assert.equal(next.OTHER, undefined);
  assert.deepEqual(
    report.map((r) => [r.source, r.configured]),
    [
      ['environment', true],
      ['local file', true],
    ],
  );
  // The log lines are exactly these: they name the variable and its source,
  // never the value.
  assert.deepEqual(describeReport(report), [
    `Google Calendar sign-in: configured (${G} from environment)`,
    `Microsoft Outlook sign-in: configured (${M} from local file)`,
  ]);
  assert.deepEqual(Object.keys(report[0]).sort(), [
    'configured',
    'name',
    'provider',
    'source',
  ]);
});

test('a malformed local value is not passed to the build', () => {
  const { env: next, report } = calendarSignInEnvironment(
    {},
    `${G}=fictional client with spaces\n`,
  );
  assert.equal(next[G], undefined);
  assert.deepEqual(
    [report[0].source, report[0].configured],
    ['local file', false],
  );
  assert.match(describeReport(report)[0], /is not a valid public client ID/);
});

test('parses only the two known names', () => {
  assert.deepEqual(parseLocalFile(`A=1\n${M}='${MICROSOFT}'\r\n`), {
    [M]: MICROSOFT,
  });
});

test('the local file is read for developer builds only, never in CI', () => {
  const root = mkdtempSync(join(tmpdir(), 'calendar-signin-'));
  try {
    assert.equal(readLocalCalendarFile(root, {}), null);
    writeFileSync(join(root, '.env.calendar'), `${M}=${MICROSOFT}\n`);
    assert.match(readLocalCalendarFile(root, {}), /TALKQTE_MICROSOFT/);
    assert.equal(readLocalCalendarFile(root, { CI: 'true' }), null);
    assert.equal(readLocalCalendarFile(root, { GITHUB_ACTIONS: 'true' }), null);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('Google needs its client secret too, and the log says only set or not set', () => {
  const without = calendarSignInEnvironment({ [G]: GOOGLE }, null);
  assert.equal(without.report[0].configured, false);
  assert.deepEqual(describeReport(without.report, without.secret), [
    `Google Calendar sign-in: not available in this build (${S} not set)`,
    `Microsoft Outlook sign-in: not available in this build (${M} not set)`,
    'Google Calendar client secret: not set',
  ]);
  const withSecret = calendarSignInEnvironment(
    { [G]: GOOGLE },
    `${S}="${SECRET}"\n`,
  );
  assert.equal(withSecret.env[S], SECRET);
  assert.equal(withSecret.report[0].configured, true);
  const lines = describeReport(withSecret.report, withSecret.secret);
  assert.equal(
    lines.at(-1),
    'Google Calendar client secret: set (from local file)',
  );
  assert.ok(!lines.join('\n').includes(SECRET));
  const bad = calendarSignInEnvironment(
    { [G]: GOOGLE, [S]: 'bad secret' },
    null,
  );
  assert.equal(bad.report[0].configured, false);
  assert.equal(bad.env[S], 'bad secret');
  assert.match(
    describeReport(bad.report, bad.secret).at(-1),
    /not set \(the value from environment is not valid\)/,
  );
});
