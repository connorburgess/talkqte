import assert from 'node:assert/strict';
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { execFile, spawnSync } from 'node:child_process';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { combine, describe, testsIn } from './browser-parts.mjs';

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

const partList = projects.match(/^        part: \[([\d, ]+)\]$/m);
assert.ok(partList, 'Missing browser parts');
const partNumbers = partList[1].split(', ').map(Number);
const partCount = partNumbers.length;

test('both browser projects run in numbered parts within the runner bounds', () => {
  assert.ok(projects.includes(`    if: ${browserSelection}\n`));
  assert.ok(
    projects.includes(
      `    name: Browser behavior (\${{ matrix.browser }}, part \${{ matrix.part }} of ${partCount})\n`,
    ),
  );
  assert.deepEqual(
    partNumbers,
    Array.from({ length: partCount }, (_, index) => index + 1),
  );
  assert.match(
    projects,
    /fail-fast: false\n      matrix:\n        browser: \[chromium, webkit\]\n/,
  );
  // Nothing may add or remove single combinations, or hold parts back.
  assert.doesNotMatch(projects, /exclude:|include:|max-parallel/);
  assert.match(projects, /\n    timeout-minutes: 20\n/);
  assert.match(
    projects,
    /image: mcr\.microsoft\.com\/playwright:v1\.65\.0-noble@sha256:9beb546099e11f52d62e505537914870e01a67e0e6b00ae41da4775324e73dbe/,
  );
  // Browser execution is unconditional within each part.
  assert.ok(
    projects.includes(
      '        run: node --test scripts/browser-project-ci.test.mjs\n' +
        '      - id: browser\n' +
        `        run: npm test -- --project=\${{ matrix.browser }} --shard=\${{ matrix.part }}/${partCount} --workers=2 --reporter=list,json\n` +
        '        env:\n',
    ),
  );
  assert.equal(projects.split('npm test').length - 1, 1);
  assert.doesNotMatch(
    projects,
    /continue-on-error|max-failures|--grep|--retries/,
  );
});

test('each part saves its results and traces under its own name', () => {
  const part = `\${{ matrix.browser }}-\${{ matrix.part }}-of-${partCount}-attempt-\${{ github.run_attempt }}`;
  for (const line of [
    `          PLAYWRIGHT_JSON_OUTPUT_FILE: browser-results/${part}.json\n`,
    `          name: browser-results-${part}\n          path: browser-results/\n          if-no-files-found: error\n`,
    "        if: ${{ !cancelled() && steps.browser.outcome != 'skipped' }}\n",
    '          name: playwright-traces-${{ matrix.browser }}-${{ matrix.part }}-${{ github.run_attempt }}\n',
  ])
    assert.ok(projects.includes(line), line);
});

test('every common check and build runs once on the first Chromium part while every part installs dependencies', () => {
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
        `      - if: matrix.browser == 'chromium' && matrix.part == 1\n        run: ${command}\n`,
      ),
      command,
    );
  }
  assert.equal(projects.split('      - run: npm ci\n').length - 1, 1);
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
  // The full list comes from Playwright itself, never from the parts.
  assert.ok(
    aggregate.includes(
      '          pattern: browser-results-*\n          path: browser-results\n          merge-multiple: true\n',
    ),
  );
  assert.ok(
    aggregate.includes(
      '          npx playwright test --list --reporter=json > full-list.json\n' +
        '          node scripts/browser-parts.mjs full-list.json browser-results\n' +
        // Checked even when the totals could not be made.
        '      - name: Require every browser part\n        if: always()\n',
    ),
  );
});

test('actual aggregate shell rejects failed, cancelled, skipped and unknown dependencies', () => {
  const script = aggregate
    .split('      - name: Require every browser part\n')[1]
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

const root = fileURLToPath(new URL('..', import.meta.url));
async function listTests(...options) {
  const { stdout } = await promisify(execFile)(
    process.execPath,
    [
      'node_modules/@playwright/test/cli.js',
      'test',
      '--list',
      '--reporter=json',
      ...options,
    ],
    {
      cwd: root,
      env: { ...process.env, CI: '1', PLAYWRIGHT_JSON_OUTPUT_FILE: '' },
      maxBuffer: 64 * 1024 ** 2,
    },
  );
  return JSON.parse(stdout);
}

function eachTest(report, change) {
  const walk = (suite) => {
    for (const spec of suite.specs ?? []) spec.tests.forEach(change);
    for (const child of suite.suites ?? []) walk(child);
  };
  report.suites.forEach(walk);
}

test('the parts of each engine are the full test list, and any gap is refused', async (t) => {
  const list = await listTests();
  const lists = await Promise.all(
    ['chromium', 'webkit'].flatMap((engine) =>
      partNumbers.map(async (part) => ({
        name: `${engine}-${part}-attempt-1.json`,
        attempt: 1,
        report: await listTests(
          `--project=${engine}`,
          `--shard=${part}/${partCount}`,
        ),
      })),
    ),
  );
  // A listing runs nothing, which must not pass as a result.
  assert.ok(
    combine(list, lists).problems.some((line) => line.includes('did not run')),
  );
  // The same parts as if every listed test had passed.
  const passed = structuredClone(lists);
  for (const { report } of passed)
    eachTest(report, (entry) => {
      entry.status = 'expected';
      entry.results = [{ status: 'passed' }];
    });
  const { engines, problems } = combine(list, passed);
  assert.deepEqual(problems, []);
  assert.deepEqual(
    engines.map(({ engine }) => engine),
    ['chromium', 'webkit'],
  );
  for (const engine of engines) {
    assert.ok(engine.listed > 1000, describe(engine));
    assert.equal(engine.passed, engine.listed);
    assert.equal(
      engine.parts.reduce((sum, part) => sum + part.tests, 0),
      engine.listed,
    );
    t.diagnostic(describe(engine));
  }

  const refuses = (change, expected) => {
    const parts = structuredClone(passed);
    const result = combine(list, change(parts) ?? parts);
    assert.ok(
      result.problems.some((line) => expected.test(line)),
      `${expected}: ${result.problems.slice(0, 3).join('\n')}`,
    );
    return result;
  };
  // A missing part, wherever it is, and a missing engine.
  for (let index = 0; index < passed.length; index++)
    refuses((parts) => parts.toSpliced(index, 1), /in no part: /);
  refuses((parts) => parts.toSpliced(1, 1), /chromium: part 2 of \d+ has no/);
  refuses((parts) => parts.slice(0, partCount), /webkit: no part has a result/);
  refuses(() => [], /chromium: no part has a result/);
  // A part that lost a test, or ran another part's tests as well.
  refuses((parts) => {
    parts[0].report.suites.shift();
  }, /chromium: in no part: /);
  refuses((parts) => {
    parts[0].report.suites.push(parts[1].report.suites.at(-1));
  }, /chromium: ran 2 times: /);
  refuses((parts) => {
    parts[1].report.config.shard.total += 1;
  }, /disagree on how many/);
  refuses((parts) => [...parts, parts[0]], /report the same part/);
  refuses((parts) => {
    parts[0].report.errors = [{ message: 'Fictional crash' }];
  }, /errors outside its tests/);
  // Failed and flaky tests stay visible, by name and in the total.
  for (const [status, field] of [
    ['unexpected', 'failed'],
    ['flaky', 'flaky'],
  ]) {
    const result = refuses(
      (parts) => {
        let first = true;
        eachTest(parts[0].report, (entry) => {
          if (first) entry.status = status;
          first = false;
        });
      },
      new RegExp(`chromium: ${field}: `),
    );
    assert.equal(result.engines[0][field], 1);
    assert.equal(result.engines[1][field], 0);
  }
  // A re-run of one part replaces its earlier attempt.
  const rerun = structuredClone(passed);
  const broken = structuredClone(passed[0]);
  broken.report.errors = [{ message: 'Fictional crash' }];
  rerun.push({ ...rerun[0], name: 'chromium-1-attempt-2.json', attempt: 2 });
  rerun[0] = broken;
  assert.deepEqual(combine(list, rerun).problems, []);
  assert.equal(testsIn(list).length, engines[0].listed + engines[1].listed);

  // The command CI runs, on files as CI names them.
  const temp = mkdtempSync(join(tmpdir(), 'browser-parts-'));
  try {
    const results = join(temp, 'results');
    mkdirSync(results);
    writeFileSync(join(temp, 'list.json'), JSON.stringify(list));
    for (const { name, report } of passed)
      writeFileSync(join(results, name), JSON.stringify(report));
    const run = () =>
      spawnSync(
        process.execPath,
        ['scripts/browser-parts.mjs', join(temp, 'list.json'), results],
        {
          cwd: root,
          env: {
            ...process.env,
            GITHUB_STEP_SUMMARY: join(temp, 'summary.md'),
          },
          encoding: 'utf8',
        },
      );
    const complete = run();
    assert.equal(complete.status, 0, complete.stderr);
    assert.match(
      readFileSync(join(temp, 'summary.md'), 'utf8'),
      /- webkit: \d+ tests, \d+ passed, 0 failed, 0 flaky, 0 skipped/,
    );
    rmSync(join(results, passed.at(-1).name));
    const missing = run();
    assert.equal(missing.status, 1);
    assert.match(missing.stdout, /::error::webkit: part \d+ of \d+ has no/);
    rmSync(results, { recursive: true });
    assert.notEqual(run().status, 0);
  } finally {
    rmSync(temp, { recursive: true, force: true });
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
  const source = '772cc2dce03bc661f0e36153379cc08f5b2e939b';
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

test('first host admission waits a bounded time for load to settle and then fails closed', () => {
  const step = job('macos').split(
    '      - name: Pin host unit tool and admit initial resources\n',
  )[1];
  assert.ok(
    step.startsWith(
      "        if: ${{ github.event_name == 'workflow_dispatch' && inputs.native_host_unit_tests }}\n        timeout-minutes: 9\n",
    ),
  );
  const script = firstPython(step);
  assert.match(script, /^interval, ceiling = 15, 480$/m);
  // Fake clock, load samples, disk and Git only; the step's own Python runs.
  const harness = `
import collections, json, os, shutil, subprocess, sys, time
samples = json.loads(os.environ["LOADS"]); clock = [0.0]; sleeps = []
def loadavg():
    values = samples.pop(0) if len(samples) > 1 else samples[0]
    return tuple(float("nan") if value is None else value for value in values)
def sleep(seconds):
    sleeps.append(seconds); clock[0] += seconds
os.getloadavg = loadavg
time.sleep = sleep
time.monotonic = lambda: clock[0]
usage = collections.namedtuple("usage", "total used free")
shutil.disk_usage = lambda path: usage(0, 0, int(os.environ["FREE"]))
subprocess.check_output = lambda args, text: os.environ["EXPECTED_TOOL"] if "rev-parse" in args else ""
try:
    exec(compile(sys.argv[1], "step", "exec"), {"__name__": "__main__"})
finally:
    print(json.dumps({"sleeps": sleeps}), file=sys.stderr)
`;
  const tool = 'a'.repeat(40);
  const run = (loads, free = 50 * 1024 ** 3) => {
    const temp = mkdtempSync(join(tmpdir(), 'host-admission-'));
    try {
      const child = spawnSync('python3', ['-c', harness, script], {
        env: {
          PATH: process.env.PATH,
          PYTHONDONTWRITEBYTECODE: '1',
          LOADS: JSON.stringify(loads),
          FREE: String(free),
          EXPECTED_TOOL: tool,
          GITHUB_SHA: tool,
          WORKFLOW_SHA: tool,
          EXPECTED_SOURCE: '772cc2dce03bc661f0e36153379cc08f5b2e939b',
          LAB_SOURCE: '',
          RUNNER_TEMP: temp,
          GITHUB_ENV: join(temp, 'env'),
        },
        encoding: 'utf8',
        timeout: 5000,
      });
      assert.equal(child.error, undefined);
      const record = child.stderr.match(/^\{"sleeps": .*\}$/m);
      assert.ok(record, child.stderr);
      const sleeps = JSON.parse(record[0]).sleeps;
      // The scratch root is published before any wait, so cleanup can find it.
      assert.match(readFileSync(join(temp, 'env'), 'utf8'), /^HOST_UNIT_ROOT=/);
      return { status: child.status, sleeps, stdout: child.stdout };
    } finally {
      rmSync(temp, { recursive: true, force: true });
    }
  };
  const settled = [1, 1, 1];
  const ready = run([settled]);
  assert.equal(ready.status, 0);
  assert.deepEqual(ready.sleeps, []);
  const late = run([[15.5, 32.8, 17.8], [19, 25, 18], settled]);
  assert.equal(late.status, 0);
  assert.deepEqual(late.sleeps, [15, 15]);
  assert.match(late.stdout, /"phase": "initial-settle", "waited_seconds": 30/);
  const never = run([[98, 40, 25]]);
  assert.notEqual(never.status, 0);
  assert.equal(never.sleeps.length, 32);
  assert.ok(never.sleeps.reduce((a, b) => a + b, 0) <= 480);
  // null stands for NaN, which JSON cannot carry.
  assert.notEqual(run([[null, 1, 1]]).status, 0);
  assert.notEqual(run([settled], 14 * 1024 ** 3).status, 0);
});

test('host result checks accept real clean Node and libtest summaries and refuse skip or todo', () => {
  const source = job('macos').match(
    /python3 - "\$HOST_UNIT_PHASE" "\$\{codes\[0\]\}" "\$\{codes\[1\]\}" <<'PYTHON'\n([\s\S]*?)\n {10}PYTHON/,
  );
  assert.ok(source, 'Missing actual host result check');
  const script = source[1]
    .split('\n')
    .map((line) => line.slice(10))
    .join('\n');
  const names = (phase) =>
    JSON.parse(
      script
        .match(
          new RegExp(`name == "${phase}":\\n\\s+expected = (\\[[^\\]]*\\])`),
        )[1]
        .replaceAll("'", '"'),
    );
  const check = (phase, log) => {
    const root = mkdtempSync(join(tmpdir(), 'host-result-'));
    try {
      writeFileSync(join(root, 'receipt.json'), '{"boundaries": []}');
      writeFileSync(join(root, `${phase}.log`), log);
      const child = spawnSync('python3', ['-c', script, phase, '0', '0'], {
        env: {
          PATH: process.env.PATH,
          PYTHONDONTWRITEBYTECODE: '1',
          HOST_UNIT_ROOT: root,
        },
        encoding: 'utf8',
        timeout: 5000,
      });
      assert.equal(child.error, undefined);
      return child.status;
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  };
  // Shape of a real `node --test --test-reporter=tap` run in this repository's CI.
  const tap = (directive = {}, summary = {}) => {
    const counts = {
      tests: 11,
      suites: 0,
      pass: 11,
      fail: 0,
      cancelled: 0,
      skipped: 0,
      todo: 0,
      ...summary,
    };
    return [
      'TAP version 13',
      ...names('policy-tests').flatMap((name, index) => [
        `# Subtest: ${name}`,
        `ok ${index + 1} - ${name}${directive[index] ?? ''}`,
        '  ---',
        '  duration_ms: 1.25',
        "  type: 'test'",
        '  ...',
      ]),
      '1..11',
      ...Object.entries(counts).map(([key, value]) => `# ${key} ${value}`),
      '# duration_ms 149.946028',
      '',
    ].join('\n');
  };
  assert.equal(check('policy-tests', tap()), 0);
  assert.notEqual(
    check('policy-tests', tap({ 3: ' # SKIP' }, { pass: 10, skipped: 1 })),
    0,
  );
  assert.notEqual(
    check('policy-tests', tap({ 3: ' # TODO' }, { pass: 10, todo: 1 })),
    0,
  );
  // Each refusal holds on its own even when the other counts look clean.
  assert.notEqual(check('policy-tests', tap({ 3: ' # SKIP' })), 0);
  assert.notEqual(check('policy-tests', tap({ 3: ' # todo' })), 0);
  assert.notEqual(check('policy-tests', tap({}, { skipped: 1 })), 0);
  assert.notEqual(check('policy-tests', tap({}, { todo: 1 })), 0);
  assert.notEqual(check('policy-tests', tap({}, { cancelled: 1 })), 0);
  assert.notEqual(check('policy-tests', tap().replace('# todo 0\n', '')), 0);
  assert.notEqual(check('policy-tests', tap({}, { pass: 10 })), 0);
  // Shape of a real filtered `cargo test --lib` run in this repository's CI.
  const libtest = (result = 'ok', summary = '26 passed; 0 failed; 0 ignored') =>
    [
      '   Compiling talkqte v0.1.0 (/Users/runner/work/talkqte/talkqte/src-tauri)',
      '    Finished `test` profile [unoptimized + debuginfo] target(s) in 4m 02s',
      '     Running unittests src/lib.rs (target/debug/deps/talkqte_lib-0123456789abcdef)',
      '',
      'running 26 tests',
      ...names('host-tests').map((name) => `test ${name} ... ${result}`),
      '',
      `test result: ok. ${summary}; 0 measured; 1526 filtered out; finished in 0.52s`,
      '',
    ].join('\n');
  assert.equal(check('host-tests', libtest()), 0);
  assert.notEqual(check('host-tests', libtest('ignored')), 0);
  assert.notEqual(
    check('host-tests', libtest('ok', '25 passed; 0 failed; 1 ignored')),
    0,
  );
});

test('host commands keep Node compile cache out of fixture scratch and cleanup still refuses leftovers', () => {
  const macos = job('macos');
  const command = macos
    .split('        run: &host-unit-command |\n')[1]
    .split('\n      - name:')[0];
  const exportLine = '          export NODE_DISABLE_COMPILE_CACHE=1\n';
  assert.ok(command.startsWith(`          set -euo pipefail\n`));
  assert.ok(command.includes(exportLine));
  assert.ok(command.indexOf(exportLine) < command.indexOf('run_selected() {'));
  // Vite calls module.enableCompileCache(), which writes to os.tmpdir(); in
  // dispatch 47503435568 that left node-compile-cache/ (1,157,868 bytes) in
  // the fixture TMPDIR. Prove the exported variable stops that write.
  const nodeRun = (extraEnv) => {
    const root = mkdtempSync(join(tmpdir(), 'host-compile-cache-'));
    try {
      const fixtures = join(root, 'fixtures');
      mkdirSync(fixtures, { mode: 0o700 });
      writeFileSync(join(root, 'mod.cjs'), 'module.exports = 1;\n');
      const child = spawnSync(
        process.execPath,
        [
          '-e',
          "require('node:module').enableCompileCache?.(); require(process.argv[1]);",
          join(root, 'mod.cjs'),
        ],
        {
          env: { PATH: process.env.PATH, TMPDIR: fixtures, ...extraEnv },
          encoding: 'utf8',
          timeout: 5000,
        },
      );
      assert.equal(child.status, 0, child.stderr);
      return spawnSync('find', [fixtures, '-mindepth', '1'], {
        encoding: 'utf8',
      }).stdout.trim();
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  };
  assert.match(nodeRun({}), /node-compile-cache/);
  assert.equal(nodeRun({ NODE_DISABLE_COMPILE_CACHE: '1' }), '');

  // The actual cleanup step still fails closed on that leftover shape.
  const step = macos.split(
    '      - name: Close only owned host unit fixture scratch and report status\n',
  )[1];
  const script = firstPython(step);
  const harness = `
import collections, os, shutil, subprocess, sys
os.getloadavg = lambda: (1.0, 1.0, 1.0)
usage = collections.namedtuple("usage", "total used free")
shutil.disk_usage = lambda path: usage(0, 0, 50 * 1024**3)
subprocess.check_output = lambda args, text: ""
exec(compile(sys.argv[1], "step", "exec"), {"__name__": "__main__"})
`;
  const cleanup = (leftover) => {
    const temp = mkdtempSync(join(tmpdir(), 'host-cleanup-'));
    try {
      const root = join(temp, 'host-unit-test');
      mkdirSync(join(root, 'fixtures'), { recursive: true, mode: 0o700 });
      const phases = ['policy-source', 'policy-tests', 'frontend-assets'];
      writeFileSync(
        join(root, 'receipt.json'),
        JSON.stringify({
          boundaries: phases.map((phase) => ({ phase: `before-${phase}` })),
          commands: phases.map((phase) => ({
            phase,
            primary_exit: 0,
            capture_exit: 0,
            oracle: 'accepted',
          })),
        }),
      );
      if (leftover) {
        const cache = join(root, 'fixtures', leftover);
        mkdirSync(cache, { recursive: true });
        writeFileSync(join(cache, '5f0b1b85'), Buffer.alloc(2604));
      }
      const child = spawnSync('python3', ['-c', harness, script], {
        env: {
          PATH: process.env.PATH,
          PYTHONDONTWRITEBYTECODE: '1',
          HOST_UNIT_ROOT: root,
          RUNNER_TEMP: temp,
        },
        encoding: 'utf8',
        timeout: 5000,
      });
      assert.equal(child.error, undefined);
      return child;
    } finally {
      rmSync(temp, { recursive: true, force: true });
    }
  };
  const clean = cleanup(null);
  assert.equal(clean.status, 0, clean.stderr);
  assert.match(clean.stdout, /"fixture_remaining_bytes": 0,/);
  const left = cleanup('node-compile-cache/v22.23.2-arm64-2b4477fa-501');
  assert.notEqual(left.status, 0);
  assert.match(left.stdout, /"fixture_remaining_bytes": 2604,/);
  assert.match(left.stderr, /Fixture\/source cleanup refused/);
});

function lastShellStep(body) {
  const script = body.split('        run: |\n').at(-1);
  assert.ok(script.startsWith('          '));
  return script
    .split('\n')
    .filter((line) => line.startsWith('          '))
    .map((line) => line.slice(10))
    .join('\n');
}

test('required platform checks report only proven skips or successful selected builds', () => {
  const report = job('native-results');
  assert.ok(
    report.includes(`    if: \${{ always() && ${browserSelection} }}\n`),
  );
  assert.ok(report.includes('    needs: [changes, macos, windows]\n'));
  assert.ok(report.includes('    name: ${{ matrix.check }}\n'));
  assert.ok(report.includes('BUILD: ${{ needs[matrix.build].result }}'));
  for (const [build, name] of [
    ['macos', 'macOS'],
    ['windows', 'Windows Arm'],
  ]) {
    assert.ok(
      report.includes(
        `- build: ${build}\n            check: ${name} Rust and desktop build\n`,
      ),
    );
  }
  const script = lastShellStep(report);
  for (const [detection, native, build, ok] of [
    ['success', 'false', 'skipped', true],
    ['success', 'true', 'success', true],
    ['failure', 'false', 'skipped', false],
    ['cancelled', 'true', 'success', false],
    ['skipped', '', 'skipped', false],
    ['success', '', 'skipped', false],
    ['success', 'unknown', 'success', false],
    ['success', 'false', 'failure', false],
    ['success', 'false', 'success', false],
    ['success', 'true', 'failure', false],
    ['success', 'true', 'cancelled', false],
    ['success', 'true', 'skipped', false],
    ['success', 'true', '', false],
  ]) {
    const child = spawnSync('/bin/bash', ['-eu', '-c', script], {
      env: { DETECTION: detection, NATIVE: native, BUILD: build },
    });
    assert.equal(
      child.status,
      ok ? 0 : 1,
      [detection, native, build].join('/'),
    );
  }
});

test('actual native detector handles docs, toolchain, renamed Rust files and missing bases', (t) => {
  const cwd = mkdtempSync(join(tmpdir(), 'talkqte-native-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const git = (...args) => {
    const child = spawnSync('git', args, { cwd, encoding: 'utf8' });
    assert.equal(child.status, 0, child.stderr);
    return child.stdout.trim();
  };
  git('init', '-q');
  function commit() {
    git('add', '.');
    git(
      '-c',
      'user.name=Fixture',
      '-c',
      'user.email=fixture@example.invalid',
      '-c',
      'commit.gpgsign=false',
      'commit',
      '-qm',
      'test: fixture',
    );
    return git('rev-parse', 'HEAD');
  }
  const output = join(cwd, '.git', 'output');
  function detect(base, event = 'pull_request') {
    writeFileSync(output, '');
    const child = spawnSync(
      '/bin/bash',
      ['-c', lastShellStep(job('changes'))],
      {
        cwd,
        env: {
          PATH: process.env.PATH,
          EVENT_NAME: event,
          BASE_SHA: base,
          BEFORE_SHA: base,
          GITHUB_OUTPUT: output,
        },
      },
    );
    return [child.status === 0, readFileSync(output, 'utf8').trim()];
  }
  mkdirSync(join(cwd, 'src-tauri'));
  writeFileSync(join(cwd, 'src-tauri', 'fixture.rs'), '// fictional');
  const base = commit();
  mkdirSync(join(cwd, 'docs', 'guide'), { recursive: true });
  writeFileSync(join(cwd, 'docs', 'guide', 'intro.md'), '# Guide');
  writeFileSync(join(cwd, 'README.md'), '# Example');
  const docs = commit();
  assert.deepEqual(detect(base), [true, 'native=false']);
  assert.deepEqual(detect(base, 'workflow_dispatch'), [true, 'native=true']);
  assert.deepEqual(detect('0'.repeat(40)), [false, '']);
  git('mv', 'src-tauri/fixture.rs', 'example.md');
  const moved = commit();
  assert.deepEqual(detect(docs), [true, 'native=true']);
  writeFileSync(join(cwd, 'rust-toolchain.toml'), '# fixture');
  commit();
  assert.deepEqual(detect(moved, 'push'), [true, 'native=true']);
  for (const path of [
    'src/main.tsx',
    'scripts/is-main.mjs',
    'LICENSES/font.md',
    'public/new-asset.txt',
    'src-tauri/prompt.md',
    '.github/workflows/checks.yml',
    'future-input',
  ]) {
    const before = git('rev-parse', 'HEAD');
    mkdirSync(join(cwd, path, '..'), { recursive: true });
    writeFileSync(join(cwd, path), 'fixture');
    commit();
    assert.deepEqual(detect(before), [true, 'native=true'], path);
  }
  const beforeMixed = git('rev-parse', 'HEAD');
  writeFileSync(join(cwd, 'README.md'), '# Updated');
  writeFileSync(join(cwd, 'scripts/is-main.mjs'), 'changed');
  commit();
  assert.deepEqual(detect(beforeMixed), [true, 'native=true']);
});

// While a Mac's display is off, Playwright's WebKit there keeps every trace
// screenshot until the browser quits, and has used up the memory that way.
test('failed tests keep a trace, without screenshots only for WebKit on macOS', async () => {
  const real = Object.getOwnPropertyDescriptor(process, 'platform');
  try {
    for (const platform of ['darwin', 'linux']) {
      Object.defineProperty(process, 'platform', { ...real, value: platform });
      // The config reads the platform when it loads, so load it afresh.
      const { default: config } = await import(
        `../playwright.config.ts?platform=${platform}`
      );
      for (const project of config.projects) {
        const trace = project.use.trace ?? config.use.trace;
        const { mode, screenshots = true } =
          typeof trace === 'string' ? { mode: trace } : trace;
        assert.deepEqual(
          { mode, screenshots },
          {
            mode: 'retain-on-failure',
            screenshots: !(platform === 'darwin' && project.name === 'webkit'),
          },
          `${project.name} on ${platform}`,
        );
      }
      assert.deepEqual(
        config.projects.map(({ name }) => name),
        ['chromium', 'webkit'],
      );
    }
  } finally {
    Object.defineProperty(process, 'platform', real);
  }
});
