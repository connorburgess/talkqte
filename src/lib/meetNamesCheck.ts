import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { desktop } from './bridge';

/** Settings → Check what Google Meet shows, as Rust reports it
 * (src-tauri/src/meet_names/check.rs). A result is numbers and role
 * identifiers only: no text from the window ever crosses IPC, and a reply
 * that carries anything else is refused here rather than shown. */
export interface ReadingStats {
  elements: number;
  texts: number;
  millis: number;
  /** Requests to Chrome that failed or timed out; their answers are
   * missing from the reading. */
  failed: number;
  complete: boolean;
}

export interface MeetNamesFindings {
  outcome: 'read';
  first: ReadingStats;
  second: ReadingStats;
  name: {
    first: number;
    second: number;
    alone: number;
    withOtherWords: number;
    roles: { role: string; count: number }[];
  };
  changes: { appeared: number; disappeared: number; withName: number };
  guess: { tiles: number; speakingFirst: number; speakingSecond: number };
}

const REFUSALS = [
  'permissionNeeded',
  'chromeNotRunning',
  'noWindow',
  'noPage',
  'noPageAddress',
  'notMeet',
  'noTimeLimit',
  'unavailable',
  'cancelled',
] as const;
export type MeetNamesRefusal = (typeof REFUSALS)[number];

export type MeetNamesOutcome =
  MeetNamesFindings | { outcome: MeetNamesRefusal };

export type MeetNamesPhase = 'first' | 'pause' | 'second';
export type MeetNamesAccess = 'granted' | 'asked' | 'unavailable';

/** Seconds between the two readings (`check::PAUSE`). */
export const MEET_NAMES_PAUSE_SECONDS = 8;
export const MEET_NAMES_MAX_NAME = 80;

const count = (value: unknown): value is number =>
  typeof value === 'number' && Number.isInteger(value) && value >= 0;

/** An object with exactly these keys, each passing its test. */
function exactly(
  value: unknown,
  shape: Record<string, (field: unknown) => boolean>,
): boolean {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const record = value as Record<string, unknown>;
  const keys = Object.keys(shape);
  return (
    Object.keys(record).length === keys.length &&
    keys.every((key) => key in record && shape[key](record[key]))
  );
}

const stats = (value: unknown) =>
  exactly(value, {
    elements: count,
    texts: count,
    millis: count,
    failed: count,
    complete: (v) => typeof v === 'boolean',
  });

/** A role is the one string shown from a result, so only an identifier
 * with the system's `AX` prefix passes, or the stand-in for anything else,
 * as in Rust (`clean_role`): a page cannot put a word of its own here. */
const role = (value: unknown) =>
  typeof value === 'string' && /^(?:AX[A-Za-z0-9]{1,38}|other)$/.test(value);

export function isMeetNamesOutcome(value: unknown): value is MeetNamesOutcome {
  const outcome = (value as { outcome?: unknown } | null)?.outcome;
  if (REFUSALS.includes(outcome as MeetNamesRefusal))
    return exactly(value, { outcome: () => true });
  return exactly(value, {
    outcome: (v) => v === 'read',
    first: stats,
    second: stats,
    name: (v) =>
      exactly(v, {
        first: count,
        second: count,
        alone: count,
        withOtherWords: count,
        roles: (list) =>
          Array.isArray(list) &&
          list.length <= 8 &&
          list.every((entry) => exactly(entry, { role, count })),
      }),
    changes: (v) =>
      exactly(v, { appeared: count, disappeared: count, withName: count }),
    guess: (v) =>
      exactly(v, { tiles: count, speakingFirst: count, speakingSecond: count }),
  });
}

export const meetNamesCheckAvailable = desktop;

const FAILED = 'The check could not finish. Try again.';

export async function checkMeetNames(name: string): Promise<MeetNamesOutcome> {
  const reply = await invoke<unknown>('meet_names_check', { name });
  if (!isMeetNamesOutcome(reply)) throw new Error(FAILED);
  return reply;
}

export async function requestMeetNamesAccess(): Promise<MeetNamesAccess> {
  const reply = await invoke<unknown>('meet_names_request_access');
  if (reply !== 'granted' && reply !== 'asked' && reply !== 'unavailable')
    throw new Error(FAILED);
  return reply;
}

export function cancelMeetNamesCheck(): Promise<void> {
  return invoke<void>('cancel_meet_names_check');
}

/** Which step a running check is on. The event carries nothing else. */
export function onMeetNamesPhase(
  receive: (phase: MeetNamesPhase) => void,
): Promise<() => void> {
  return listen<unknown>('meet-names-check:phase', ({ payload }) => {
    if (payload === 'first' || payload === 'pause' || payload === 'second')
      receive(payload);
  });
}
