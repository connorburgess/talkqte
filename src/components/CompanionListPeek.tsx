import { Maximize2, Minimize2, X } from 'lucide-react';
import {
  clockTime,
  type ListPeek,
  type ListPeekItem,
  type ListSection,
} from '../lib/types';
import { LIST_NEW_FOR_MS, listKeeps, listStatusLine } from './LiveList';
import './companion-list-peek.css';

const HEADINGS: Record<ListSection, string> = {
  action: 'Actions',
  decision: 'Decisions',
  question: 'Asked',
  topic: 'Topics',
};

/** Read-only peek at the live list inside the companion: open actions,
 * decisions and (when kept) open questions, then the topic being talked
 * about now. One line per item; the notebook holds the whole list. It never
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
  // The topic talked about now is pinned below the scroll, so it shows at
  // every height; the scroll holds the open items.
  const topic = peek.items.find((item) => item.current);
  for (const item of peek.items) {
    if (item === topic) continue;
    const last = groups[groups.length - 1];
    if (last && last.section === item.section) last.items.push(item);
    else groups.push({ section: item.section, items: [item] });
  }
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

      {peek.updatedAtMs !== undefined && (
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
        className="companion-list-scroll"
        tabIndex={0}
        role="group"
        aria-label="Live list items"
      >
        {groups.length === 0 && !topic ? (
          <p className="companion-list-empty">
            {peek.phase === 'stopped' ||
            peek.phase === 'paused' ||
            peek.phase === 'off'
              ? status
              : `Nothing on the list yet. ${listKeeps(peek.sections)} appear here as the meeting goes.`}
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
      </div>
      {topic && (
        <p className="companion-list-now">
          <span className="companion-list-now-label">Now</span>
          <span className="visually-hidden">: topic talked about now, </span>
          <span className="companion-list-now-text" title={topic.text}>
            {topic.text}
          </span>
        </p>
      )}
      {groups.length > 0 &&
        (peek.phase === 'stopped' ||
          peek.phase === 'paused' ||
          peek.phase === 'off') && (
          <p className="companion-list-status" role="status">
            {status}
          </p>
        )}
    </section>
  );
}
