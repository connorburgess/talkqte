import { memo, useId, useLayoutEffect, useRef, useState } from 'react';
import { X } from 'lucide-react';
import type { KeptScreen } from '../lib/meetingHistory';
import {
  dropHeldPresses,
  dropSecondPress,
  focusQuietly,
  settle,
} from '../lib/secondPress';
import { clockTime } from '../lib/types';
import './shared-screens.css';

const count = (n: number) => `${n} ${n === 1 ? 'screen' : 'screens'}`;
const rowOf = (id: string) => `[data-screen="${id}"] button`;

/** One kept screen. Its text is other people's: shown as plain text only. */
const Row = memo(
  function Row({
    screen,
    part,
    off,
    remove,
  }: {
    screen: KeptScreen;
    part: string;
    off: boolean;
    remove: (screen: KeptScreen, press: Event) => void;
  }) {
    return (
      <li data-screen={screen.id}>
        <time>{clockTime(screen.atMs)}</time>
        <p dir="auto">{screen.text}</p>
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
      </li>
    );
  },
  // Each read brings new objects for the same screens. A kept screen is never
  // edited, and `remove` always acts on what the page holds now.
  (was, now) =>
    was.screen.id === now.screen.id &&
    was.screen.atMs === now.screen.atMs &&
    was.part === now.part &&
    was.off === now.off,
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
  const [asking, setAsking] = useState(false);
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
    setAsking(false);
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
  const removeOne = (screen: KeptScreen, press: Event) => {
    const at = all.findIndex((item) => item.id === screen.id);
    const next = all[at + 1] ?? all[at - 1];
    void run(
      press,
      screen.id,
      `Screen at ${clockTime(screen.atMs)} removed.`,
      next ? rowOf(next.id) : 'h2',
    );
  };
  // Rows are not drawn again for this alone.
  const latest = useRef(removeOne);
  latest.current = removeOne;
  const [removeRow] = useState(
    () => (screen: KeptScreen, press: Event) => latest.current(screen, press),
  );
  const leave = () => {
    setAsking(false);
    focusNext.current = '.shared-screens-all';
  };

  if (!total && !skipped && !said && !refused) return null;
  const shown = open && total > 0;
  const confirming = asking && (total > 0 || skipped);
  const removeAll = !confirming && (shown || (!total && skipped)) && (
    <button
      type="button"
      className="secondary-button history-danger shared-screens-all"
      aria-disabled={off}
      onClick={(event) => {
        if (!idle()) return;
        dropSecondPress(event.nativeEvent);
        setSaid('');
        setRefused('');
        setAsking(true);
        focusNext.current = '.shared-screens-keep';
      }}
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
          remove={removeRow}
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
                setAsking(false);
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
            if (event.key !== 'Escape' || !idle()) return;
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
              onClick={(event) => {
                if (!idle()) return;
                dropSecondPress(event.nativeEvent);
                leave();
              }}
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
