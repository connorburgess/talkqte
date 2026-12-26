import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from 'react';
import { Bookmark, X } from 'lucide-react';
import * as bridge from '../lib/bridge';
import {
  dropHeldPress,
  dropHeldPresses,
  dropSecondPress,
} from '../lib/secondPress';
import { clockTime, type Segment, type Snapshot } from '../lib/types';
import './transcript-marks.css';

/** A press Rust has not confirmed in a snapshot yet. `accepted` is the
 * snapshot revision on screen when Rust took it. */
type Press = { marked: boolean; accepted?: number };
type Presses = { session?: string; lines: ReadonlyMap<string, Press> };

// Rust holds the marks and drops one with its line. A press shows at once
// and is forgotten when Rust refuses it, or once it is taken and a snapshot
// agrees or a newer one arrives. The page never keeps a mark of its own.
export function useTranscriptMarks(
  session: string | undefined,
  lines: Segment[],
  snapshot: Pick<Snapshot, 'markedLines' | 'revision'> | null,
  setError: Dispatch<SetStateAction<string>>,
) {
  const [presses, setPresses] = useState<Presses>({ lines: new Map() });
  const revision = snapshot?.revision ?? 0;
  const latest = useRef({ presses, revision });
  const refusal = useRef('');
  const saved = new Set(session ? snapshot?.markedLines : []);
  const pressed =
    session && session === presses.session ? presses.lines : undefined;
  const isMarked = (id: string) => pressed?.get(id)?.marked ?? saved.has(id);
  const marked = session
    ? lines.filter((line) => !line.partial && isMarked(line.id))
    : [];
  const selected = new Set(marked.map((line) => line.id));

  useLayoutEffect(() => {
    latest.current = { presses, revision };
    if (!presses.lines.size) return;
    const shown = new Set(lines.map((line) => line.id));
    const waiting = [...(pressed ?? [])].filter(
      ([id, press]) =>
        shown.has(id) &&
        (press.accepted === undefined ||
          (press.accepted === revision && saved.has(id) !== press.marked)),
    );
    if (waiting.length !== presses.lines.size)
      setPresses({ session, lines: new Map(waiting) });
  });

  function toggle(id: string) {
    if (!session) return;
    const press: Press = { marked: !isMarked(id) };
    const { current: refused } = refusal;
    if (refused) setError((shown) => (shown === refused ? '' : shown));
    refusal.current = '';
    // A later press on the same line, or the line's end, replaces this one.
    const answer = (next?: Press) =>
      setPresses((now) => {
        if (now.session !== session || now.lines.get(id) !== press) return now;
        const lines = new Map(now.lines);
        if (next) lines.set(id, next);
        else lines.delete(id);
        return { session, lines };
      });
    setPresses((now) => ({
      session,
      lines: new Map(now.session === session ? now.lines : []).set(id, press),
    }));
    bridge
      .command('mark_transcript_line', { session, id, marked: press.marked })
      .then(
        () => answer({ ...press, accepted: latest.current.revision }),
        (problem: unknown) => {
          const { presses: now } = latest.current;
          if (now.session === session && now.lines.get(id) === press) {
            refusal.current =
              problem instanceof Error ? problem.message : String(problem);
            setError(refusal.current);
          }
          answer();
        },
      );
  }
  return { marked, toggle, selected };
}

export function MarkLine({
  line,
  pressed,
  toggle,
}: {
  line: Segment;
  pressed: boolean;
  toggle: (id: string) => void;
}) {
  const label = 'Mark line at ' + clockTime(line.atMs);
  return (
    <button
      type="button"
      className="icon-button transcript-mark"
      aria-label={label}
      aria-pressed={pressed}
      title={pressed ? 'Remove mark' : label}
      onKeyDown={dropHeldPress}
      onClick={() => toggle(line.id)}
    >
      <Bookmark
        aria-hidden="true"
        size={15}
        fill={pressed ? 'currentColor' : 'none'}
      />
    </button>
  );
}

export function TranscriptMarks({
  open,
  setOpen,
  marked,
  toggle,
  jump,
}: {
  open: boolean;
  setOpen: (open: boolean) => void;
  marked: Segment[];
  toggle: (id: string) => void;
  jump: (id: string) => void;
}) {
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const container = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLElement>(null);
  const focusedRow = useRef<HTMLElement | null>(null);
  const previous = useRef<string[]>([]);

  // A disappearing row can leave focus on body without firing blur.
  useLayoutEffect(() => {
    const section = list.current;
    const panel = section?.closest<HTMLElement>('[role="tabpanel"]');
    const remember = (event: FocusEvent) => {
      const target = event.target;
      focusedRow.current =
        target instanceof Element && section?.contains(target)
          ? target.closest<HTMLElement>('[data-mark-id]')
          : null;
    };
    document.addEventListener('focusin', remember);
    return () => {
      document.removeEventListener('focusin', remember);
      if (section?.contains(document.activeElement))
        panel?.focus({ preventScroll: true });
    };
  }, []);

  useLayoutEffect(() => {
    const row = focusedRow.current;
    const ids = marked.map((line) => line.id);
    if (open && row && !row.isConnected) {
      const index = previous.current.indexOf(row.dataset.markId!);
      const neighbors = [
        ...previous.current.slice(index + 1),
        ...previous.current.slice(0, index).reverse(),
      ];
      const next = neighbors.find((key) => ids.includes(key));
      const button = list.current
        ?.querySelectorAll('.transcript-mark-row')
        [ids.indexOf(next ?? '')]?.querySelector('button');
      (button ?? trigger.current)?.focus();
    }
    if (previous.current.length && !ids.length) setOpen(false);
    previous.current = ids;
  }, [marked, open]);

  useLayoutEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => {
      if (
        event.target instanceof Node &&
        !container.current?.contains(event.target)
      )
        setOpen(false);
    };
    // WebKit mouse presses can focus the panel before the button receives
    // its click. Closing on blur would discard that click.
    const escape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.isComposing || event.defaultPrevented)
        return;
      const panel = container.current?.closest('[role="tabpanel"]');
      if (
        event.target !== document.body &&
        !(event.target instanceof Node && panel?.contains(event.target))
      )
        return;
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      trigger.current?.focus({ preventScroll: true });
    };
    document.addEventListener('pointerdown', outside, true);
    document.addEventListener('keydown', escape, true);
    return () => {
      document.removeEventListener('pointerdown', outside, true);
      document.removeEventListener('keydown', escape, true);
    };
  }, [open]);
  return (
    <div
      ref={container}
      className="transcript-marks"
      // Focus moves to the next row, or into the transcript, under the key.
      onKeyDown={dropHeldPresses}
    >
      <button
        type="button"
        className="text-button"
        ref={trigger}
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen(!open)}
      >
        <Bookmark size={14} aria-hidden="true" /> Marks ({marked.length})
      </button>
      <section
        ref={list}
        hidden={!open}
        id={id}
        aria-label="Marked lines"
        className="transcript-marks-list"
      >
        <p className="small muted">Marks are kept if this meeting is saved.</p>
        {!marked.length && (
          <p className="small">Use the bookmark beside a line to mark it.</p>
        )}
        {marked.map((line) => (
          <div
            className="transcript-mark-row"
            data-mark-id={line.id}
            key={line.id}
          >
            <button
              type="button"
              className="text-button"
              onClick={() => {
                setOpen(false);
                jump(line.id);
              }}
            >
              <time>{clockTime(line.atMs)}</time>
              <span>{line.text}</span>
            </button>
            <button
              type="button"
              className="icon-button"
              aria-label={'Remove mark at ' + clockTime(line.atMs)}
              onClick={(event) => {
                // The next row's button comes under the pointer.
                dropSecondPress(event.nativeEvent);
                toggle(line.id);
              }}
            >
              <X size={16} aria-hidden="true" />
            </button>
          </div>
        ))}
      </section>
    </div>
  );
}
