import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { review, reviewEntitlements } from './native-acceptance-isolation.mjs';
const config = JSON.parse(
  readFileSync(
    new URL('../src-tauri/tauri.acceptance.conf.json', import.meta.url),
  ),
);
const commands = [
  ...readFileSync(
    new URL('../src-tauri/native_acceptance_manifest.rs', import.meta.url),
    'utf8',
  ).matchAll(/"([a-z_]+)"/g),
].map((m) => m[1]);
test('host ACL stays local and separate', () =>
  assert.deepEqual(review(config, commands), []));
for (const [name, change] of [
  [
    'production identity',
    (c) => {
      c.identifier = 'com.talkqte.desktop';
    },
  ],
  [
    'ambient capability file',
    (c) => {
      c.app.security.capabilities.push('main');
    },
  ],
  [
    'remote webview',
    (c) => {
      c.app.security.csp += '; connect-src https:';
    },
  ],
  [
    'companion fixture mutation',
    (c) => {
      c.app.security.capabilities[1].permissions.push(
        'allow-native-fixture-fault',
      );
    },
  ],
])
  test('refuses ' + name, () => {
    const c = structuredClone(config);
    change(c);
    assert.ok(review(c, commands).length);
  });
test('refuses credential command even when ACL is expanded to match', () => {
  const c = structuredClone(config);
  c.app.security.capabilities[0].permissions.push('allow-provider-keys-status');
  assert.ok(
    review(c, [...commands, 'provider_keys_status']).some((s) =>
      s.includes('external/personal'),
    ),
  );
});

test('refuses live_status credential-presence lookup even with matching ACL', () => {
  const c = structuredClone(config);
  c.app.security.capabilities[0].permissions.push('allow-live-status');
  assert.ok(
    review(c, [...commands, 'live_status']).some((s) =>
      s.includes('external/personal'),
    ),
  );
});

test('sandbox entitlement policy refuses a network exception', () => {
  const xml = readFileSync(
    new URL(
      '../src-tauri/native-acceptance.entitlements.plist',
      import.meta.url,
    ),
    'utf8',
  );
  assert.deepEqual(reviewEntitlements(xml), []);
  assert.ok(
    reviewEntitlements(
      xml.replace(
        '</dict>',
        '<key>com.apple.security.network.client</key><true/></dict>',
      ),
    ).length,
  );
});

// The saved seed reuses a closed selector on the existing fixture command. It
// must not acquire an additional command, permission, or webview capability.
test('saved fixture keeps the exact four fixture commands on the main window', () => {
  assert.deepEqual(
    commands.filter((name) => name.startsWith('native_fixture_')).sort(),
    [
      'native_fixture_fault',
      'native_fixture_issue',
      'native_fixture_observe',
      'native_fixture_step',
    ],
  );
  const main = config.app.security.capabilities.find((c) =>
    c.windows.includes('main'),
  );
  const cue = config.app.security.capabilities.find((c) =>
    c.windows.includes('cue'),
  );
  for (const name of commands.filter((name) =>
    name.startsWith('native_fixture_'),
  )) {
    const permission = 'allow-' + name.replaceAll('_', '-');
    assert.ok(main.permissions.includes(permission));
    assert.ok(!cue.permissions.includes(permission));
  }
});

test('refuses adding a separate seed command even with a matching permission', () => {
  const c = structuredClone(config);
  c.app.security.capabilities[0].permissions.push('allow-native-fixture-seed');
  assert.ok(review(c, [...commands, 'native_fixture_seed']).length);
});

// Static driver policy: review the startup path, not a simulated media run.
test('driver startup only mounts controls and does not invoke seed or start', () => {
  const driver = readFileSync(
    new URL('../src-tauri/src/native_acceptance/driver.js', import.meta.url),
    'utf8',
  );
  const mount = driver.slice(driver.indexOf('  function mount()'));
  assert.ok(mount.startsWith('  function mount()'));
  assert.ok(!/invoke\(|steps\.seedKnownTurn\(|steps\.baseline\(/.test(mount));
  assert.ok(
    driver.includes(
      "await invoke('native_fixture_step', { mode: 'seedKnownTurn' })",
    ),
  );
  assert.ok(
    driver.includes(
      'seeded = { receipt: evidence.fixtureId, id: seed.outcome.log.meetingId }',
    ),
  );
});
