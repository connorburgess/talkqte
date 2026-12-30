import {
  memo,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react';
import { ChevronLeft, ChevronRight, ImageOff, X } from 'lucide-react';
import { saveKeptScreenPicture } from '../lib/meetingHistory';
import {
  dropHeldPresses,
  dropSecondPress,
  focusQuietly,
  settle,
} from '../lib/secondPress';
import {
  NO_TEXT,
  picturesFull,
  type Loaded,
  type PicturedScreen,
  type ScreenPictures,
} from '../lib/screenPictures';
import { clockTime } from '../lib/types';
import './screen-pictures.css';

/** One small picture that opens the full one. Its place keeps its size before
 * the picture is there, so nothing on the page moves. */
export const ScreenThumb = memo(
  function ScreenThumb({
    screen,
    pictures,
    open,
    tabIndex,
    showTime = false,
  }: {
    screen: PicturedScreen;
    pictures: ScreenPictures;
    open: (screen: string, from: HTMLElement) => void;
    tabIndex?: number;
    showTime?: boolean;
  }) {
    const button = useRef<HTMLButtonElement>(null);
    const [last, setLast] = useState<{ of: ScreenPictures; loaded: Loaded }>();
    const loaded =
      last?.of === pictures ? last.loaded : pictures.known(screen.id);
    const seen = !!loaded;
    useEffect(() => {
      if (seen || !button.current) return;
      let stop = () => {};
      const near = new IntersectionObserver(
        ([entry]) => {
          stop();
          stop = entry.isIntersecting
            ? pictures.want(screen.id, (loaded) =>
                setLast({ of: pictures, loaded }),
              )
            : () => {};
        },
        { rootMargin: '300px' },
      );
      near.observe(button.current);
      return () => {
        near.disconnect();
        stop();
      };
    }, [screen.id, pictures, seen]);
    const missing = loaded && 'problem' in loaded;
    const { width, height } = screen.picture;
    return (
      <button
        ref={button}
        type="button"
        className="screen-thumb"
        data-picture={screen.id}
        tabIndex={tabIndex}
        aria-label={`Shared screen at ${clockTime(screen.atMs)}${missing ? ', picture missing' : ''}`}
        // A key held on Close comes here with the focus.
        onKeyDown={dropHeldPresses}
        onClick={(event) => {
          dropSecondPress(event.nativeEvent);
          open(screen.id, event.currentTarget);
        }}
      >
        <span
          className="screen-thumb-picture"
          style={{ aspectRatio: `${width} / ${height}` }}
        >
          {loaded && 'src' in loaded && (
            <img src={loaded.src} alt="" draggable={false} />
          )}
          {missing && (
            <>
              <ImageOff size={18} aria-hidden="true" />
              <span>Missing</span>
            </>
          )}
        </span>
        {showTime && <time>{clockTime(screen.atMs)}</time>}
      </button>
    );
  },
  (was, now) =>
    was.screen.id === now.screen.id &&
    was.screen.atMs === now.screen.atMs &&
    was.pictures === now.pictures &&
    was.open === now.open &&
    was.tabIndex === now.tabIndex,
);

/** All pictures of a meeting in one row above its transcript. One stop for the
 * Tab key; the arrow keys go through them. */
export function ScreenStrip({
  screens,
  pictures,
  open,
}: {
  /** Oldest first. */
  screens: PicturedScreen[];
  pictures: ScreenPictures;
  open: (screen: string, from: HTMLElement) => void;
}) {
  const id = useId();
  const list = useRef<HTMLUListElement>(null);
  const [current, setCurrent] = useState('');
  if (!screens.length) return null;
  const at = Math.max(
    0,
    screens.findIndex((screen) => screen.id === current),
  );
  const move = (event: KeyboardEvent) => {
    const to = {
      ArrowLeft: at - 1,
      ArrowRight: at + 1,
      Home: 0,
      End: screens.length - 1,
    }[event.key];
    if (to === undefined || event.altKey || event.ctrlKey || event.metaKey)
      return;
    event.preventDefault();
    const next = screens[Math.min(screens.length - 1, Math.max(0, to))];
    setCurrent(next.id);
    const button = list.current?.querySelector<HTMLElement>(
      `[data-picture="${next.id}"]`,
    );
    button?.focus({ preventScroll: true });
    button?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  };
  return (
    <section
      className="history-section screen-strip"
      aria-labelledby={`${id}-heading`}
    >
      <h2 id={`${id}-heading`} tabIndex={-1}>
        Shared screens ({screens.length})
      </h2>
      {screens.length > 1 && (
        <p id={`${id}-keys`} className="visually-hidden">
          The left and right arrow keys move between them.
        </p>
      )}
      <ul
        ref={list}
        aria-labelledby={`${id}-heading`}
        onKeyDown={move}
        onFocus={(event) => {
          const picture = (event.target as HTMLElement).dataset.picture;
          if (picture) setCurrent(picture);
        }}
      >
        {screens.map((screen, index) => (
          <li key={screen.id}>
            <ScreenThumb
              screen={screen}
              pictures={pictures}
              open={open}
              tabIndex={index === at ? 0 : -1}
              showTime
            />
          </li>
        ))}
      </ul>
      {picturesFull(screens) && (
        <p className="history-help">
          This meeting has as many pictures as it can hold. Later screens have
          only their text.
        </p>
      )}
    </section>
  );
}

/** One picture at full size with its text beside it. */
export function ScreenDialog({
  meeting,
  screens,
  shown,
  pictures,
  busy,
  show,
  closed,
  remove,
}: {
  meeting: string;
  screens: PicturedScreen[];
  /** The ID of the one on screen; `null` closes it. */
  shown: string | null;
  pictures: ScreenPictures;
  busy: boolean;
  show: (screen: string | null) => void;
  /** It has closed, with this one on screen last. */
  closed: (screen: string | undefined) => void;
  /** Resolves to a message if it was not removed. */
  remove: (screen: string) => Promise<string | undefined>;
}) {
  const id = useId();
  const dialog = useRef<HTMLDialogElement>(null);
  const [full, setFull] = useState<{ of: string; loaded: Loaded }>();
  const [asking, setAsking] = useState(false);
  const [working, setWorking] = useState<'save' | 'remove' | null>(null);
  const started = useRef(false);
  const [said, setSaid] = useState('');
  const [refused, setRefused] = useState('');
  const focusNext = useRef<string | null>(null);
  // A removed one leaves the list before its removal says how it went. Until
  // then it stays on screen.
  const found = screens.findIndex((screen) => screen.id === shown);
  const last = useRef<{ screen: PicturedScreen; at: number }>(undefined);
  if (found >= 0) last.current = { screen: screens[found], at: found };
  const on = found >= 0 || working === 'remove' ? last.current : undefined;
  const at = on?.at ?? -1;
  const screen = on?.screen;
  const isOpen = !!screen;

  useEffect(() => {
    const element = dialog.current;
    if (!element) return;
    if (isOpen && !element.open) {
      setSaid('');
      element.showModal();
      element.querySelector<HTMLElement>('h2')?.focus();
    }
    if (!isOpen && element.open) {
      element.close();
      // Only now can the page behind it take the focus.
      closed(last.current?.screen.id);
    }
  }, [isOpen]);
  useEffect(() => {
    setAsking(false);
    setRefused('');
  }, [shown]);
  useEffect(() => {
    if (!shown) return setFull(undefined);
    let wanted = true;
    void pictures.full(shown).then((loaded) => {
      if (wanted) setFull({ of: shown, loaded });
    });
    return () => {
      wanted = false;
    };
  }, [shown, pictures]);
  useLayoutEffect(() => {
    const target = focusNext.current;
    if (!target) return;
    focusNext.current = null;
    focusQuietly(
      dialog.current?.querySelector<HTMLElement>(target) ??
        dialog.current?.querySelector<HTMLElement>('h2'),
    );
  });

  const idle = () => !busy && !started.current;
  const off = busy || !!working;
  const go = (step: number) => {
    const next = screens[at + step];
    if (!next || !idle()) return;
    setSaid('');
    show(next.id);
  };
  const close = () => {
    if (idle()) show(null);
  };
  const save = async () => {
    if (!screen || !idle()) return;
    started.current = true;
    setWorking('save');
    setSaid('');
    setRefused('');
    try {
      if (await saveKeptScreenPicture(meeting, screen.id))
        setSaid('Picture saved.');
    } catch (problem) {
      setRefused(
        typeof problem === 'string'
          ? problem
          : 'The picture could not be saved. Try again.',
      );
    }
    started.current = false;
    setWorking(null);
  };
  const removeShown = async (press: Event) => {
    if (!screen || !idle()) return;
    started.current = true;
    setWorking('remove');
    setSaid('');
    setRefused('');
    dropSecondPress(press);
    const next = screens[at + 1] ?? screens[at - 1];
    const message = await remove(screen.id);
    started.current = false;
    setWorking(null);
    settle();
    if (message) {
      setRefused(message);
      setAsking(false);
      focusNext.current = '.screen-dialog-remove';
      return;
    }
    setSaid(`Screen at ${clockTime(screen.atMs)} removed.`);
    show(next?.id ?? null);
    focusNext.current = 'h2';
  };
  const loaded = full?.of === shown ? full?.loaded : undefined;
  const time = screen ? clockTime(screen.atMs) : '';
  return (
    <dialog
      ref={dialog}
      className="export-dialog screen-dialog"
      aria-labelledby={`${id}-title`}
      onCancel={(event) => {
        event.preventDefault();
        if (asking && idle()) {
          setAsking(false);
          focusNext.current = '.screen-dialog-remove';
        } else close();
      }}
      onKeyDown={(event) => {
        dropHeldPresses(event);
        if (
          asking ||
          event.altKey ||
          event.ctrlKey ||
          event.metaKey ||
          event.shiftKey
        )
          return;
        if (event.key === 'ArrowLeft') go(-1);
        else if (event.key === 'ArrowRight') go(1);
        else return;
        event.preventDefault();
      }}
    >
      {screen && (
        <>
          <div className="dialog-heading">
            <h2 id={`${id}-title`} tabIndex={-1}>
              Shared screen at {time}
            </h2>
            <button
              type="button"
              className="icon-button"
              aria-label="Close shared screen"
              onClick={(event) => {
                // The page is under the pointer now, with its own buttons.
                dropSecondPress(event.nativeEvent);
                close();
              }}
            >
              <X size={20} aria-hidden="true" />
            </button>
          </div>
          <div className="screen-dialog-body">
            <div className="screen-dialog-picture">
              {loaded && 'src' in loaded ? (
                <img
                  src={loaded.src}
                  width={screen.picture.width}
                  height={screen.picture.height}
                  alt={
                    screen.text === NO_TEXT
                      ? `Shared screen at ${time}. No text was read from it.`
                      : `Shared screen at ${time}. Its text follows.`
                  }
                />
              ) : (
                <div
                  className="screen-dialog-empty"
                  style={{
                    aspectRatio: `${screen.picture.width} / ${screen.picture.height}`,
                  }}
                >
                  {loaded ? (
                    <p>
                      <ImageOff size={20} aria-hidden="true" />
                      {loaded.problem} You can remove what is left of it.
                    </p>
                  ) : (
                    <p>Opening…</p>
                  )}
                </div>
              )}
            </div>
            <section
              className="screen-dialog-text"
              aria-labelledby={`${id}-text`}
              tabIndex={0}
            >
              <h3 id={`${id}-text`}>Text on this screen</h3>
              <p dir="auto">{screen.text}</p>
            </section>
          </div>
          <p
            role="status"
            className={said ? 'history-help' : 'visually-hidden'}
          >
            {said || `${at + 1} of ${screens.length}`}
          </p>
          {refused && (
            <p role="alert" className="export-error">
              {refused}
            </p>
          )}
          {asking ? (
            <div
              className="dialog-actions"
              role="group"
              aria-labelledby={`${id}-ask`}
            >
              <p id={`${id}-ask`}>
                Remove this picture and its text from the meeting? This cannot
                be undone.
              </p>
              <button
                type="button"
                className="secondary-button screen-dialog-keep"
                aria-describedby={`${id}-ask`}
                aria-disabled={off}
                onClick={(event) => {
                  if (!idle()) return;
                  dropSecondPress(event.nativeEvent);
                  setAsking(false);
                  focusNext.current = '.screen-dialog-remove';
                }}
              >
                Cancel
              </button>
              <button
                type="button"
                className="secondary-button history-danger"
                aria-disabled={off}
                onClick={(event) => void removeShown(event.nativeEvent)}
              >
                {working === 'remove' ? 'Removing…' : 'Remove'}
              </button>
            </div>
          ) : (
            <div className="dialog-actions">
              <div className="screen-dialog-steps">
                <button
                  type="button"
                  className="icon-button"
                  aria-label="Previous shared screen"
                  title="Previous"
                  aria-disabled={off || at === 0}
                  onClick={() => go(-1)}
                >
                  <ChevronLeft size={20} aria-hidden="true" />
                </button>
                <span aria-hidden="true">
                  {at + 1} of {screens.length}
                </span>
                <button
                  type="button"
                  className="icon-button"
                  aria-label="Next shared screen"
                  title="Next"
                  aria-disabled={off || at === screens.length - 1}
                  onClick={() => go(1)}
                >
                  <ChevronRight size={20} aria-hidden="true" />
                </button>
              </div>
              <button
                type="button"
                className="secondary-button history-danger screen-dialog-remove"
                aria-disabled={off}
                onClick={(event) => {
                  if (!idle()) return;
                  dropSecondPress(event.nativeEvent);
                  setSaid('');
                  setRefused('');
                  setAsking(true);
                  focusNext.current = '.screen-dialog-keep';
                }}
              >
                Remove…
              </button>
              <button
                type="button"
                className="secondary-button"
                aria-disabled={off || !loaded || 'problem' in loaded}
                onClick={() => {
                  if (loaded && 'src' in loaded) void save();
                }}
              >
                {working === 'save' ? 'Saving…' : 'Save picture…'}
              </button>
            </div>
          )}
        </>
      )}
    </dialog>
  );
}
