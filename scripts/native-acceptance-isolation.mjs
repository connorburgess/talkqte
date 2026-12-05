// Source/configuration policy only. This does not launch or compile the host.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isMain } from './is-main.mjs';

export function review(config, commands) {
  const errors = [];
  if (config.identifier !== 'com.talkqte.native-acceptance')
    errors.push('private identifier required');
  if (config.productName !== 'TalkQTE Synthetic Acceptance')
    errors.push('private bundle name required');
  if (config.app.windows.length)
    errors.push('windows must be created after synthetic state management');
  if (config.build.devUrl != null) errors.push('no development HTTP server');
  if (
    config.bundle.macOS.entitlements !== 'native-acceptance.entitlements.plist'
  )
    errors.push('private sandbox entitlements required');
  const caps = config.app.security.capabilities;
  if (caps.length !== 2 || !caps.every((c) => typeof c === 'object'))
    errors.push('only two inline capabilities');
  const main = caps.find((c) => c.identifier === 'native-acceptance-main');
  const cue = caps.find((c) => c.identifier === 'native-acceptance-cue');
  const events = ['core:event:allow-listen', 'core:event:allow-unlisten'];
  const expected = [
    ...events,
    ...commands.map((c) => 'allow-' + c.replaceAll('_', '-')),
  ].sort();
  if (JSON.stringify(main?.permissions.toSorted()) !== JSON.stringify(expected))
    errors.push('main ACL differs from explicit command list');
  if (
    JSON.stringify(main?.windows) !== '["main"]' ||
    JSON.stringify(cue?.windows) !== '["cue"]'
  )
    errors.push('window labels must be exact');
  const cueExpected = [
    ...events,
    'allow-snapshot',
    'allow-set-overlay',
    'allow-set-live-cues-paused',
    'allow-respond-to-end-prompt',
  ].sort();
  if (
    JSON.stringify(cue?.permissions.toSorted()) !== JSON.stringify(cueExpected)
  )
    errors.push('cue capability widened');
  if (new Set(commands).size !== commands.length)
    errors.push('duplicate commands');
  for (const cmd of commands) {
    if (
      cmd === 'live_status' ||
      /provider|key|calendar|camera|microphone|granola|fireflies|update$|export|import|pick_|permission|login/.test(
        cmd,
      )
    )
      errors.push('external/personal command: ' + cmd);
  }
  if (commands.filter((c) => c.startsWith('native_fixture_')).length !== 4)
    errors.push('fixture commands must stay separate and bounded');
  if (/https:|wss:|\*/.test(config.app.security.csp))
    errors.push('external or wildcard CSP');
  return errors;
}

export function reviewEntitlements(xml) {
  const keys = [...xml.matchAll(/<key>([^<]+)<\/key>/g)].map((m) => m[1]);
  return JSON.stringify(keys) === '["com.apple.security.app-sandbox"]' &&
    /<key>com.apple.security.app-sandbox<\/key>\s*<true\s*\/>/.test(xml)
    ? []
    : ['only App Sandbox true is permitted; no resource exceptions'];
}

if (isMain(import.meta.url)) {
  const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
  const config = JSON.parse(
    readFileSync(resolve(root, 'src-tauri/tauri.acceptance.conf.json'), 'utf8'),
  );
  const commands = [
    ...readFileSync(
      resolve(root, 'src-tauri/native_acceptance_manifest.rs'),
      'utf8',
    ).matchAll(/"([a-z_]+)"/g),
  ].map((m) => m[1]);
  const errors = [
    ...review(config, commands),
    ...reviewEntitlements(
      readFileSync(
        resolve(root, 'src-tauri/native-acceptance.entitlements.plist'),
        'utf8',
      ),
    ),
  ];
  if (errors.length) {
    process.stderr.write(errors.join('\n') + '\n');
    process.exitCode = 1;
  } else
    process.stdout.write(
      `Reviewed ${commands.length} explicit commands and two inline capabilities; no execution evidence implied.\n`,
    );
}
