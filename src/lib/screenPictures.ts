import { failure, type KeptScreen } from './meetingHistory';

/** A kept screen that has a picture. */
export type PicturedScreen = KeptScreen & {
  picture: NonNullable<KeptScreen['picture']>;
};
export const pictured = (screens: readonly KeptScreen[]) =>
  screens.filter((screen): screen is PicturedScreen => !!screen.picture);

/** The limits of `src-tauri/src/screen_pictures.rs`: whether a meeting's next
 * screen would have had its text only. */
export const picturesFull = (screens: readonly PicturedScreen[]) =>
  screens.length >= 200 ||
  screens.reduce((sum, { picture }) => sum + picture.bytes, 500_000) >
    60_000_000;

/** What stands for the text of a picture without words
 * (`src-tauri/src/screen_text.rs`). */
export const NO_TEXT = 'No text was read from this picture.';
/** Asked wherever one picture is removed. */
export const ASK_REMOVE_PICTURE =
  'Remove this picture and its text from the meeting? This cannot be undone.';

const UNSHOWN = 'This picture can’t be shown.';
/** Twice the height a small picture is drawn at. */
const SMALL_HEIGHT = 192;
const AT_ONCE = 2;

const small = async (bytes: ArrayBuffer) => {
  const image = await createImageBitmap(
    new Blob([bytes], { type: 'image/jpeg' }),
  );
  const scale = Math.min(1, SMALL_HEIGHT / image.height);
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(image.width * scale));
  canvas.height = Math.max(1, Math.round(image.height * scale));
  canvas.getContext('2d')?.drawImage(image, 0, 0, canvas.width, canvas.height);
  image.close();
  return canvas.toDataURL('image/jpeg', 0.8);
};
const whole = async (bytes: ArrayBuffer) => {
  const image = new Blob([bytes], { type: 'image/jpeg' });
  // Read once here, so that a damaged file is said to be one.
  (await createImageBitmap(image)).close();
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error(UNSHOWN));
    reader.readAsDataURL(image);
  });
};

/** A picture to show, or why there is none. */
export type Loaded = { src: string } | { problem: string };

/** The pictures of one saved meeting, as its files are now. If some may be gone,
 * the page makes a new one, and everything that shows a picture reads it again.
 * Small ones are made one after another as
 * they come near the screen, the latest wanted first, and kept as small files.
 * A full one is read when it is opened and not kept. */
export class ScreenPictures {
  private readonly made = new Map<string, Loaded>();
  private readonly waiting = new Map<string, Set<(loaded: Loaded) => void>>();
  private readonly running = new Map<string, Set<(loaded: Loaded) => void>>();

  constructor(
    private readonly read: (screen: string) => Promise<ArrayBuffer>,
  ) {}

  known(screen: string) {
    return this.made.get(screen);
  }

  /** Calls `done` once there is a small one. Returns how to stop waiting. */
  want(screen: string, done: (loaded: Loaded) => void) {
    const known = this.made.get(screen);
    if (known) {
      done(known);
      return () => {};
    }
    const running = this.running.get(screen);
    if (running) {
      running.add(done);
      return () => void running.delete(done);
    }
    const waiting = this.waiting.get(screen) ?? new Set();
    // Last in the map is next.
    this.waiting.delete(screen);
    this.waiting.set(screen, waiting.add(done));
    this.next();
    return () => {
      waiting.delete(done);
      if (!waiting.size && this.waiting.get(screen) === waiting)
        this.waiting.delete(screen);
    };
  }

  full(screen: string) {
    return this.load(screen, whole);
  }

  /** After a removal: lets go of the small pictures of all other screens. */
  keepOnly(screens: readonly KeptScreen[]) {
    const kept = new Set(screens.map(({ id }) => id));
    for (const screen of this.made.keys())
      if (!kept.has(screen)) this.made.delete(screen);
  }

  private async load(
    screen: string,
    make: (bytes: ArrayBuffer) => Promise<string>,
  ): Promise<Loaded> {
    let bytes: ArrayBuffer;
    try {
      bytes = await this.read(screen);
    } catch (problem) {
      return { problem: failure(problem, UNSHOWN) };
    }
    try {
      return { src: await make(bytes) };
    } catch {
      return { problem: UNSHOWN };
    }
  }

  private next() {
    if (this.running.size >= AT_ONCE) return;
    const last = [...this.waiting].pop();
    if (!last) return;
    const [screen, waiting] = last;
    this.waiting.delete(screen);
    this.running.set(screen, waiting);
    void this.load(screen, small).then((loaded) => {
      this.made.set(screen, loaded);
      this.running.delete(screen);
      waiting.forEach((done) => done(loaded));
      this.next();
    });
    this.next();
  }
}

/** Places each screen after the last item that began before it. `items` and
 * `screens` are in order of time. The number is how many items go before. */
export function placeScreens<T extends { atMs: number }>(
  starts: readonly number[],
  screens: readonly T[],
) {
  const places = new Map<number, T[]>();
  let at = 0;
  for (const screen of screens) {
    while (at < starts.length && starts[at] <= screen.atMs) at += 1;
    places.set(at, [...(places.get(at) ?? []), screen]);
  }
  return places;
}
