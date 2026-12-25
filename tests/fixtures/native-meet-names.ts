// Fictional stand-in for Settings → Check what Google Meet shows. Wraps
// native-microphone and answers only the three meet_names commands and the
// phase event. It reads no window, asks macOS nothing and contacts nothing.
// `window.meetNamesConfig` chooses how the fictional Mac answers.
import './native-microphone';
import { emit } from '@tauri-apps/api/event';

export interface MeetNamesConfig {
  /** How a check ends. `hold` waits in the pause until it is stopped. */
  mode?:
    | 'read'
    | 'quiet'
    | 'permission'
    | 'notMeet'
    | 'noPage'
    | 'noPageAddress'
    | 'noTimeLimit'
    | 'gaps'
    | 'role'
    | 'noChrome'
    | 'noWindow'
    | 'session'
    | 'hold'
    | 'leak';
  /** What asking macOS returns once permission is needed. */
  access?: 'asked' | 'granted';
}

const config: MeetNamesConfig =
  (window as typeof window & { meetNamesConfig?: MeetNamesConfig })
    .meetNamesConfig ?? {};

const calls: { cmd: string; args: Record<string, unknown> }[] = [];
let stop: (() => void) | null = null;
let allowed = false;
let inFlight = false;

/** Counts and role identifiers, as Rust reports a reading. */
const READ = {
  outcome: 'read',
  first: { elements: 1204, texts: 310, millis: 420, failed: 0, complete: true },
  second: {
    elements: 1198,
    texts: 307,
    millis: 380,
    failed: 0,
    complete: true,
  },
  name: {
    first: 3,
    second: 2,
    alone: 4,
    withOtherWords: 1,
    roles: [
      { role: 'AXGroup', count: 2 },
      { role: 'AXStaticText', count: 2 },
      { role: 'AXImage', count: 1 },
    ],
  },
  changes: { appeared: 2, disappeared: 5, withName: 1 },
  guess: { tiles: 2, speakingFirst: 1, speakingSecond: 0 },
};

const QUIET = {
  outcome: 'read',
  first: {
    elements: 6000,
    texts: 12,
    millis: 4000,
    failed: 0,
    complete: false,
  },
  second: { elements: 41, texts: 12, millis: 35, failed: 0, complete: true },
  name: { first: 0, second: 0, alone: 0, withOtherWords: 0, roles: [] },
  changes: { appeared: 0, disappeared: 0, withName: 0 },
  guess: { tiles: 0, speakingFirst: 0, speakingSecond: 0 },
};

async function check() {
  switch (config.mode) {
    case 'permission':
      if (!allowed) return { outcome: 'permissionNeeded' };
      break;
    case 'notMeet':
      return { outcome: 'notMeet' };
    case 'noPage':
      return { outcome: 'noPage' };
    case 'noPageAddress':
      return { outcome: 'noPageAddress' };
    case 'noTimeLimit':
      return { outcome: 'noTimeLimit' };
    case 'noChrome':
      return { outcome: 'chromeNotRunning' };
    case 'noWindow':
      return { outcome: 'noWindow' };
    case 'session':
      throw 'Not during a live session. Stop the live session, or check before you start one.';
    default:
  }
  await emit('meet-names-check:phase', 'first');
  await emit('meet-names-check:phase', 'pause');
  if (config.mode === 'hold') {
    await new Promise<void>((resolve) => (stop = resolve));
    stop = null;
    return { outcome: 'cancelled' };
  }
  await emit('meet-names-check:phase', 'second');
  if (config.mode === 'leak')
    // A reply Rust never makes: text from the window beside the counts.
    return { ...READ, text: 'Fictional-Marker-Kestrel said in chat' };
  if (config.mode === 'gaps')
    // Three requests to Chrome timed out in the second reading.
    return {
      ...READ,
      second: { ...READ.second, texts: 290, failed: 3, complete: false },
    };
  if (config.mode === 'role')
    // A reply Rust never makes: a role that is a word a page chose.
    return {
      ...READ,
      name: { ...READ.name, roles: [{ role: 'Salary', count: 5 }] },
    };
  return config.mode === 'quiet' ? QUIET : READ;
}

const internals = (
  window as unknown as {
    __TAURI_INTERNALS__: {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
    };
  }
).__TAURI_INTERNALS__;
const originalInvoke = internals.invoke;

internals.invoke = async (cmd: string, args: Record<string, unknown> = {}) => {
  if (
    cmd !== 'meet_names_check' &&
    cmd !== 'meet_names_request_access' &&
    cmd !== 'cancel_meet_names_check'
  )
    return originalInvoke(cmd, args);
  calls.push({ cmd, args: structuredClone(args) });
  switch (cmd) {
    case 'meet_names_check':
      // As Rust: one check at a time.
      if (inFlight) throw 'A check is already running.';
      inFlight = true;
      try {
        return await check();
      } finally {
        inFlight = false;
      }
    case 'meet_names_request_access':
      allowed = config.access === 'granted';
      return config.access ?? 'asked';
    default:
      stop?.();
      return undefined;
  }
};

const meetNamesTest = {
  calls: () => structuredClone(calls),
  /** As when the person turns TalkQTE on in System Settings. */
  allow: () => {
    allowed = true;
  },
};

declare global {
  interface Window {
    meetNamesConfig?: MeetNamesConfig;
    meetNamesTest: typeof meetNamesTest;
  }
}
window.meetNamesTest = meetNamesTest;
