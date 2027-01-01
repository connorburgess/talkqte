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
  if (!meeting) throw 'That meeting is no longer saved.';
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

/** One turn of the event loop. Not a timer, so a held clock does not stop it. */
const turn = () =>
  new Promise<void>((done) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {
      port1.close();
      done();
    };
    port2.postMessage(null);
  });

/** Pictures whose file is gone. */
const missing = new Set<string>();
let reading = 0;
let mostAtOnce = 0;
/** A made-up slide, drawn here: a coloured title, bars and lines. */
export async function picture(args: unknown) {
  calls.push({ command: 'kept_screen_picture', args: structuredClone(args) });
  const { screen } = args as { screen: string };
  mostAtOnce = Math.max(mostAtOnce, (reading += 1));
  try {
    if (missing.has(screen)) throw 'This picture is no longer on this Mac.';
    const n = parseInt(screen.slice(-4), 16);
    const canvas = document.createElement('canvas');
    canvas.width = n % 5 === 4 ? 900 : 1600;
    canvas.height = n % 5 === 4 ? 1200 : 900;
    const paint = canvas.getContext('2d')!;
    paint.fillStyle = ['#fdfcf8', '#eef4f2', '#16202c', '#f7efe3'][n % 4];
    paint.fillRect(0, 0, canvas.width, canvas.height);
    const ink = n % 4 === 2 ? '#f2f5f8' : '#1c2733';
    paint.fillStyle = ink;
    paint.font = '600 76px sans-serif';
    const name = ['Budget', 'Options A to C', 'Timeline', 'Shelving'][n % 4];
    paint.fillText(name, 90, 150);
    paint.font = '32px sans-serif';
    paint.fillText(`Fictional library refit · slide ${n}`, 90, 210);
    for (let bar = 0; bar < 5; bar += 1) {
      const height = 120 + ((n * 97 + bar * 131) % 380);
      paint.fillStyle = ['#2f6f73', '#c8743a', '#5b6fa8', '#8a9a4a'][
        (n + bar) % 4
      ];
      paint.fillRect(110 + bar * 150, canvas.height - 100 - height, 96, height);
    }
    paint.fillStyle = ink;
    for (let line = 0; line < 5 && canvas.width > 1000; line += 1)
      paint.fillRect(960, 340 + line * 84, 300 + ((n + line) % 3) * 90, 14);
    // Encoded at once. `toBlob` waits until the browser is idle, and on a busy
    // machine a picture then came later than a test waits for it.
    const data = atob(canvas.toDataURL('image/jpeg', 0.8).split(',')[1]);
    const bytes = Uint8Array.from(data, (one) => one.charCodeAt(0));
    // A read still ends in a later turn, so that reads can overlap.
    await turn();
    return bytes.buffer;
  } finally {
    reading -= 1;
  }
}
/** What the save dialog answers next; a text is a refusal. */
let saves: boolean | string = true;
export async function savePicture(args: unknown) {
  calls.push({
    command: 'save_kept_screen_picture',
    args: structuredClone(args),
  });
  if (typeof saves === 'string') throw saves;
  return saves;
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
      /** The files of these pictures are gone. */
      lose: (...ids: string[]) => void;
      saves: (answer: boolean | string) => void;
      mostAtOnce: () => number;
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
  lose: (...ids) => ids.forEach((id) => missing.add(id)),
  saves: (answer) => {
    saves = answer;
  },
  mostAtOnce: () => mostAtOnce,
};
