// The phone cue test page (phone-cue.html, src/phone-cue) is for the
// development server only: it shows an invented cue and must never ship.
// This runs at the end of `npm run build` and fails when the built app
// contains any of it.
//
//   node scripts/check-phone-cue-not-built.mjs [built folder]
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isMain } from './is-main.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');

/** Text only the page has: its file and class names (every class and id it
 * adds starts with `phone-cue`), and the words of its invented cue. */
export const MARKERS = ['phone-cue', 'marquee before Friday'];

function files(dir, found = []) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) files(path, found);
    else found.push(path);
  }
  return found;
}

/** Every trace of the page in a built folder, as lines to print. A folder
 * that is missing or is not a built app is itself a failure: a check that
 * looked at nothing must not pass. */
export function findPhoneCue(dist) {
  if (!existsSync(dist) || !statSync(dist).isDirectory())
    return [`${dist}: no built app to check; run the build first`];
  if (!existsSync(join(dist, 'index.html')))
    return [`${dist}: not a built app (no index.html)`];
  const found = [];
  for (const path of files(dist)) {
    const name = relative(dist, path);
    for (const marker of MARKERS) {
      if (name.toLowerCase().includes(marker.toLowerCase()))
        found.push(`${name}: the file name contains "${marker}"`);
      if (readFileSync(path).includes(marker))
        found.push(`${name}: contains "${marker}"`);
    }
  }
  return found;
}

if (isMain(import.meta.url)) {
  const dist = process.argv[2] ?? join(root, 'dist');
  const found = findPhoneCue(dist);
  if (found.length) {
    console.error(
      'The phone cue test page is for the development server only, but the built app contains it:',
    );
    for (const line of found) console.error(`  ${line}`);
    process.exit(1);
  }
  console.log('The built app does not contain the phone cue test page.');
}
