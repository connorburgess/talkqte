import { standIn } from './fixtures/stand-in';
import { expect, test } from '@playwright/test';
import {
  decisionDiagnosticLines,
  validatedDecisionDiagnostics,
  type CueDecisionDiagnostics,
} from '../src/lib/cueDecisionDiagnostics';
import type { CueOutcomes, ProcessingSnapshot } from '../src/lib/processing';
import type { Snapshot } from '../src/lib/types';

const outcomes: CueOutcomes = {
  registered: true,
  dispatched: 1,
  pending: 0,
  quiet: 1,
  shown: 0,
  resolved: 0,
  withdrawn: 0,
  suppressed: 0,
  stale: 0,
  cancelled: 0,
  errors: 0,
  blocked: 0,
  lastIssue: null,
};
function fixture(): CueDecisionDiagnostics {
  const profile = () => ({
    sources: [0, 1, 0, 0, 0],
    speech: [0, 1, 0, 0, 0],
    age: [0, 1, 0, 0, 0, 0],
    prior: [1, 0],
    screen: [0, 1, 0],
  });
  return {
    version: 1,
    identity: {
      processor: 'anthropicApi',
      model: 'claude-haiku-5-5',
      effort: 'medium',
    },
    consistency: 'single',
    overflow: false,
    dispatched: 1,
    terminal: 1,
    unsupported: 0,
    raw: [0, 1, 0, 0, 0],
    normalized: [1, 0, 0, 0, 0],
    quietTransitions: [
      [0, 0, 0],
      [0, 1, 0],
      [0, 0, 0],
      [0, 0, 0],
      [0, 0, 0],
    ],
    dispatchInput: profile(),
    quietInput: profile(),
  };
}
function report(
  value: unknown,
  current = 'fictional-session',
  incoming = current,
  totals = outcomes,
) {
  const session = {
    live: true,
    simulated: false,
    session: current,
  } as Snapshot;
  const processing = {
    session: incoming,
    outcomes: totals,
    decisionDiagnostics: value,
  } as ProcessingSnapshot;
  return decisionDiagnosticLines(session, processing)
    .map(([k, v]) => `${k}: ${v}`)
    .join('\n');
}

test('strict current-session decision evidence preserves input bins and separates normalized quiet', () => {
  const source = fixture();
  const result = validatedDecisionDiagnostics(source, outcomes);
  expect(result).toEqual(source);
  source.raw[1] = 99;
  expect(result?.raw).toEqual([0, 1, 0, 0, 0]);
  const text = report(fixture());
  expect(text).toContain('memory only; not saved');
  expect(text).toContain(
    'Raw actions (quiet/show/resolved/withdraw/unknown): 0/1/0/0/0',
  );
  expect(text).toContain(
    'Normalized actions (quiet/show/resolved/withdraw/unknown): 1/0/0/0/0',
  );
  expect(text).toContain(
    'Accepted quiet raw show (screen nothing/cue/asked): 0/1/0',
  );
  expect(text).not.toContain('fictional-session');
});

test('unknown fields, free text identities and malformed histogram shapes are unavailable', () => {
  const sentinel = 'fictional-private-path-secret-title';
  const cases: unknown[] = [
    undefined,
    { ...fixture(), text: sentinel },
    { ...fixture(), version: 2 },
    { ...fixture(), identity: { ...fixture().identity, extra: sentinel } },
    { ...fixture(), identity: { ...fixture().identity, model: sentinel } },
    {
      ...fixture(),
      identity: { ...fixture().identity, processor: 'openaiApi' },
    },
    { ...fixture(), identity: { ...fixture().identity, effort: sentinel } },
    { ...fixture(), raw: [1, 0] },
    { ...fixture(), raw: [NaN, 0, 0, 0, 0] },
    { ...fixture(), raw: [Number.MAX_SAFE_INTEGER + 1, 0, 0, 0, 0] },
    { ...fixture(), quietTransitions: [[1, 0, 0]] },
    {
      ...fixture(),
      dispatchInput: { ...fixture().dispatchInput, text: sentinel },
    },
  ];
  for (const value of cases) {
    expect(validatedDecisionDiagnostics(value, outcomes)).toBeNull();
    expect(report(value)).toBe('Current-session decision details: unavailable');
    expect(report(value)).not.toContain(sentinel);
  }
});

test('missing or inconsistent accounting cannot present a complete zero', () => {
  for (const value of [
    { ...fixture(), terminal: 0 },
    {
      ...fixture(),
      quietInput: { ...fixture().quietInput, screen: [1, 0, 0] },
    },
    {
      ...fixture(),
      dispatchInput: { ...fixture().dispatchInput, screen: [1, 0, 0] },
    },
    { ...fixture(), unsupported: 2 },
    { ...fixture(), normalized: [0, 0, 0, 0, 0] },
    { ...fixture(), quietInput: { ...fixture().quietInput, prior: [0, 0] } },
    { ...fixture(), consistency: 'mixed' },
  ]) {
    expect(validatedDecisionDiagnostics(value, outcomes)).toBeNull();
  }
  expect(report(fixture(), 'current-fiction', 'older-fiction')).toBe(
    'Current-session decision details: unavailable',
  );
});

test('redacted mixed and overflow states never claim a specific complete model', () => {
  const custom = {
    ...fixture(),
    consistency: 'redacted',
    identity: {
      processor: 'anthropicApi',
      model: 'customRedacted',
      effort: 'unknown',
    },
  };
  expect(report(custom)).toContain('customRedacted');
  const mixed = {
    ...fixture(),
    consistency: 'mixed',
    identity: {
      processor: 'unknown',
      model: 'unknown',
      effort: 'unknown',
    },
  };
  expect(report(mixed)).toContain('unknown; unknown; effort unknown; mixed');
  const overflow = { ...fixture(), overflow: true };
  expect(report(overflow)).toBe(
    'Current-session decision details: unavailable (overflow)',
  );
});

test('accepted quiet splits the request context including Asked you and normalized quiet', () => {
  for (const index of [0, 1, 2]) {
    const d = fixture();
    const screen = [0, 0, 0];
    screen[index] = 1;
    d.dispatchInput.screen =
      d.quietInput.screen =
      d.quietTransitions[1] =
        screen;
    const text = report(d);
    expect(text).toContain(
      'Quiet with no cue in the request: ' + Number(index === 0),
    );
    expect(text).toContain(
      'Quiet while a cue was on screen: ' + Number(index !== 0),
    );
    expect(text).not.toContain('Dropped suggestions');
  }
  expect(report({ ...fixture(), dropReasons: {} })).toContain(
    'Dropped suggestions: 0',
  );
});

test('only named display gates count and stale shows draw from a separate total', () => {
  const d = fixture();
  const totals = { ...outcomes, dispatched: 4, suppressed: 2, stale: 1 };
  d.dispatched = d.terminal = 4;
  d.raw = [0, 4, 0, 0, 0];
  d.normalized = [1, 3, 0, 0, 0];
  for (const bins of Object.values(d.dispatchInput) as number[][]) bins[0] += 3;
  const show = (dropReasons: unknown) =>
    report({ ...d, dropReasons }, 'session', 'session', totals);
  const text = show({ slot: 1, spoken_question: 1, stale_request: 1 });
  expect(text).toContain('Dropped suggestions: 3');
  expect(text).toContain('Cue already on screen: 1');
  expect(text).toContain('Question already spoken: 1');
  expect(text).toContain('Request became outdated: 1');
  for (const invalid of [
    null,
    [],
    { slot: 0 },
    { slot: 1.5 },
    { slot: -1 },
    { slot: '1' },
    { slot: 2, focus: 1 },
    { stale_request: 2 },
    { fictionalSecret: 1 },
    { constructor: 1 },
  ])
    expect(show(invalid)).toBe('Current-session decision details: unavailable');
});

function allGates() {
  const value = fixture();
  value.dropReasons = {
    stale_request: 1,
    stale: 2,
    slot: 3,
    asked: 4,
    expired_source: 5,
    cooldown: 6,
    focus: 7,
    repeat: 8,
    spoken_question: 9,
    echo_overlap: 10,
    conflict_wording: 11,
    repeat_sources: 12,
  };
  value.dispatched = value.terminal = 79;
  value.raw = [0, 79, 0, 0, 0];
  value.normalized = [1, 78, 0, 0, 0];
  for (const bins of Object.values(value.dispatchInput) as number[][])
    bins[0] += 78;
  return {
    decisionDiagnostics: value,
    outcomes: { ...outcomes, dispatched: 79, stale: 1, suppressed: 77 },
  };
}

const expectedDrops = [
  'Request became outdated: 1',
  'Cited only notes or old speech: 2',
  'Cue already on screen: 3',
  'Line already raised Asked you: 4',
  'Cited speech too old to show: 5',
  'Pause between cues: 6',
  'Outside focus: 7',
  'Repeated cue: 8',
  'Question already spoken: 9',
  'Repeats the cited words: 10',
  'Worded as a conflict: 11',
  'Reused earlier sources: 12',
].map((label) => 'Dropped suggestion — ' + label);

test('every display gate has its own count', () => {
  const data = allGates();
  const text = report(
    data.decisionDiagnostics,
    'session',
    'session',
    data.outcomes,
  );
  expect(
    text.split('\n').filter((s) => s.startsWith('Dropped suggestion — ')),
  ).toEqual(expectedDrops);
});

test('Show diagnostics lists all twelve reasons for dropped suggestions', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await page.evaluate(async (data) => {
    await window.liveTest.start();
    await window.captureTest.send({
      ...data,
      session: window.liveTest.session().session,
    });
  }, allGates());
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Privacy & setup', exact: true })
    .click();
  const panel = page.getByRole('region', { name: 'Diagnostics', exact: true });
  await panel.getByRole('button', { name: 'Show diagnostics' }).click();
  const preview = panel.getByLabel('Diagnostics report');
  await expect(preview).toContainText('Dropped suggestions: 78');
  expect(
    (await preview.innerText())
      .split('\n')
      .filter((s) => s.startsWith('Dropped suggestion — ')),
  ).toEqual(expectedDrops);
});
