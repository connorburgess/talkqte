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
// Ordinary events keep both lanes. Focused host dispatches (and orphan host
// pins) must not allocate browsers or weaken their ordinary required aggregate.
const ordinaryInputs =
  "(github.event_name != 'workflow_dispatch' || (!inputs.native_host_unit_tests && inputs.expected_host_tool_sha == '' && inputs.expected_host_source_sha == ''))";
const browserSelection = `${ordinaryInputs} && (${normalSelection})`;

test('both existing browser projects run independently within the existing runner bounds', () => {
  assert.ok(projects.includes(`    if: ${browserSelection}\n`));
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
    aggregate.includes(`    if: \${{ always() && ${browserSelection} }}\n`),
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
    const selection =
      id === 'macos' ? `(${normalSelection})` : browserSelection;
    assert.ok(
      job(id).includes(
        `    if: ${selection} && needs.changes.outputs.native == 'true'\n`,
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

function firstPython(body) {
  const match = body.match(
    /python3 - <<'PYTHON'\n([\s\S]*?)\n          PYTHON/,
  );
  assert.ok(match, 'Missing actual inline input validator');
  return match[1]
    .split('\n')
    .map((line) => line.slice(10))
    .join('\n');
}

test('actual host input validator preserves ordinary mode and rejects mixed or orphan pins', () => {
  const script = firstPython(job('changes'));
  const tool = 'a'.repeat(40);
  const source = '070cdbbd8f72011291df2c205491a2e3cfb11c5b';
  const cases = [
    ['pull_request', '', '', '', '', true],
    ['push', '', '', '', '', true],
    ['workflow_dispatch', 'false', '', '', '', true],
    ['workflow_dispatch', 'true', tool, source, '', true],
    ['workflow_dispatch', 'false', tool, '', '', false],
    ['workflow_dispatch', 'false', '', source, '', false],
    ['workflow_dispatch', 'true', '', source, '', false],
    ['workflow_dispatch', 'true', tool, '', '', false],
    ['workflow_dispatch', 'true', tool, source, 'legacy', false],
    ['workflow_dispatch', 'true', 'bad', source, '', false],
    ['workflow_dispatch', 'true', tool, 'bad', '', false],
    ['workflow_dispatch', 'invalid', '', '', '', false],
    ['pull_request', 'true', tool, source, '', false],
  ];
  for (const [
    event,
    host,
    requestedTool,
    requestedSource,
    lab,
    accepted,
  ] of cases) {
    const child = spawnSync('python3', ['-c', script], {
      env: {
        PATH: process.env.PATH,
        PYTHONDONTWRITEBYTECODE: '1',
        EVENT: event,
        HOST: host,
        TOOL: requestedTool,
        SOURCE: requestedSource,
        LAB: lab,
        GITHUB_SHA: tool,
        WORKFLOW_SHA: tool,
      },
      encoding: 'utf8',
      timeout: 5000,
    });
    assert.equal(child.error, undefined);
    assert.equal(
      child.status === 0,
      accepted,
      JSON.stringify({ event, host, lab }),
    );
  }
  for (const key of ['GITHUB_SHA', 'WORKFLOW_SHA']) {
    const child = spawnSync('python3', ['-c', script], {
      env: {
        PATH: process.env.PATH,
        PYTHONDONTWRITEBYTECODE: '1',
        EVENT: 'workflow_dispatch',
        HOST: 'true',
        TOOL: tool,
        SOURCE: source,
        LAB: '',
        GITHUB_SHA: tool,
        WORKFLOW_SHA: tool,
        [key]: 'b'.repeat(40),
      },
      encoding: 'utf8',
      timeout: 5000,
    });
    assert.equal(child.error, undefined);
    assert.notEqual(child.status, 0, key);
  }
});

test('legacy first guard refuses each host pin independently before native setup', () => {
  const first = job('lab-artifact').split('      - uses:')[0];
  const script = first
    .split('        run: |\n')[1]
    .split('\n')
    .filter((line) => line.startsWith('          '))
    .map((line) => line.slice(10))
    .join('\n');
  assert.ok(script.includes('exit 1'));
  const legacy = 'c329b2b511095a8e46c371a765033e1fd8ff82ea';
  const cases = [
    ['', '', '', legacy, true],
    ['false', '', '', legacy, true],
    ['true', '', '', legacy, false],
    ['invalid', '', '', legacy, false],
    ['false', 'orphan', '', legacy, false],
    ['false', '', 'orphan', legacy, false],
    ['false', 'orphan', 'orphan', legacy, false],
    ['false', '', '', 'wrong-source', false],
  ];
  for (const [host, tool, source, requested, accepted] of cases) {
    const child = spawnSync(
      '/bin/bash',
      ['-e', '-c', `uname() { printf 'arm64\\n'; }\n${script}\necho ADMITTED`],
      {
        env: {
          PATH: process.env.PATH,
          HOST_MODE: host,
          HOST_TOOL: tool,
          HOST_SOURCE: source,
          NATIVE_SHA: legacy,
          REQUESTED_NATIVE_SHA: requested,
        },
        encoding: 'utf8',
        timeout: 5000,
      },
    );
    assert.equal(child.error, undefined);
    assert.equal(child.status === 0, accepted);
    assert.equal(child.stdout.includes('ADMITTED'), accepted);
  }
});
