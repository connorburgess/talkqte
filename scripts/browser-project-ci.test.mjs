import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';

const workflow = readFileSync(
  new URL('../.github/workflows/checks.yml', import.meta.url),
  'utf8',
);
function job(id) {
  const match = workflow.match(
    new RegExp(
      `^  ${id}:\\n([\\s\\S]*?)(?=^  [a-z][a-z-]*:|$(?![\\s\\S]))`,
      'm',
    ),
  );
  assert.ok(match, `Missing job ${id}`);
  return match[1];
}
const projects = job('frontend-projects');
const aggregate = job('frontend');
const normalSelection =
  "github.event_name != 'workflow_dispatch' || inputs.lab_native_sha == ''";

test('both existing browser projects run independently within the existing runner bounds', () => {
  assert.ok(projects.includes(`    if: ${normalSelection}\n`));
  assert.match(
    projects,
    /fail-fast: false\n      max-parallel: 2\n      matrix:\n        browser: \[chromium, webkit\]/,
  );
  assert.match(projects, /runs-on: ubuntu-24\.04\n    timeout-minutes: 35/);
  assert.match(
    projects,
    /image: mcr\.microsoft\.com\/playwright:v1\.65\.0-noble@sha256:9beb546099e11f52d62e505537914870e01a67e0e6b00ae41da4775324e73dbe/,
  );
  const browserStep = projects
    .split('\n')
    .find((line) => line.includes('- run: npm test'));
  assert.equal(
    browserStep,
    '      - run: npm test -- --project=${{ matrix.browser }} --workers=2',
  );
  // Browser execution is unconditional within each normal matrix lane.
  assert.match(
    projects,
    /run: node --test scripts\/browser-project-ci\.test\.mjs\n      - run: npm test/,
  );
  assert.doesNotMatch(
    projects,
    /continue-on-error|max-failures|--grep|--retries|--shard/,
  );
  assert.match(
    projects,
    /name: playwright-traces-\$\{\{ matrix.browser \}\}-\$\{\{ github.run_attempt \}\}/,
  );
});

test('every common check and build runs once on Chromium while both lanes install dependencies', () => {
  const common = [
    'npm run test:contributions',
    'npm run test:cue-lab',
    'PYTHONDONTWRITEBYTECODE=1 python3 scripts/lab-hosted-artifact.test.py',
    'npm run test:cue-cases',
    'npm run test:docs',
    'npm run test:borders',
    'npm run check:borders',
    'npm run test:release',
    'npm run format:check',
    'npm run build',
    'node --test scripts/browser-project-ci.test.mjs',
  ];
  for (const command of common) {
    assert.equal(
      projects.split(`        run: ${command}\n`).length - 1,
      1,
      command,
    );
    assert.ok(
      projects.includes(
        `      - if: matrix.browser == 'chromium'\n        run: ${command}\n`,
      ),
      command,
    );
  }
  assert.equal(projects.split('      - run: npm ci\n').length - 1, 1);
  assert.equal(aggregate.includes('npm ci'), false);
});

test('required aggregate runs after failure but preserves lab-only exclusion', () => {
  assert.ok(aggregate.includes('    name: Frontend and browser behavior\n'));
  assert.ok(aggregate.includes('    needs: frontend-projects\n'));
  assert.ok(
    aggregate.includes(`    if: \${{ always() && (${normalSelection}) }}\n`),
  );
  assert.ok(
    aggregate.includes(
      '          BROWSER_RESULT: ${{ needs.frontend-projects.result }}\n',
    ),
  );
  assert.doesNotMatch(aggregate, /continue-on-error/);
});

test('actual aggregate shell rejects failed, cancelled, skipped and unknown dependencies', () => {
  const script = aggregate
    .split('        run: |\n')[1]
    .split('\n')
    .filter((line) => line.startsWith('          '))
    .map((line) => line.slice(10))
    .join('\n');
  assert.ok(script.includes('exit 1'));
  for (const result of [
    'success',
    'failure',
    'cancelled',
    'skipped',
    '',
    'unknown',
  ]) {
    const child = spawnSync('/bin/sh', ['-eu', '-c', script], {
      env: { ...process.env, BROWSER_RESULT: result },
      encoding: 'utf8',
    });
    assert.equal(
      child.status,
      result === 'success' ? 0 : 1,
      `${result}: ${child.stderr}`,
    );
  }
});

test('native selection and exact-source lab dispatch remain separate from browser scheduling', () => {
  for (const id of ['macos', 'windows']) {
    assert.ok(
      job(id).includes(
        `    if: (${normalSelection}) && needs.changes.outputs.native == 'true'\n`,
      ),
    );
    assert.ok(job(id).includes('    needs: changes\n'));
  }
  assert.ok(job('changes').includes(`    if: ${normalSelection}\n`));
  assert.ok(
    job('lab-artifact').includes(
      "    if: github.event_name == 'workflow_dispatch' && inputs.lab_native_sha != ''\n",
    ),
  );
});
