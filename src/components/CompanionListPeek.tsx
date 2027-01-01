import { useCallback, useLayoutEffect, useRef, useState } from 'react';
import { Maximize2, Minimize2, X } from 'lucide-react';
import {
  clockTime,
  type ListPeek,
  type ListPeekItem,
  type ListSection,
} from '../lib/types';
import { LIST_NEW_FOR_MS, listStatusLine } from './LiveList';
import './companion-list-peek.css';

const HEADINGS: Record<ListSection, string> = {
  action: 'Actions',
  decision: 'Decisions',
  question: 'Asked',
  topic: 'Topics',
};

/** Read-only peek at the live list inside the companion: open actions,
 * decisions and (when kept) open questions, then the last topic.
 * One line per item. The notebook holds the whole list. It never
 * opens by itself and never takes focus when items change. */
export function CompanionListPeek({
  peek,
  size,
  tall,
  hasLiveCue,
  onClose,
  onToggleTall,
  onShowLiveCue,
  onOpenNotebook,
}: {
  peek: ListPeek;
  size: 'standard' | 'large';
  tall: boolean;
  hasLiveCue: boolean;
  onClose: () => void;
  onToggleTall: () => void;
  onShowLiveCue: () => void;
  onOpenNotebook: () => void;
}) {
  const groups: { section: ListSection; items: ListPeekItem[] }[] = [];
  // The last recorded topic is pinned below the scroll, so it shows at
  // every height. Only a clipped pin needs a disclosure.
  const topic = peek.items.find((item) => item.current);
  const scroll = useRef<HTMLDivElement>(null);
  const label = useRef<HTMLSpanElement>(null);
  const detail = useRef<HTMLParagraphElement>(null);
  const [clipped, setClipped] = useState(false);
  const [expanded, setExpanded] = useState(false);

  useLayoutEffect(() => {
    setExpanded(false);
    const text = label.current;
    if (!text) {
      setClipped(false);
      return;
    }
    const measure = () => {
      const overflows = text.scrollWidth > text.clientWidth;
      setClipped(overflows);
      if (!overflows) setExpanded(false);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(text);
    return () => observer.disconnect();
  }, [topic?.id, topic?.text, size]);

  // If a resize or list update removes the focused disclosure, stay in the peek.
  const disclosureRef = useCallback((button: HTMLButtonElement | null) => {
    if (!button) return;
    return () => {
      if (document.activeElement === button)
        scroll.current?.focus({ preventScroll: true });
    };
  }, []);

  useLayoutEffect(() => {
    if (expanded) detail.current?.scrollIntoView({ block: 'start' });
  }, [expanded]);

  for (const item of peek.items) {
    if (item === topic) continue;
    const last = groups[groups.length - 1];
    if (last && last.section === item.section) last.items.push(item);
    else groups.push({ section: item.section, items: [item] });
  }
  const empty = groups.length === 0 && !topic;
  const inactive =
    peek.phase === 'stopped' || peek.phase === 'paused' || peek.phase === 'off';
  const skipped = peek.phase === 'skipped';
  const status = listStatusLine(peek.phase, peek.updatedAtMs, peek.stopReason);
  return (
    <section
      id="companion-list-peek"
      className={`companion-list-peek${size === 'large' ? ' is-large' : ''}`}
      aria-labelledby="companion-list-peek-title"
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.preventDefault();
          onClose();
        }
      }}
    >
      <div className="companion-list-head">
        <h2 id="companion-list-peek-title" className="companion-list-title">
          Live list
        </h2>
        <button
          type="button"
          className="companion-list-open"
          title="Open the notebook, where the whole list is"
          onClick={onOpenNotebook}
        >
          Open in notebook
        </button>
        <button
          type="button"
          className="companion-list-icon"
          aria-label={tall ? 'Compact live list' : 'Expand live list'}
          title={tall ? 'Return to compact height' : 'Show more of the list'}
          onClick={onToggleTall}
        >
          {tall ? (
            <Minimize2 size={14} aria-hidden="true" />
          ) : (
            <Maximize2 size={14} aria-hidden="true" />
          )}
        </button>
        <button
          type="button"
          className="companion-list-icon companion-list-close"
          aria-label="Close live list"
          title="Close live list"
          onClick={onClose}
        >
          <X size={15} aria-hidden="true" />
        </button>
      </div>

      {!skipped && peek.updatedAtMs !== undefined && (
        <p className="companion-list-updated">
          Updated {clockTime(peek.updatedAtMs)}
        </p>
      )}

      {hasLiveCue && (
        <button
          type="button"
          className="companion-list-cue-return"
          onClick={onShowLiveCue}
        >
          Show the current cue
        </button>
      )}

      <div
        ref={scroll}
        className="companion-list-scroll"
        tabIndex={0}
        role="group"
        aria-label="Live list items"
      >
        {empty ? (
          <p className="companion-list-empty">
            {inactive || skipped ? status : 'Nothing on the list yet.'}
          </p>
        ) : (
          groups.map((group) => (
            <div key={group.section} className="companion-list-group">
              <h3 className="companion-list-section">
                {HEADINGS[group.section]}
              </h3>
              <ul>
                {group.items.map((item) => {
                  const isNew =
                    peek.elapsedMs - item.changedAtMs < LIST_NEW_FOR_MS;
                  return (
                    <li key={item.id} className="companion-list-item">
                      <button
                        type="button"
                        className="companion-list-row"
                        title={item.text}
                        onClick={onOpenNotebook}
                      >
                        {isNew && (
                          <span className="live-list-new">
                            <span className="visually-hidden">New: </span>
                          </span>
                        )}
                        <span className="companion-list-text">{item.text}</span>
                        {item.section === 'action' && (
                          <span
                            className={`live-list-owner${
                              item.you ? ' is-you' : ''
                            }${item.owner ? '' : ' is-unnamed'}`}
                          >
                            {item.owner ?? 'Owner not named'}
                          </span>
                        )}
                        {item.due && (
                          <span className="live-list-due">{item.due}</span>
                        )}
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
          ))
        )}
        {/* The control already names the complete topic. Only the visual
            copy scrolls, so focus can stay on the pin. */}
        {topic && expanded && (
          <p ref={detail} className="companion-list-detail" aria-hidden="true">
            {topic.text}
          </p>
        )}
      </div>
      {topic && (
        <p className="companion-list-now">
          <span aria-hidden={clipped} className="companion-list-now-label">
            Last topic
          </span>
          <span aria-hidden={clipped} className="visually-hidden">
            :{' '}
          </span>
          <span
            aria-hidden={clipped}
            ref={label}
            className="companion-list-now-text"
            title={topic.text}
          >
            {topic.text}
          </span>
          {clipped && (
            <button
              type="button"
              ref={disclosureRef}
              className="companion-list-disclosure"
              aria-label={`Last topic: ${topic.text}`}
              aria-expanded={expanded}
              title={
                expanded
                  ? 'Collapse topic. Use arrow keys to scroll.'
                  : 'Show full topic'
              }
              onClick={() => setExpanded((value) => !value)}
              onKeyDown={(event) => {
                const area = scroll.current;
                if (
                  !expanded ||
                  !area ||
                  event.altKey ||
                  event.ctrlKey ||
                  event.metaKey
                )
                  return;
                switch (event.key) {
                  case 'Home':
                    detail.current?.scrollIntoView({ block: 'start' });
                    break;
                  case 'End':
                    area.scrollTop = area.scrollHeight;
                    break;
                  case 'ArrowDown':
                  case 'ArrowUp': {
                    if (!detail.current) return;
                    // Overlap successive views by a full line, including
                    // rounding, so a partially shown line cannot be skipped.
                    const line = parseFloat(
                      getComputedStyle(detail.current).lineHeight,
                    );
                    const step = Math.max(
                      1,
                      Math.floor(Math.min(line, area.clientHeight - line - 1)),
                    );
                    area.scrollTop += event.key === 'ArrowDown' ? step : -step;
                    break;
                  }
                  default:
                    return;
                }
                event.preventDefault();
              }}
            />
          )}
        </p>
      )}
      {/* Only the existing grouped inactive status is a live region. */}
      {!empty && (inactive || skipped) && (
        <p
          className={`companion-list-status${
            peek.phase === 'stopped' ? ' is-stopped' : ''
          }`}
          role={groups.length > 0 && inactive ? 'status' : undefined}
        >
          {status}
        </p>
      )}
    </section>
  );
}
