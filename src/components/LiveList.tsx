import { Check } from 'lucide-react';
import {
  clockTime,
  type ListItem,
  type ListPhase,
  type ListSection,
  type LiveList as LiveListState,
} from '../lib/types';
import './live-list.css';

/** Mirrors live_list::NEW_FOR_MS: an item reads as new for two minutes. */
export const LIST_NEW_FOR_MS = 120_000;

const HEADINGS: Record<ListSection, string> = {
  decision: 'Decisions',
  action: 'Actions',
  // Questions show only as asked: no answered state is shown yet.
  question: 'Asked',
  topic: 'Topics',
};

const STATE_WORDS: Partial<Record<ListItem['state'], string>> = {
  done: 'Done',
  cancelled: 'Cancelled',
  reversed: 'Reversed',
  parked: 'Parked',
  answered: 'Answered',
};

/** What the list keeps, for its empty text: "Topics", "Actions and
 * topics" and so on, from the sections this build ships. */
export function listKeeps(sections: ListSection[]): string {
  const words = sections.map((section) =>
    section === 'question' ? 'open questions' : HEADINGS[section].toLowerCase(),
  );
  const joined =
    words.length > 1
      ? `${words.slice(0, -1).join(', ')} and ${words[words.length - 1]}`
      : (words[0] ?? 'items');
  return joined.charAt(0).toUpperCase() + joined.slice(1);
}

/** The list's one status line, shared by the notebook and the dock peek. */
export function listStatusLine(
  phase: ListPhase,
  updatedAtMs?: number,
  stopReason?: string,
): string {
  const at = updatedAtMs === undefined ? null : clockTime(updatedAtMs);
  switch (phase) {
    case 'waiting':
      return 'Waiting for the conversation';
    case 'updated':
      return at
        ? `Updated ${at} · next in about a minute`
        : 'Waiting for the conversation';
    case 'skipped':
      return at
        ? `Last update ${at} · the last minute was skipped`
        : 'Waiting for the conversation · the last minute was skipped';
    case 'paused':
      return 'List paused while cues are off';
    case 'off':
      return 'List off for this session · cues carry on';
    case 'stopped':
      return `List stopped: ${stopReason ?? 'the provider did not answer.'}`;
    case 'ended':
      return at ? `Last update ${at}` : 'Nothing was added';
  }
}

/** The quiet live list in the notebook's Focus column, under Cues. Rust
 * keeps it; this only renders. Nothing here interrupts: no item takes focus
 * or raises a prompt, and nothing is read out when it updates. */
export function LiveList({
  list,
  elapsedMs,
  onCitation,
}: {
  list: LiveListState;
  elapsedMs: number;
  onCitation: (id: string, source: HTMLButtonElement) => void;
}) {
  const ended = list.phase === 'ended';
  // Restart can restore 'updated' without a new reply. Emphasize the
  // selection in that snapshot, never claim it describes speech right now.
  const emphasize = list.phase === 'updated';
  const status = listStatusLine(list.phase, list.updatedAtMs, list.stopReason);
  const replaced = new Map<string, ListItem>();
  for (const item of list.items) {
    if (item.replaces) {
      const old = list.items.find((other) => other.id === item.replaces);
      if (old) replaced.set(item.id, old);
    }
  }
  const shownUnder = new Set([...replaced.values()].map((item) => item.id));
  const sections = list.sections.map((section) => {
    const items = list.items.filter(
      (item) => item.section === section && !shownUnder.has(item.id),
    );
    // Open items first, newest change first; retired ones after.
    items.sort(
      (a, b) =>
        Number(a.state !== 'open') - Number(b.state !== 'open') ||
        b.changedAtMs - a.changedAtMs,
    );
    return { section, items };
  });
  const hasItems = list.items.length > 0;
  return (
    <section
      className={`live-list${ended ? ' is-ended' : ''}`}
      aria-labelledby="live-list-title"
      data-phase={list.phase}
    >
      <div className="companion-heading live-list-heading">
        <h2 id="live-list-title" tabIndex={-1}>
          Live list
        </h2>
        {ended && <span className="companion-state-tag">Ended</span>}
      </div>
      <p
        className={`live-list-status${list.phase === 'stopped' ? ' is-stopped' : ''}`}
      >
        {status}
      </p>
      {/* Mounted from the start and empty while the list works, so an
          update is never read out; only a stop is said, once and politely,
          as a cue stop is in Cue processing. */}
      <p className="visually-hidden" role="status">
        {list.phase === 'stopped' ? status : ''}
      </p>
      {!hasItems ? (
        <p className="live-list-empty">
          {ended
            ? 'Nothing was added to the list in this session.'
            : `${listKeeps(list.sections)} appear here as the meeting goes.`}
        </p>
      ) : (
        sections.map(({ section, items }) =>
          items.length === 0 ? null : (
            <div key={section} className="live-list-section">
              <h3 className="live-list-section-title">
                {HEADINGS[section]}
                <span className="live-list-count">{items.length}</span>
              </h3>
              {section === 'topic' ? (
                <p className="live-list-topics">
                  {items
                    .slice()
                    .sort((a, b) => a.addedAtMs - b.addedAtMs)
                    .map((item, index) => (
                      <span
                        key={item.id}
                        className={`live-list-topic${item.current && emphasize ? ' is-current' : ''}`}
                      >
                        {index > 0 && (
                          <span className="live-list-dot" aria-hidden="true">
                            {' · '}
                          </span>
                        )}
                        {item.current && emphasize && (
                          <span
                            className="live-list-current"
                            aria-hidden="true"
                          >
                            ●{' '}
                          </span>
                        )}
                        {item.text}
                        {item.current && !ended && ' (last topic)'}
                        {!ended && (
                          <TopicSource item={item} onCitation={onCitation} />
                        )}
                      </span>
                    ))}
                </p>
              ) : (
                <ul className="live-list-items">
                  {items.map((item) => (
                    <Item
                      key={item.id}
                      item={item}
                      old={replaced.get(item.id)}
                      elapsedMs={elapsedMs}
                      ended={ended}
                      onCitation={onCitation}
                    />
                  ))}
                </ul>
              )}
            </div>
          ),
        )
      )}
    </section>
  );
}

// Keep the key tied to the cited line so an existing transcript jump cannot
// return to a different source. Only follow a replacement before activation.
function keepTopicFocus(button: HTMLButtonElement | null) {
  if (!button) return;
  return () => {
    if (document.activeElement !== button) return;
    // Reveal the fallback only if the reader hasn't scrolled away.
    const { left, top, width, height } = button.getBoundingClientRect();
    const visible =
      document.elementFromPoint(left + width / 2, top + height / 2) === button;
    const topic = button.closest('.live-list-topic');
    const list = button.closest('.live-list');
    queueMicrotask(() => {
      if (!list?.isConnected || document.activeElement !== document.body)
        return;
      const next = topic?.isConnected
        ? topic.querySelector<HTMLButtonElement>('.live-list-citation')
        : null;
      const target =
        next ?? list.querySelector<HTMLElement>('#live-list-title');
      target?.focus({ preventScroll: true });
      if (visible)
        target?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    });
  };
}

function TopicSource({
  item,
  onCitation,
}: {
  item: ListItem;
  onCitation: (id: string, source: HTMLButtonElement) => void;
}) {
  // The engine filters removed lines and supplies the preferred order.
  const source = item.citations[0];
  if (!source) return null;
  const time = clockTime(source.atMs);
  return (
    <>
      {' '}
      <button
        type="button"
        className="live-list-citation"
        aria-label={`Show source for ${item.text} at ${time}`}
        key={source.id}
        ref={keepTopicFocus}
        onClick={(event) => onCitation(source.id, event.currentTarget)}
      >
        {time}
      </button>
    </>
  );
}

function Item({
  item,
  old,
  elapsedMs,
  ended,
  onCitation,
}: {
  item: ListItem;
  old?: ListItem;
  elapsedMs: number;
  ended: boolean;
  onCitation: (id: string, source: HTMLButtonElement) => void;
}) {
  const retired = item.state !== 'open';
  const isNew =
    !ended && !retired && elapsedMs - item.changedAtMs < LIST_NEW_FOR_MS;
  const stateWord = STATE_WORDS[item.state];
  return (
    <li
      className={`live-list-item${retired ? ' is-retired' : ''}`}
      data-state={item.state}
    >
      <p className="live-list-line">
        {isNew && (
          <span className="live-list-new">
            <span className="visually-hidden">New: </span>
          </span>
        )}
        {retired && (
          <Check size={13} className="live-list-tick" aria-hidden="true" />
        )}
        <span className="live-list-text">{item.text}</span>
        {stateWord && <span className="live-list-state">{stateWord}</span>}
      </p>
      {(item.section === 'action' ||
        item.due ||
        item.citations.length > 0 ||
        item.sourceRemoved) && (
        <p className="live-list-meta">
          {item.section === 'action' && (
            <span
              className={`live-list-owner${item.you ? ' is-you' : ''}${
                item.owner ? '' : ' is-unnamed'
              }`}
            >
              {item.owner ?? 'Owner not named'}
            </span>
          )}
          {item.due && <span className="live-list-due">{item.due}</span>}
          {item.citations.slice(-2).map((citation) => (
            <button
              key={citation.id}
              type="button"
              className="live-list-citation"
              title={citation.text}
              aria-label={`Show the line at ${clockTime(citation.atMs)} in the transcript`}
              onClick={(event) => onCitation(citation.id, event.currentTarget)}
            >
              {clockTime(citation.atMs)}
            </button>
          ))}
          {item.sourceRemoved && (
            <span className="live-list-removed">A cited line was removed</span>
          )}
        </p>
      )}
      {old && (
        <p className="live-list-replaced">
          Replaces: <s>{old.text}</s>
        </p>
      )}
    </li>
  );
}
