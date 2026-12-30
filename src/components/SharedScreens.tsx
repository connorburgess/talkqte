import { memo, useId, useLayoutEffect, useRef, useState } from 'react';
import { X } from 'lucide-react';
import type { KeptScreen } from '../lib/meetingHistory';
import {
  dropHeldPresses,
  dropSecondPress,
  focusQuietly,
  settle,
} from '../lib/secondPress';
import { ASK_REMOVE_PICTURE } from '../lib/screenPictures';
import { clockTime } from '../lib/types';
import './shared-screens.css';

const count = (n: number) => `${n} ${n === 1 ? 'screen' : 'screens'}`;
const ALL = 'all';
const rowOf = (id: string) => `[data-screen="${id}"] button`;

/** One kept screen. Its text is other people's: shown as plain text only. */
const Row = memo(
  function Row({
    screen,
    part,
    off,
    asking,
    removing,
    remove,
    leave,
  }: {
    screen: KeptScreen;
    part: string;
    off: boolean;
    /** Its question is open: it has a picture, and × was pressed. */
    asking: boolean;
    removing: boolean;
    /** Asks first, or removes it if `sure`. */
    remove: (screen: KeptScreen, press: Event, sure?: boolean) => void;
    leave: (press?: Event) => void;
  }) {
    const ask = useId();
    return (
      <li data-screen={screen.id}>
        <time>{clockTime(screen.atMs)}</time>
        <p dir="auto">{screen.text}</p>
        {!asking && (
          <button
            type="button"
            className="icon-button"
            aria-label={`Remove screen at ${clockTime(screen.atMs)}${part}`}
            title="Remove screen"
            aria-disabled={off}
            onClick={(event) => remove(screen, event.nativeEvent)}
          >
            <X size={16} aria-hidden="true" />
          </button>
        )}
        {asking && (
          <div
            className="history-confirm"
            role="group"
            aria-labelledby={ask}
            onKeyDown={(event) => {
              if (event.key !== 'Escape' || off) return;
              event.preventDefault();
              leave();
            }}
          >
            <p id={ask}>{ASK_REMOVE_PICTURE}</p>
            <div className="history-actions">
              <button
                type="button"
                className="secondary-button shared-screens-keep"
                aria-describedby={ask}
                aria-disabled={off}
                onClick={(event) => leave(event.nativeEvent)}
              >
                Cancel
              </button>
              <button
                type="button"
                className="secondary-button history-danger"
                aria-disabled={off}
                onClick={(event) => remove(screen, event.nativeEvent, true)}
              >
                {removing ? 'Removing…' : 'Remove'}
              </button>
            </div>
          </div>
        )}
      </li>
    );
  },
  // Each read brings new objects for the same screens. A kept screen is never
  // edited, and `remove` and `leave` always act on what the page holds now.
  (was, now) =>
    was.screen.id === now.screen.id &&
    was.screen.atMs === now.screen.atMs &&
    was.part === now.part &&
    was.off === now.off &&
    was.asking === now.asking &&
    was.removing === now.removing,
);

/** The text from shared screens kept with a meeting, to read and remove.
 * Nothing at all for a meeting that has none. */
export function SharedScreens({
  screens,
  earlier = [],
  skipped = false,
  busy = false,
  remove,
}: {
  /** Oldest first. */
  screens: KeptScreen[];
  /** Those of the parts a resumed meeting continues. */
  earlier?: KeptScreen[];
  /** The meeting's file also holds some that can't be shown. */
  skipped?: boolean;
  busy?: boolean;
  /** One screen, or all of them. Resolves once the page shows what is left:
   * to a message if nothing was removed. */
  remove: (screen?: string) => Promise<string | undefined>;
}) {
  const id = useId();
  const section = useRef<HTMLElement>(null);
  const [open, setOpen] = useState(false);
  /** What the open question is about: all of them, or the ID of one. */
  const [asking, setAsking] = useState<string | null>(null);
  const [removing, setRemoving] = useState(false);
  // Set before the page renders again, so one press starts one removal.
  const started = useRef(false);
  const [said, setSaid] = useState('');
  const [refused, setRefused] = useState('');
  const focusNext = useRef<string | null>(null);
  useLayoutEffect(() => {
    const target = focusNext.current;
    if (!target) return;
    focusNext.current = null;
    const find = (what: string) =>
      section.current?.querySelector<HTMLElement>(what);
    focusQuietly(find(target) ?? find('h2'));
  });

  const all = [...earlier, ...screens];
  const total = all.length;
  const off = busy || removing;
  const idle = () => !busy && !started.current;

  const run = async (
    press: Event,
    screen: string | undefined,
    done: string,
    next: string,
  ) => {
    if (!idle()) return;
    started.current = true;
    setRemoving(true);
    setSaid('');
    setRefused('');
    dropSecondPress(press);
    const message = await remove(screen);
    started.current = false;
    setRemoving(false);
    setAsking(null);
    // What is under the pointer now is not what was pressed.
    settle();
    if (message) setRefused(message);
    else setSaid(done);
    // Not if the person has gone on to something else meanwhile.
    const at = document.activeElement;
    if (!at || at === document.body || section.current?.contains(at))
      focusNext.current = message
        ? screen
          ? rowOf(screen)
          : '.shared-screens-all'
        : next;
  };
  const ask = (what: string, press: Event) => {
    if (!idle()) return;
    dropSecondPress(press);
    setSaid('');
    setRefused('');
    setAsking(what);
    focusNext.current = '.shared-screens-keep';
  };
  const removeOne = (screen: KeptScreen, press: Event, sure = false) => {
    const at = all.findIndex((item) => item.id === screen.id);
    if (all[at]?.picture && !sure) return ask(screen.id, press);
    const next = all[at + 1] ?? all[at - 1];
    void run(
      press,
      screen.id,
      `Screen at ${clockTime(screen.atMs)} removed.`,
      next ? rowOf(next.id) : 'h2',
    );
  };
  // Rows are not drawn again for this alone.
  const leave = (press?: Event) => {
    if (!idle() || !asking) return;
    if (press) dropSecondPress(press);
    setAsking(null);
    focusNext.current = asking === ALL ? '.shared-screens-all' : rowOf(asking);
  };
  const latest = useRef({ removeOne, leave });
  latest.current = { removeOne, leave };
  const [row] = useState(() => ({
    remove: (screen: KeptScreen, press: Event, sure?: boolean) =>
      latest.current.removeOne(screen, press, sure),
    leave: (press?: Event) => latest.current.leave(press),
  }));

  if (!total && !skipped && !said && !refused) return null;
  const shown = open && total > 0;
  const confirming = asking === ALL && (total > 0 || skipped);
  const removeAll = !confirming && (shown || (!total && skipped)) && (
    <button
      type="button"
      className="secondary-button history-danger shared-screens-all"
      aria-disabled={off}
      onClick={(event) => ask(ALL, event.nativeEvent)}
    >
      Remove all…
    </button>
  );
  const list = (items: KeptScreen[], label: string, part: string) => (
    <ul aria-labelledby={label}>
      {items.map((screen) => (
        <Row
          key={screen.id}
          screen={screen}
          part={part}
          off={off}
          asking={asking === screen.id}
          removing={removing && asking === screen.id}
          {...row}
        />
      ))}
    </ul>
  );
  return (
    <section
      ref={section}
      className="history-section shared-screens"
      aria-labelledby={`${id}-heading`}
      onKeyDown={dropHeldPresses}
    >
      <div className="history-section-head">
        <h2 id={`${id}-heading`} tabIndex={-1}>
          Text from shared screens ({total})
        </h2>
        <div className="history-section-controls">
          {total > 0 && (
            <button
              type="button"
              className="secondary-button"
              aria-expanded={open}
              onClick={(event) => {
                dropSecondPress(event.nativeEvent);
                setOpen(!open);
                setAsking(null);
              }}
            >
              {open ? 'Hide text' : 'Show text'}
            </button>
          )}
          {removeAll}
        </div>
      </div>
      <p role="status" className={said ? 'history-help' : 'visually-hidden'}>
        {said}
      </p>
      {refused && <p role="alert">{refused}</p>}
      {skipped && (shown || !total) && (
        <p className="history-help">
          Some text can’t be shown: it is damaged or over the limit.
        </p>
      )}
      {confirming && (
        <div
          className="history-confirm"
          role="group"
          aria-labelledby={`${id}-ask`}
          onKeyDown={(event) => {
            if (event.key !== 'Escape' || off) return;
            event.preventDefault();
            leave();
          }}
        >
          <p id={`${id}-ask`}>
            {total
              ? `Remove the text${all.some((screen) => screen.picture) ? ' and pictures' : ''} of ${total === 1 ? 'this screen' : `all ${count(total)}`} from this meeting?`
              : 'Remove the text that can’t be shown from this meeting?'}{' '}
            This cannot be undone.
          </p>
          <div className="history-actions">
            <button
              type="button"
              className="secondary-button shared-screens-keep"
              aria-describedby={`${id}-ask`}
              aria-disabled={off}
              onClick={(event) => leave(event.nativeEvent)}
            >
              Cancel
            </button>
            <button
              type="button"
              className="secondary-button history-danger"
              aria-disabled={off}
              onClick={(event) =>
                void run(
                  event.nativeEvent,
                  undefined,
                  total ? `${count(total)} removed.` : 'Text removed.',
                  'h2',
                )
              }
            >
              {removing ? 'Removing…' : 'Remove all'}
            </button>
          </div>
        </div>
      )}
      {shown && (
        <>
          <p className="history-help">Removing a screen cannot be undone.</p>
          <div className="shared-screens-list">
            {earlier.length > 0 && (
              <>
                <h3 id={`${id}-earlier`}>Earlier parts</h3>
                {list(earlier, `${id}-earlier`, ', earlier part')}
                {screens.length > 0 && <h3 id={`${id}-now`}>This session</h3>}
              </>
            )}
            {screens.length > 0 &&
              list(screens, `${id}-${earlier.length ? 'now' : 'heading'}`, '')}
          </div>
        </>
      )}
    </section>
  );
}
