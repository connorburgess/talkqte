import { useCallback, useEffect, useRef, useState } from 'react';
import { X } from 'lucide-react';
import type { DockPreparedNotes, DockPriorNote } from '../lib/types';
import './dock-notes-peek.css';

const MAX_FOCUS_LINES = 5;

function priorNoteProviderLabel(provider: DockPriorNote['provider']): string {
  switch (provider) {
    case 'granola':
      return 'Granola';
    case 'history':
      return 'Meetings';
    case 'file':
    default:
      return 'File';
  }
}

export function normalizeDockPreparedNotes(
  preparedNotes: DockPreparedNotes | null | undefined,
): {
  notes: string;
  focus: string[];
  priorNotes: DockPriorNote[];
  interview: boolean;
} | null {
  if (!preparedNotes) return null;
  const notes = preparedNotes.notes.trim();
  const focus = (preparedNotes.focus ?? [])
    .map((line) => line.trim())
    .filter(Boolean)
    .slice(0, MAX_FOCUS_LINES);
  const priorNotes = (preparedNotes.priorNotes ?? [])
    .map((item) => ({
      ...item,
      title: item.title.trim(),
      sourceDate: item.sourceDate.trim(),
      excerpt: item.excerpt.trim(),
    }))
    .filter((item) => item.title.length > 0 || item.excerpt.length > 0);
  if (!notes && focus.length === 0 && priorNotes.length === 0) return null;
  return {
    notes,
    focus,
    priorNotes,
    interview: preparedNotes.sessionMode === 'interview',
  };
}

export function hasDockPreparedNotes(
  preparedNotes: DockPreparedNotes | null | undefined,
): boolean {
  return normalizeDockPreparedNotes(preparedNotes) !== null;
}

/** Read-only prepared-notes peek inside the floating companion dock.
 * Viewing prepared notes is strictly local: it never triggers capture,
 * modifies Stop/Pause, or grants/widens provider processing. */
export function DockNotesPeek({
  preparedNotes,
  size,
  hasLiveCue,
  onClose,
  onShowLiveCue,
}: {
  preparedNotes: DockPreparedNotes;
  size: 'standard' | 'large';
  hasLiveCue: boolean;
  onClose: () => void;
  onShowLiveCue?: () => void;
}) {
  const normalized = normalizeDockPreparedNotes(preparedNotes);
  const scrollRef = useRef<HTMLDivElement>(null);
  const [moreBelow, setMoreBelow] = useState(false);

  const measure = useCallback(() => {
    const el = scrollRef.current;
    if (!el) {
      setMoreBelow(false);
      return;
    }
    setMoreBelow(el.scrollHeight - el.clientHeight - el.scrollTop > 2);
  }, []);

  const priorNotesSignature = (normalized?.priorNotes ?? [])
    .map(
      (item) =>
        `${item.provider}:${item.sourceId}:${item.revision}:${item.unconfirmed ? 1 : 0}`,
    )
    .join('|');

  useEffect(() => {
    measure();
    const el = scrollRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [
    measure,
    normalized?.notes,
    normalized?.focus.length,
    priorNotesSignature,
    size,
    hasLiveCue,
  ]);

  if (!normalized) return null;

  return (
    <section
      id="dock-notes-peek"
      className={`dock-notes-peek${size === 'large' ? ' is-large' : ''}${
        moreBelow ? ' has-more-below' : ''
      }`}
      aria-labelledby="dock-notes-peek-title"
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.preventDefault();
          onClose();
        }
      }}
    >
      <div className="dock-notes-peek-head">
        <div className="dock-notes-peek-heading">
          <h2 id="dock-notes-peek-title" className="dock-notes-peek-title">
            Prepared notes
          </h2>
          <div className="dock-notes-peek-meta">
            {normalized.interview && (
              <span className="dock-notes-peek-tag">Interview</span>
            )}
            <span className="dock-notes-peek-scope">Local only</span>
          </div>
        </div>
        <button
          type="button"
          className="dock-notes-peek-close"
          aria-label="Close prepared notes"
          title="Close prepared notes"
          onClick={onClose}
        >
          <X size={15} aria-hidden="true" />
        </button>
      </div>

      {hasLiveCue && (
        <button
          type="button"
          className="dock-notes-peek-cue-return"
          onClick={() => (onShowLiveCue ? onShowLiveCue() : onClose())}
        >
          Live cue waiting · Show cue
        </button>
      )}

      <div
        ref={scrollRef}
        className="dock-notes-peek-scroll"
        tabIndex={0}
        role="region"
        aria-label="Prepared notes text"
        onScroll={measure}
        onKeyDown={(event) => {
          const el = scrollRef.current;
          if (!el) return;
          if (event.key === 'End') {
            event.preventDefault();
            el.scrollTop = el.scrollHeight;
            measure();
          } else if (event.key === 'Home') {
            event.preventDefault();
            el.scrollTop = 0;
            measure();
          }
        }}
      >
        {normalized.focus.length > 0 && (
          <div className="dock-notes-peek-group">
            <p className="dock-notes-peek-label" id="dock-notes-focus-label">
              Focus
            </p>
            <ul
              className="dock-notes-peek-focus"
              aria-labelledby="dock-notes-focus-label"
            >
              {normalized.focus.map((line, index) => (
                <li key={`${index}-${line}`}>{line}</li>
              ))}
            </ul>
          </div>
        )}
        {normalized.notes && (
          <p className="dock-notes-peek-text">{normalized.notes}</p>
        )}
        {normalized.priorNotes.length > 0 && (
          <div className="dock-notes-peek-group">
            <p className="dock-notes-peek-label" id="dock-notes-prior-label">
              Prior notes
            </p>
            <ul
              className="dock-notes-peek-prior-list"
              aria-labelledby="dock-notes-prior-label"
            >
              {normalized.priorNotes.map((item) => (
                <li
                  key={`${item.provider}:${item.sourceId}`}
                  className="dock-notes-peek-prior-item"
                >
                  <p className="dock-notes-peek-prior-title">{item.title}</p>
                  <p className="dock-notes-peek-prior-meta">
                    {priorNoteProviderLabel(item.provider)} ·{' '}
                    {item.sourceDate || 'Unknown date'}
                    {item.unconfirmed && (
                      <>
                        {' '}
                        ·{' '}
                        <span className="dock-notes-peek-prior-warning">
                          Not verified
                        </span>
                      </>
                    )}
                  </p>
                  {item.excerpt && (
                    <p className="dock-notes-peek-prior-excerpt">
                      {item.excerpt}
                    </p>
                  )}
                </li>
              ))}
            </ul>
          </div>
        )}
        <details className="dock-notes-peek-details" onToggle={measure}>
          <summary>Details</summary>
          <div className="dock-notes-peek-details-body">
            <p className="dock-notes-peek-note">
              Read-only glance from local preparation. Viewing does not share
              notes with providers or grant processing.
            </p>
            {normalized.priorNotes.length > 0 && (
              <ul className="dock-notes-peek-revisions">
                {normalized.priorNotes.map((item) => (
                  <li key={`${item.provider}:${item.sourceId}:rev`}>
                    {item.title || 'Untitled note'} · rev {item.revision}
                  </li>
                ))}
              </ul>
            )}
          </div>
        </details>
      </div>
    </section>
  );
}
