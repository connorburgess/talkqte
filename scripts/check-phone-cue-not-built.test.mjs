import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import { findPhoneCue } from './check-phone-cue-not-built.mjs';

const SCRIPTS = dirname(fileURLToPath(import.meta.url));
const ROOT = join(SCRIPTS, '..');

/** A stand-in for a built app: the entry page and one script. */
function built(t, extra = {}) {
  const dist = mkdtempSync(join(tmpdir(), 'built-'));
  t.after(() => rmSync(dist, { recursive: true, force: true }));
  mkdirSync(join(dist, 'assets'));
  writeFileSync(
    join(dist, 'index.html'),
    '<div id="root"></div><script src="/assets/index-a1.js"></script>',
  );
  writeFileSync(join(dist, 'assets', 'index-a1.js'), 'render("notebook")');
  for (const [name, text] of Object.entries(extra))
    writeFileSync(join(dist, name), text);
  return dist;
}

const check = (dist) =>
  spawnSync(
    process.execPath,
    [join(SCRIPTS, 'check-phone-cue-not-built.mjs'), dist],
    { encoding: 'utf8' },
  );

test('a built app without the page passes', (t) => {
  const dist = built(t);
  assert.deepEqual(findPhoneCue(dist), []);
  assert.equal(check(dist).status, 0);
});

test('the page copied into the built app fails, naming the file', (t) => {
  const dist = built(t, { 'phone-cue.html': '<div id="root"></div>' });
  const run = check(dist);
  assert.equal(run.status, 1);
  assert.match(run.stderr, /phone-cue\.html: the file name contains/);
});

test('the page bundled into a script fails, whatever the file is called', (t) => {
  const dist = built(t, {
    'assets/chunk-b2.js': 'x("main",{className:"phone-cue-page"})',
  });
  const run = check(dist);
  assert.equal(run.status, 1);
  assert.match(run.stderr, /assets\/chunk-b2\.js: contains "phone-cue"/);
});

test('the invented cue alone fails', (t) => {
  const dist = built(t, {
    'assets/chunk-c3.js': 'q="Who confirms the marquee before Friday?"',
  });
  assert.equal(check(dist).status, 1);
});

test('its styles in the built stylesheet fail', (t) => {
  const dist = built(t, {
    'assets/index-d4.css': '.phone-cue-shell{height:19rem}',
  });
  assert.equal(check(dist).status, 1);
});

test('a missing or empty folder fails: nothing was checked', (t) => {
  const dist = built(t);
  assert.equal(check(join(dist, 'nowhere')).status, 1);
  assert.equal(check(join(dist, 'assets')).status, 1);
});

test('the markers are in the page itself, so the check can find it', () => {
  // If the page's names or its cue change, the check must change with them.
  const page = readFileSync(
    join(ROOT, 'src/phone-cue/PhoneCuePage.tsx'),
    'utf8',
  );
  const styles = readFileSync(
    join(ROOT, 'src/phone-cue/phone-cue.css'),
    'utf8',
  );
  const cue = readFileSync(join(ROOT, 'src/phone-cue/cueClock.ts'), 'utf8');
  assert.match(page, /className="phone-cue-page"/);
  assert.match(cue, /marquee before Friday/);
  // Every rule in the page's stylesheet is under the page's own class.
  assert.match(styles, /^\.phone-cue-page /m);
});

test('the build runs the check, and the entry page is not a build input', () => {
  const scripts = JSON.parse(
    readFileSync(join(ROOT, 'package.json'), 'utf8'),
  ).scripts;
  assert.match(
    scripts.build,
    /vite build && node scripts\/check-phone-cue-not-built\.mjs$/,
  );
  // Only index.html is built: the configuration names no other page.
  const config = readFileSync(join(ROOT, 'vite.config.ts'), 'utf8');
  assert.doesNotMatch(config, /phone-cue|rollupOptions|rolldownOptions/);
});
