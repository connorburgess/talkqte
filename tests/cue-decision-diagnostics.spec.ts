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
      'Quiet with a cue kept on screen: ' + Number(index !== 0),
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
