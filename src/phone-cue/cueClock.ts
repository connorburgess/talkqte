import type { Cue } from '../lib/types';

/**
 * The phone cue test page's stand-in for the engine's timing. In the app,
 * Rust decides when a cue is shown and when it goes; this page has no
 * engine, so it keeps one invented cue against the device's clock.
 *
 * A cue's end is a time on that clock, never a count of ticks. A page that
 * is hidden, suspended or kept in the back-forward cache runs no timers, so
 * a count would stop there and carry on when the page is shown again, and a
 * cue whose time had passed would look current.
 */

/** The states the test controls can show. */
export type Scene = 'new' | 'held' | 'answered' | 'long' | 'expired';

export const SCENES: { scene: Scene; label: string }[] = [
  { scene: 'new', label: 'New' },
  { scene: 'held', label: 'Held' },
  { scene: 'answered', label: 'Answered' },
  { scene: 'long', label: 'Long text' },
  { scene: 'expired', label: 'Expired' },
];

/** How long an untouched cue stays on this page. */
export const CUE_MS = 20_000;

export interface PhoneCue {
  /** Counts the cues shown, so each has its own id. */
  serial: number;
  /** The test state last chosen; none once a cue has been dismissed. */
  scene: Scene | null;
  /** The cue as of the last look at the clock. */
  cue: Cue | null;
  /** When an untouched cue goes; none for a held cue or no cue. */
  expiresAt: number | null;
  /** Why there is no cue. */
  gone: 'expired' | 'dismissed' | null;
  /** Goes up when a cue expired while the page was away: the card is then
   * removed at once, with no fold, since the cue was never shown again. */
  epoch: number;
}

// Invented: a volunteer group planning an open day.
const QUESTION = 'Who confirms the marquee before Friday?';
const SOURCE =
  'We still need the marquee confirmed before Friday, and nobody has said they will do it.';
const ANSWER = 'Imre said he will confirm the marquee tomorrow morning.';
const LONG_QUESTION =
  'Who confirms the marquee, the folding tables and the two urns before Friday, and who tells the hall if the delivery has to move to Saturday morning?';
const LONG_SOURCE =
  'We still need the marquee confirmed before Friday, the folding tables and both urns are on the same order, and if the delivery slips to Saturday morning somebody has to ring the hall, because the caretaker only opens the side gate when he has been told the day before.';

function invented(scene: Scene, serial: number): Cue {
  const long = scene === 'long';
  const held = scene === 'held' || scene === 'answered';
  return {
    id: `phone-cue-${serial}`,
    kind: 'Owner',
    question: long ? LONG_QUESTION : QUESTION,
    evidence: long ? LONG_SOURCE : SOURCE,
    sourceId: `phone-cue-line-${serial}`,
    remainingMs: CUE_MS,
    totalMs: CUE_MS,
    held,
    resolvedBy:
      scene === 'answered'
        ? { sourceId: `phone-cue-answer-${serial}`, evidence: ANSWER }
        : null,
    note: null,
    aboutFocus: false,
  };
}

/** A test state chosen from the controls: always a new cue, or none. */
export function showScene(
  state: PhoneCue | null,
  scene: Scene,
  now: number,
): PhoneCue {
  const serial = (state?.serial ?? 0) + 1;
  const epoch = state?.epoch ?? 0;
  if (scene === 'expired')
    return {
      serial,
      scene,
      cue: null,
      expiresAt: null,
      gone: 'expired',
      epoch,
    };
  const cue = invented(scene, serial);
  return {
    serial,
    scene,
    cue,
    expiresAt: cue.held ? null : now + CUE_MS,
    gone: null,
    epoch,
  };
}

/** The state at this moment on the clock: an untouched cue past its time is
 * gone, and stays gone. */
export function settle(state: PhoneCue, now: number): PhoneCue {
  if (!state.cue || state.expiresAt === null) return state;
  const remainingMs = Math.max(0, state.expiresAt - now);
  if (remainingMs === 0)
    return {
      ...state,
      scene: 'expired',
      cue: null,
      expiresAt: null,
      gone: 'expired',
    };
  // The clock may have been set back while the page was away.
  const shown = Math.min(remainingMs, state.cue.totalMs);
  return shown === state.cue.remainingMs
    ? state
    : { ...state, cue: { ...state.cue, remainingMs: shown } };
}

/** The page is shown again after being hidden, suspended or restored. A cue
 * whose time passed meanwhile is not shown again, not even to leave. */
export function resume(state: PhoneCue, now: number): PhoneCue {
  const next = settle(state, now);
  return state.cue && !next.cue ? { ...next, epoch: state.epoch + 1 } : next;
}

export function hold(state: PhoneCue): PhoneCue {
  if (!state.cue || state.cue.held) return state;
  return {
    ...state,
    scene: 'held',
    cue: { ...state.cue, held: true },
    expiresAt: null,
  };
}

export function dismiss(state: PhoneCue): PhoneCue {
  if (!state.cue) return state;
  return {
    ...state,
    scene: null,
    cue: null,
    expiresAt: null,
    gone: 'dismissed',
  };
}
