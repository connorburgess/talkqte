// Browser tests only: reading the meeting window, as the contract with the
// native side describes it. No window is read and macOS is asked nothing. Set
// `window.standInScreenReading` before loading to start from other values.
import type {
  ScreenReadingSetup,
  ScreenReadingState,
} from '../../src/lib/screenReading';
import type { Snapshot } from '../../src/lib/types';

export const commands = [
  'screen_reading_status',
  'allow_screen_reading',
  'set_screen_reading',
  'open_screen_reading_settings',
  'stop_screen_reading',
];
const calls: { command: string; args: unknown }[] = [];
let setup: ScreenReadingSetup = {
  supported: true,
  access: 'notGranted',
  on: null,
  ...(
    window as typeof window & {
      standInScreenReading?: Partial<ScreenReadingSetup>;
    }
  ).standInScreenReading,
};
const labRun = new URLSearchParams(location.search).has('lab');
/** How often macOS would have been asked. */
let asked = 0;
let failure = '';
let hold = false;
let release: (() => void) | undefined;
type Publish = (change: Partial<Snapshot>) => Promise<void>;
let publish: Publish;
export const connect = (next: Publish) => {
  publish = next;
};

/** What a session starts with. */
export const atStart = (): ScreenReadingState | undefined =>
  labRun || !setup.supported || setup.on !== true
    ? undefined
    : setup.access === 'granted'
      ? 'looking'
      : 'noAccess';
/** Reset settings removes the key; the grant is macOS's. */
export const reset = () => {
  setup = { ...setup, on: null };
};

export async function command(
  name: string,
  args: unknown,
  session: Snapshot,
  micInUse: boolean,
) {
  calls.push({ command: name, args: structuredClone(args) });
  if (labRun) throw 'Not available in a lab run.';
  if (name === 'screen_reading_status') return structuredClone(setup);
  if (hold) {
    hold = false;
    await new Promise<void>((resolve) => {
      release = resolve;
    });
  }
  if (failure) {
    const message = failure;
    failure = '';
    throw message;
  }
  const running = session.live && session.status === 'running';
  // The session says so at the app's next tick, after the reply.
  const end = () => {
    if (running && session.screenReading)
      setTimeout(() => void publish({ screenReading: 'stopped' }), 150);
  };
  switch (name) {
    case 'allow_screen_reading':
      if (running || micInUse)
        throw 'End the session or microphone check first.';
      if (!setup.supported) return structuredClone(setup);
      setup = { ...setup, on: true };
      if (setup.access === 'notGranted') asked += 1;
      return structuredClone(setup);
    case 'set_screen_reading': {
      const { on } = args as { on: boolean };
      if (!setup.supported) return structuredClone(setup);
      setup = { ...setup, on };
      if (!on) end();
      return structuredClone(setup);
    }
    case 'open_screen_reading_settings':
      return null;
    default:
      // The session just stopped is no error, only another one's ID.
      if ((args as { session: string }).session !== session.session)
        throw 'This session has ended.';
      end();
      return null;
  }
}

declare global {
  interface Window {
    screenReadingTest: {
      calls: typeof calls;
      setup: () => ScreenReadingSetup;
      asked: () => number;
      /** The person changed it in System Settings and reopened TalkQTE. */
      grant: (access: ScreenReadingSetup['access']) => void;
      state: (state: ScreenReadingState | undefined) => Promise<void>;
      failNext: (message: string) => void;
      hold: () => void;
      release: () => void;
    };
  }
}
window.screenReadingTest = {
  calls,
  setup: () => structuredClone(setup),
  asked: () => asked,
  grant: (access) => {
    setup = { ...setup, access };
  },
  state: (screenReading) => publish({ screenReading }),
  failNext: (message) => {
    failure = message;
  },
  hold: () => {
    hold = true;
  },
  release: () => release?.(),
};
