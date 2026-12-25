import type { ProcessingSnapshot } from './processing';
import type { Snapshot } from './types';
import { validatedCueOutcomes } from './cueOutcomes';

export interface DecisionInputCounts {
  sources: number[];
  speech: number[];
  age: number[];
  prior: number[];
  screen: number[];
}
const dropLabels = {
  stale_request: 'Request became outdated',
  stale: 'Cited only notes or old speech',
  slot: 'Cue already on screen',
  asked: 'Line already raised Asked you',
  expired_source: 'Cited speech too old to show',
  cooldown: 'Pause between cues',
  focus: 'Outside focus',
  repeat: 'Repeated cue',
  spoken_question: 'Question already spoken',
  echo_overlap: 'Repeats the cited words',
  conflict_wording: 'Worded as a conflict',
  repeat_sources: 'Reused earlier sources',
} as const;
type DropReasons = Partial<Record<keyof typeof dropLabels, number>>;

export interface CueDecisionDiagnostics {
  version: 1;
  identity: { processor: string; model: string; effort: string };
  consistency: 'unknown' | 'single' | 'redacted' | 'mixed';
  overflow: boolean;
  dispatched: number;
  terminal: number;
  unsupported: number;
  raw: number[];
  normalized: number[];
  quietTransitions: number[][];
  dispatchInput: DecisionInputCounts;
  quietInput: DecisionInputCounts;
  dropReasons?: DropReasons;
}
const models: Record<string, readonly string[]> = {
  unregistered: ['unknown'],
  unknown: ['unknown'],
  otherRegistered: ['customRedacted'],
  anthropicApi: [
    'customRedacted',
    'claude-opus-5-5',
    'claude-sonnet-5-5',
    'claude-haiku-5-5',
  ],
  openaiApi: ['customRedacted', 'gpt-6-luna', 'gpt-6.2-sol', 'gpt-6.3-astra'],
  geminiApi: [
    'customRedacted',
    'gemini-3.5-flash-lite',
    'gemini-helium',
    'gemini-4-carbon',
    // No longer offered; still used by people who chose it earlier.
    'gemini-2.5-flash-lite',
  ],
};
function object(
  value: unknown,
  keys: readonly string[],
): value is Record<string, unknown> {
  return (
    !!value &&
    typeof value === 'object' &&
    !Array.isArray(value) &&
    Object.keys(value).length === keys.length &&
    keys.every((k) => Object.hasOwn(value, k))
  );
}
const count = (v: unknown): v is number =>
  Number.isSafeInteger(v) && (v as number) >= 0;
function array(value: unknown, n: number): value is number[] {
  return (
    Array.isArray(value) &&
    value.length === n &&
    value.every(count) &&
    Object.keys(value).length === n &&
    Object.keys(value).every((key, index) => key === String(index))
  );
}
const sum = (v: number[]) => v.reduce((a, b) => a + b, 0);
function profile(value: unknown): value is DecisionInputCounts {
  return (
    object(value, ['sources', 'speech', 'age', 'prior', 'screen']) &&
    array(value.sources, 5) &&
    array(value.speech, 5) &&
    array(value.age, 6) &&
    array(value.prior, 2) &&
    array(value.screen, 3)
  );
}
function profileSum(value: DecisionInputCounts, n: number) {
  return Object.values(value).every(
    (v) => Number.isSafeInteger(sum(v)) && sum(v) === n,
  );
}
function copyProfile(value: DecisionInputCounts): DecisionInputCounts {
  return {
    sources: [...value.sources],
    speech: [...value.speech],
    age: [...value.age],
    prior: [...value.prior],
    screen: [...value.screen],
  };
}
/** Strict adjacent optional wire schema. Never copy arbitrary fields or strings. */
export function validatedDecisionDiagnostics(
  value: unknown,
  outcomes: unknown,
): CueDecisionDiagnostics | null {
  const hasDrops =
    !!value && typeof value === 'object' && Object.hasOwn(value, 'dropReasons');
  if (
    !object(value, [
      'version',
      'identity',
      'consistency',
      'overflow',
      'dispatched',
      'terminal',
      'unsupported',
      'raw',
      'normalized',
      'quietTransitions',
      'dispatchInput',
      'quietInput',
      ...(hasDrops ? ['dropReasons'] : []),
    ]) ||
    value.version !== 1 ||
    typeof value.overflow !== 'boolean' ||
    !object(value.identity, ['processor', 'model', 'effort'])
  )
    return null;
  const i = value.identity;
  if (
    typeof i.processor !== 'string' ||
    !Object.hasOwn(models, i.processor) ||
    typeof i.model !== 'string' ||
    !models[i.processor].includes(i.model) ||
    typeof i.effort !== 'string' ||
    !['unknown', 'none', 'low', 'medium', 'high', 'xhigh', 'max'].includes(
      i.effort,
    ) ||
    !['unknown', 'single', 'redacted', 'mixed'].includes(
      value.consistency as string,
    ) ||
    !count(value.dispatched) ||
    !count(value.terminal) ||
    !count(value.unsupported) ||
    !array(value.raw, 5) ||
    !array(value.normalized, 5) ||
    !Array.isArray(value.quietTransitions) ||
    value.quietTransitions.length !== 5 ||
    Object.keys(value.quietTransitions).length !== 5 ||
    !Object.keys(value.quietTransitions).every(
      (key, index) => key === String(index),
    ) ||
    !value.quietTransitions.every((v) => array(v, 3)) ||
    !profile(value.dispatchInput) ||
    !profile(value.quietInput)
  )
    return null;
  if (
    (value.consistency === 'unknown' || value.consistency === 'mixed') &&
    (i.processor !==
      (value.consistency === 'mixed' ? 'unknown' : 'unregistered') ||
      i.model !== 'unknown' ||
      i.effort !== 'unknown')
  )
    return null;
  if (value.consistency === 'redacted' && i.model !== 'customRedacted')
    return null;
  if (
    value.consistency === 'single' &&
    (i.model === 'customRedacted' ||
      i.processor === 'unregistered' ||
      i.processor === 'unknown')
  )
    return null;
  const c = validatedCueOutcomes(outcomes);
  if (!c) return null;
  const drops: DropReasons = {};
  if (hasDrops) {
    const reasons = value.dropReasons;
    if (!reasons || typeof reasons !== 'object' || Array.isArray(reasons))
      return null;
    let gated = 0;
    for (const [key, n] of Object.entries(reasons)) {
      if (!Object.hasOwn(dropLabels, key) || !count(n) || !n) return null;
      if (key === 'stale_request') {
        if (n > c.stale) return null;
      } else {
        gated += n;
        if (gated > c.suppressed) return null;
      }
      drops[key as keyof DropReasons] = n;
    }
  }
  const transitions = value.quietTransitions;
  const dispatchedScreen = value.dispatchInput.screen;
  if (
    !value.overflow &&
    (value.dispatched !== c.dispatched ||
      value.terminal + c.pending !== c.dispatched ||
      value.unsupported > value.terminal ||
      sum(value.raw) !== value.terminal ||
      sum(value.normalized) !== value.terminal ||
      !Number.isSafeInteger(sum(value.raw)) ||
      !Number.isSafeInteger(sum(value.normalized)) ||
      value.quietInput.screen.some(
        (n, index) =>
          n > dispatchedScreen[index] ||
          n !== sum(transitions.map((row) => row[index])),
      ) ||
      !profileSum(value.dispatchInput, c.dispatched) ||
      !profileSum(value.quietInput, c.quiet))
  )
    return null;
  return {
    version: 1,
    identity: { processor: i.processor, model: i.model, effort: i.effort },
    consistency: value.consistency as CueDecisionDiagnostics['consistency'],
    overflow: value.overflow,
    dispatched: value.dispatched,
    terminal: value.terminal,
    unsupported: value.unsupported,
    raw: [...value.raw],
    normalized: [...value.normalized],
    quietTransitions: value.quietTransitions.map((v) => [...v]),
    dispatchInput: copyProfile(value.dispatchInput),
    quietInput: copyProfile(value.quietInput),
    ...(hasDrops ? { dropReasons: drops } : {}),
  };
}

export function decisionDiagnosticLines(
  session: Snapshot | null,
  processing: ProcessingSnapshot | null,
): [string, string][] {
  const d =
    session?.live &&
    !session.simulated &&
    session.session &&
    session.session === processing?.session
      ? validatedDecisionDiagnostics(
          processing.decisionDiagnostics,
          processing.outcomes,
        )
      : null;
  const lines: [string, string][] = [
    [
      'Current-session decision details',
      d
        ? d.overflow
          ? 'unavailable (overflow)'
          : 'memory only; not saved'
        : 'unavailable',
    ],
  ];
  if (!d || d.overflow) return lines;
  lines.push(
    [
      'Decision identity',
      `${d.identity.processor}; ${d.identity.model}; effort ${d.identity.effort}; ${d.consistency}`,
    ],
    [
      'Decision terminal basis',
      'worker tickets; raw means parsed action, not HTTP or validity',
    ],
    ['Raw actions (quiet/show/resolved/withdraw/unknown)', d.raw.join('/')],
    [
      'Normalized actions (quiet/show/resolved/withdraw/unknown)',
      d.normalized.join('/'),
    ],
    ['Unsupported terminal observations', String(d.unsupported)],
  );
  const [empty, cue, asked] = d.quietInput.screen;
  lines.push(
    ['Quiet with no cue in the request', String(empty)],
    ['Quiet while a cue was on screen', String(cue + asked)],
  );
  if (d.dropReasons) {
    lines.push([
      'Dropped suggestions',
      String(sum(Object.values(d.dropReasons))),
    ]);
    for (const [key, label] of Object.entries(dropLabels)) {
      const n = d.dropReasons[key as keyof DropReasons];
      if (n) lines.push(['Dropped suggestion — ' + label, String(n)]);
    }
  }
  for (const [n, row] of d.quietTransitions.entries())
    lines.push([
      `Accepted quiet raw ${['quiet', 'show', 'resolved', 'withdraw', 'unknown'][n]} (screen nothing/cue/asked)`,
      row.join('/'),
    ]);
  for (const [label, input] of [
    ['Dispatched input', d.dispatchInput],
    ['Accepted quiet input', d.quietInput],
  ] as const) {
    lines.push(
      [`${label} sources (0/1/2–3/4–6/7+)`, input.sources.join('/')],
      [`${label} speech (0/1/2–3/4–6/7+)`, input.speech.join('/')],
      [
        `${label} newest age (none/<2s/<6s/<18s/18s+/future)`,
        input.age.join('/'),
      ],
      [`${label} prior (no/yes)`, input.prior.join('/')],
      [`${label} screen (nothing/cue/asked)`, input.screen.join('/')],
    );
  }
  return lines;
}
