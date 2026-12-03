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
