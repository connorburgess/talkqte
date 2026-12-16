import { useId, useLayoutEffect, useRef, useState } from 'react';
import { Bookmark, X } from 'lucide-react';
import { clockTime, type Segment } from '../lib/types';
import './transcript-marks.css';

// Keep IDs across tab changes. Never keep a copy of the words or carry
// a mark into a later session, even if the same line ID is reused.
export function useTranscriptMarks(
  session: string | undefined,
  lines: Segment[],
) {
  const [marks, setMarks] = useState<{ session?: string; ids: string[] }>({
    ids: [],
  });
  const selected = new Set(
    session && session === marks.session ? marks.ids : [],
  );
  const marked = lines.filter((line) => !line.partial && selected.has(line.id));
  useLayoutEffect(() => {
    if (session !== marks.session || marked.length !== marks.ids.length) {
      setMarks({ session, ids: marked.map((line) => line.id) });
    }
  }, [session, marks, marked]);

  function toggle(id: string) {
    setMarks((previous) => {
      const ids = previous.session === session ? previous.ids : [];
      return {
        session,
        ids: ids.includes(id)
          ? ids.filter((value) => value !== id)
          : [...ids, id],
      };
    });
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
    <div ref={container} className="transcript-marks">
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
        <p className="small muted">Marks disappear when this session ends.</p>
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
              onClick={() => {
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
