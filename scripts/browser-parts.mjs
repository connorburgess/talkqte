// Checks run each browser engine's tests in several parts (Playwright's
// --shard). This combines the parts' JSON reports, prints one total per
// engine, and fails unless the parts together hold exactly the tests that
// `playwright test --list` finds for the same commit.
//
//   node scripts/browser-parts.mjs <full-list.json> <results-directory>
import { appendFileSync, readFileSync, readdirSync } from 'node:fs';
import { basename, join } from 'node:path';
import { isMain } from './is-main.mjs';

/** Every test in a Playwright JSON report, named by file and full title. */
export function testsIn(report) {
  const tests = [];
  const walk = (suite, titles) => {
    for (const spec of suite.specs ?? [])
      for (const test of spec.tests)
        tests.push({
          engine: test.projectName,
          // Not the line number: it can differ between two listings.
          name: [spec.file, ...titles, spec.title].join(' › '),
          // A skip says so; a test that never started looks the same without.
          outcome:
            test.status === 'skipped' &&
            !test.annotations.some(({ type }) => /^(skip|fixme)$/.test(type))
              ? 'did not run'
              : test.status,
        });
    for (const child of suite.suites ?? [])
      walk(child, [...titles, child.title]);
  };
  for (const file of report.suites ?? []) walk(file, []);
  return tests;
}

/**
 * `parts` is [{ name, attempt, report }]. A re-run job reports the same part
 * again under a higher attempt; only its latest attempt counts.
 */
export function combine(list, parts) {
  const problems = [];
  const listed = testsIn(list);
  if (list.errors?.length) problems.push('The full test list has errors.');
  if (listed.length === 0) problems.push('The full test list is empty.');

  const latest = new Map();
  for (const { name, attempt, report } of parts) {
    const tests = testsIn(report);
    const engines = [...new Set(tests.map((test) => test.engine))];
    const shard = report.config?.shard;
    if (engines.length !== 1 || !shard) {
      problems.push(`${name} is not the result of one part of one engine.`);
      continue;
    }
    const key = `${engines[0]} ${shard.current}`;
    const known = latest.get(key);
    if (known?.attempt === attempt)
      problems.push(`${name} and ${known.name} report the same part.`);
    if (!known || attempt > known.attempt)
      latest.set(key, {
        name,
        attempt,
        engine: engines[0],
        shard,
        tests,
        errors: report.errors ?? [],
        minutes: (report.stats?.duration ?? 0) / 60_000,
      });
  }

  const results = [...latest.values()];
  const engineNames = new Set(
    [...listed, ...results].map((entry) => entry.engine),
  );
  const engines = [...engineNames].sort().map((engine) => {
    const mine = results
      .filter((part) => part.engine === engine)
      .sort((a, b) => a.shard.current - b.shard.current);
    const totals = new Set(mine.map((part) => part.shard.total));
    if (mine.length === 0) problems.push(`${engine}: no part has a result.`);
    if (totals.size > 1)
      problems.push(`${engine}: the parts disagree on how many there are.`);
    const total = Math.max(0, ...totals);
    for (let part = 1; part <= total; part++)
      if (!mine.some(({ shard }) => shard.current === part))
        problems.push(`${engine}: part ${part} of ${total} has no result.`);

    const count = {
      expected: 0,
      unexpected: 0,
      flaky: 0,
      skipped: 0,
      'did not run': 0,
    };
    const seen = new Map();
    for (const part of mine) {
      if (part.errors.length)
        problems.push(`${part.name} has errors outside its tests.`);
      for (const { name, outcome } of part.tests) {
        seen.set(name, (seen.get(name) ?? 0) + 1);
        count[outcome] = (count[outcome] ?? 0) + 1;
        if (outcome !== 'expected' && outcome !== 'skipped')
          problems.push(
            `${engine}: ${outcome === 'unexpected' ? 'failed' : outcome}: ${name}`,
          );
      }
    }
    const wanted = new Set(
      listed.filter((test) => test.engine === engine).map(({ name }) => name),
    );
    for (const name of wanted)
      if (!seen.has(name)) problems.push(`${engine}: in no part: ${name}`);
    for (const [name, times] of seen) {
      if (times > 1) problems.push(`${engine}: ran ${times} times: ${name}`);
      if (!wanted.has(name))
        problems.push(`${engine}: not in the full list: ${name}`);
    }
    return {
      engine,
      listed: wanted.size,
      passed: count.expected,
      failed: count.unexpected,
      flaky: count.flaky,
      skipped: count.skipped,
      notRun: count['did not run'],
      parts: mine.map(({ shard, tests, minutes }) => ({
        part: `${shard.current}/${shard.total}`,
        tests: tests.length,
        minutes,
      })),
    };
  });
  return { engines, problems };
}

export function describe({ engine, parts, ...count }) {
  const split = parts
    .map((p) => `${p.part}: ${p.tests} in ${p.minutes.toFixed(1)} min`)
    .join(', ');
  return (
    `${engine}: ${count.listed} tests, ${count.passed} passed, ` +
    `${count.failed} failed, ${count.flaky} flaky, ${count.skipped} skipped, ` +
    `${count.notRun} did not run (${split || 'no parts'})`
  );
}

function readParts(directory) {
  return readdirSync(directory, { recursive: true })
    .filter((path) => path.endsWith('.json'))
    .sort()
    .map((path) => {
      const name = basename(path);
      const attempt = name.match(/-attempt-(\d+)\.json$/);
      if (!attempt) throw new Error(`${name} does not name its attempt.`);
      return {
        name,
        attempt: Number(attempt[1]),
        report: JSON.parse(readFileSync(join(directory, path), 'utf8')),
      };
    });
}

if (isMain(import.meta.url)) {
  const [listPath, directory] = process.argv.slice(2);
  if (!listPath || !directory) {
    console.error('Usage: browser-parts.mjs <full-list.json> <results-dir>');
    process.exit(2);
  }
  const { engines, problems } = combine(
    JSON.parse(readFileSync(listPath, 'utf8')),
    readParts(directory),
  );
  const lines = engines.map(describe);
  for (const line of lines) console.log(line);
  for (const problem of problems) console.log(`::error::${problem}`);
  if (process.env.GITHUB_STEP_SUMMARY)
    appendFileSync(
      process.env.GITHUB_STEP_SUMMARY,
      `### Browser tests\n\n${lines.map((line) => `- ${line}`).join('\n')}\n\n` +
        (problems.length
          ? `**Not complete or not clean: ${problems.length} problem(s), listed in the job log.**\n`
          : 'Every listed test ran exactly once per engine.\n'),
    );
  if (problems.length) process.exitCode = 1;
}
