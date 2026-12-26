// Browser tests only: made-up text from a shared screen. Nothing reads one,
// here or in the app; a test puts it there.
import type {
  KeptMeeting,
  KeptScreen,
  SessionScreens,
} from '../../src/lib/meetingHistory';
import type { Snapshot } from '../../src/lib/types';

export const commands = ['session_screens', 'remove_session_screens'];
const calls: { command: string; args: unknown }[] = [];
let held: SessionScreens = { screens: [], earlier: [] };
let changes = 0;
let failure = '';
let readFailure = '';
let hold = false;
let release: (() => void) | undefined;
/** How many of the newest fit in a question. */
let room = Infinity;
/** Called with what was removed; true if that withdrew a question. */
let forget: (ids: string[]) => boolean = () => false;
export const onForget = (next: typeof forget) => {
  forget = next;
};
type Publish = (change: Partial<Snapshot>) => Promise<void>;
let publish: Publish;
export const connect = (next: Publish) => {
  publish = next;
};

export const forSession = () => held.screens;
/** What a question sends, as Rust numbers it. */
export function sent(screens: KeptScreen[]) {
  const numbered = screens.map(({ id, atMs }, index) => ({
    id: `screen-${index + 1}`,
    screenId: id,
    atMs,
  }));
  const out = Math.max(0, numbered.length - room);
  return {
    ...(numbered.length > out && { screens: numbered.slice(out) }),
    ...(out && { screensLeftOut: out }),
  };
}

async function gate() {
  if (hold) {
    hold = false;
    await new Promise<void>((resolve) => {
      release = resolve;
    });
  }
  if (!failure) return;
  const message = failure;
  failure = '';
  throw message;
}
const count = () => {
  changes += 1;
  const kept = held.screens.length + held.earlier.length;
  return publish({ screens: { kept, dropped: 0, changes } });
};

export async function command(name: string, args: unknown, session: Snapshot) {
  calls.push({ command: name, args: structuredClone(args) });
  const named = args as { session: string; screen?: string | null };
  if (named.session !== session.session)
    throw 'This meeting changed. Reopen it before saving your edit.';
  if (name === 'session_screens') {
    if (readFailure) throw readFailure;
    return structuredClone(held);
  }
  await gate();
  const gone = [...held.screens, ...held.earlier]
    .map(({ id }) => id)
    .filter((id) => !named.screen || id === named.screen);
  const left = (screens: KeptScreen[]) =>
    screens.filter(({ id }) => !gone.includes(id));
  held = { screens: left(held.screens), earlier: left(held.earlier) };
  const withdrew = forget(gone);
  await count();
  return withdrew;
}

export async function removeKept(
  find: () => KeptMeeting | undefined,
  args: unknown,
) {
  calls.push({ command: 'remove_kept_screens', args: structuredClone(args) });
  await gate();
  const { revision, screen } = args as {
    revision: number;
    screen: string | null;
  };
  const meeting = find();
  if (!meeting) throw 'That meeting is no longer kept.';
  if (meeting.revision !== revision)
    throw 'This meeting changed. Reopen it before saving your edit.';
  const screens = (meeting.screens ?? []).filter(
    ({ id }) => screen && id !== screen,
  );
  if (screens.length) meeting.screens = screens;
  else delete meeting.screens;
  delete meeting.screensSkipped;
  meeting.revision += 1;
  forget([]);
  return structuredClone(meeting);
}

declare global {
  interface Window {
    screensTest: {
      calls: typeof calls;
      set: (screens: KeptScreen[], earlier?: KeptScreen[]) => Promise<void>;
      failNext: (message: string) => void;
      failReads: (message: string) => void;
      hold: () => void;
      release: () => void;
      room: (count: number) => void;
    };
  }
}
window.screensTest = {
  calls,
  set: (screens, earlier = []) => {
    held = { screens, earlier };
    return count();
  },
  failNext: (message) => {
    failure = message;
  },
  failReads: (message) => {
    readFailure = message;
  },
  hold: () => {
    hold = true;
  },
  release: () => release?.(),
  room: (count) => {
    room = count;
  },
};
