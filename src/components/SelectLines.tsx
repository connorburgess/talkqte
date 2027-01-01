import {
  memo,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type UIEvent,
} from 'react';
import { clockTime } from '../lib/types';
import {
  readPlace,
  restorePlace,
  scrollerOf,
  type TranscriptPlace,
} from '../lib/transcriptPlace';

export interface TranscriptRow {
  id: string;
  atMs: number;
  speaker: string;
  text: string;
  /** Why this line can't be asked about, if it can't. */
  leftOut?: 'forming' | 'echo' | 'kept';
  /** Left out of the list too, as in the transcript. Still counted. */
  hidden?: boolean;
}

export interface LineSelection {
  /** The chosen lines as they were when chosen. */
  lines: TranscriptRow[];
  /** Where Shift extends from. */
  from?: string;
  /** Both ends are chosen: the next choice starts again. */
  done?: boolean;
}

const LABELS = {
  forming: 'still being heard',
  echo: 'likely echo',
  kept: 'kept with It was me',
};
const REASONS = {
  forming: 'This line is still being heard. Choose it when it is finished.',
  echo: 'A likely echo can’t be asked about.',
  kept: 'A line kept with It was me can be asked about once the meeting is saved.',
};

export const timeRange = (lines: { atMs: number }[]) => {
  const first = clockTime(lines[0].atMs);
  const last = clockTime(lines[lines.length - 1].atMs);
  return first === last ? first : `${first}–${last}`;
};
export const lineCount = (count: number) =>
  `${count} ${count === 1 ? 'line' : 'lines'}`;

/** Whether these are still neighbours, unchanged, among lines that count. */
function stillThere(chosen: TranscriptRow[], rows: TranscriptRow[]) {
  const usable = rows.filter((row) => !row.leftOut);
  const start = usable.findIndex((row) => row.id === chosen[0].id);
  return (
    start >= 0 &&
    chosen.every((line, index) => {
      const now = usable[start + index];
      return now?.id === line.id && now.text === line.text;
    })
  );
}

function leftOutText(chosen: TranscriptRow[], rows: TranscriptRow[]) {
  const at = (id: string) => rows.findIndex((row) => row.id === id);
  const within = rows.slice(
    at(chosen[0].id),
    at(chosen[chosen.length - 1].id) + 1,
  );
  const count = (reason: TranscriptRow['leftOut']) =>
    within.filter((row) => row.leftOut === reason).length;
  const [echoes, kept, forming] = [
    count('echo'),
    count('kept'),
    count('forming'),
  ];
  const parts = [
    echoes && `${echoes} likely ${echoes === 1 ? 'echo' : 'echoes'}`,
    kept && `${lineCount(kept)} kept with It was me`,
    forming && `${lineCount(forming)} still being heard`,
  ].filter(Boolean);
  return parts.length ? ` Left out: ${parts.join(', ')}.` : '';
}

// Props are plain values, so a new line in a long call draws only itself.
const Row = memo(function Row({
  element,
  id,
  time,
  speaker,
  named,
  text,
  leftOut,
  chosen,
  active,
}: {
  element: string;
  id: string;
  time: string;
  speaker: string;
  /** Shows the name; otherwise only a screen reader gets it. */
  named: boolean;
  text: string;
  leftOut?: TranscriptRow['leftOut'];
  chosen: boolean;
  active: boolean;
}) {
  return (
    <div
      role="option"
      id={element}
      data-row={id}
      aria-selected={chosen}
      aria-disabled={!!leftOut || undefined}
      className={`select-line${active ? ' is-active' : ''}`}
    >
      <time>{time}</time>
      <span className="select-line-words">
        {(named || leftOut) && (
          <span className="select-line-speaker">
            {speaker}
            {leftOut && `${speaker && ' · '}${LABELS[leftOut]}`}
          </span>
        )}
        {!named && !leftOut && speaker && (
          <span className="visually-hidden">{speaker} </span>
        )}
        <span>{text}</span>
      </span>
    </div>
  );
});

/** The transcript as one list of lines, to choose an unbroken run of them. */
export function SelectLines({
  rows,
  rowElement,
  place,
  selection,
  onSelect,
  reviewing,
  problem,
  onReview,
  onCancel,
}: {
  rows: TranscriptRow[];
  rowElement: (id: string) => string;
  /** Where the transcript was, so the list opens at the same lines. */
  place?: TranscriptPlace;
  selection: LineSelection;
  onSelect: (selection: LineSelection) => void;
  reviewing: boolean;
  problem?: ReactNode;
  onReview: (event: UIEvent) => void;
  onCancel: (event: UIEvent) => void;
}) {
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const shown = rows.filter((row) => !row.hidden);
  const [active, setActive] = useState(
    () =>
      selection.lines[0]?.id ??
      shown.find((row) => rowElement(row.id) === place?.element)?.id ??
      shown[0]?.id,
  );
  const [refusal, setRefusal] = useState('');
  // If the active line goes, the one now in its place takes over.
  const lastAt = useRef(0);
  const activeRow = shown.some((row) => row.id === active)
    ? active
    : shown[Math.min(lastAt.current, shown.length - 1)]?.id;
  useLayoutEffect(() => {
    lastAt.current = Math.max(
      0,
      shown.findIndex((row) => row.id === activeRow),
    );
    setActive(activeRow);
  }, [rows, activeRow]);
  const { lines } = selection;
  const chosen = new Set(lines.map((row) => row.id));
  const holds = !lines.length || stillThere(lines, rows);

  // Lines can arrive late, above the ones being read. Keep those still.
  const reading = useRef(place);
  const scroller = () => scrollerOf(list.current);
  const remember = () => {
    reading.current = readPlace(list.current?.children ?? [], scroller());
  };
  useLayoutEffect(() => {
    restorePlace(reading.current, scroller());
    remember();
  }, [rows]);
  useLayoutEffect(() => {
    list.current?.focus({ preventScroll: true });
    const box: HTMLElement | Window = scroller() ?? window;
    box.addEventListener('scroll', remember, { passive: true });
    return () => box.removeEventListener('scroll', remember);
  }, []);

  function between(a: string, b: string) {
    const [from, to] = [a, b]
      .map((end) => rows.findIndex((row) => row.id === end))
      .sort((x, y) => x - y);
    return from < 0
      ? []
      : rows.slice(from, to + 1).filter((row) => !row.leftOut);
  }
  function choose(row: TranscriptRow, extend = false) {
    setActive(row.id);
    setRefusal('');
    const from =
      holds && rows.some((other) => other.id === selection.from)
        ? selection.from
        : undefined;
    if (extend) {
      const start = from ?? activeRow ?? row.id;
      onSelect({ lines: between(start, row.id), from: start, done: true });
    } else if (row.leftOut) {
      setRefusal(REASONS[row.leftOut]);
    } else if (from && !selection.done) {
      onSelect({ lines: between(from, row.id), from, done: true });
    } else {
      onSelect({ lines: [row], from: row.id });
    }
  }
  function click(event: MouseEvent) {
    if (reviewing || !(event.target instanceof Element)) return;
    const target = event.target.closest<HTMLElement>('[data-row]');
    const row = shown.find((row) => row.id === target?.dataset.row);
    if (row) choose(row, event.shiftKey);
  }
  function key(event: KeyboardEvent) {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const at = shown.findIndex((row) => row.id === activeRow);
    const to = {
      ArrowUp: at - 1,
      ArrowDown: at + 1,
      PageUp: at - 10,
      PageDown: at + 10,
      Home: 0,
      End: shown.length - 1,
    }[event.key];
    if (to !== undefined) {
      event.preventDefault();
      const row = shown[Math.max(0, Math.min(shown.length - 1, to))];
      if (!row || reviewing) return;
      if (event.shiftKey) choose(row, true);
      else {
        setActive(row.id);
        setRefusal('');
      }
      document
        .getElementById(rowElement(row.id))
        ?.scrollIntoView({ block: 'nearest' });
      // A line can arrive before the browser reports this scroll.
      remember();
    } else if (event.key === ' ' || event.key === 'Enter') {
      event.preventDefault();
      // A held key that opened this list must not choose or review.
      if (event.repeat || reviewing) return;
      if (event.key === 'Enter') {
        if (ready) onReview(event);
      } else if (shown[at]) choose(shown[at], event.shiftKey);
    }
  }

  const ready = lines.length > 0 && holds && !reviewing;
  const status = refusal
    ? refusal
    : !lines.length
      ? 'Choose the first line, then the last.'
      : !holds
        ? 'The transcript changed inside your selection. Choose the lines again.'
        : `${timeRange(lines)}.${leftOutText(lines, rows)} ${
            selection.done ? '' : 'Choose the last line, or review this one. '
          }Nothing is sent yet.`;
  return (
    <>
      <div className="select-lines-head">
        <h2 id={`${id}-heading`} tabIndex={-1}>
          Select the lines to ask about
        </h2>
        <button type="button" className="text-button" onClick={onCancel}>
          Cancel
        </button>
      </div>
      {problem}
      <p id={`${id}-keys`} className="visually-hidden">
        Up and Down move. Space chooses the first line, then the last. Shift
        with Up or Down extends. Enter reviews. Escape leaves.
      </p>
      <div
        ref={list}
        role="listbox"
        aria-multiselectable="true"
        aria-labelledby={`${id}-heading`}
        aria-describedby={`${id}-keys`}
        aria-activedescendant={activeRow && rowElement(activeRow)}
        tabIndex={0}
        className="select-lines-list"
        onClick={click}
        onKeyDown={key}
      >
        {shown.map((row, index) => (
          <Row
            key={row.id}
            element={rowElement(row.id)}
            id={row.id}
            time={clockTime(row.atMs)}
            speaker={row.speaker}
            named={
              !!row.speaker &&
              (row.speaker !== shown[index - 1]?.speaker ||
                !!shown[index - 1]?.leftOut)
            }
            text={row.text}
            leftOut={row.leftOut}
            chosen={holds && chosen.has(row.id)}
            active={row.id === activeRow}
          />
        ))}
      </div>
      <div className="select-lines-foot">
        <button
          type="button"
          className="primary-button"
          disabled={!ready}
          onClick={onReview}
        >
          {reviewing
            ? 'Checking…'
            : lines.length && holds
              ? `Review ${lineCount(lines.length)}`
              : 'Review'}
        </button>
        <p role="status">{status}</p>
      </div>
    </>
  );
}
