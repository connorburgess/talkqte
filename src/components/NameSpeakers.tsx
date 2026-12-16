import {
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { SpeakerChip } from './SpeakerChip';
import {
  mergedSpeaker,
  speakerLabel,
  type SpeakerMerges,
} from '../lib/speakerMerges';
import { speakerQuickLabels } from '../lib/speakerQuickLabels';

interface Line {
  speakerId?: number;
  partial?: boolean;
  echo?: boolean;
  atMs: number;
  text: string;
}

// Keep presentation order independent of names and changes to the excerpt.
export function NameSpeakers<T extends Line>({
  lines,
  names,
  merges,
  title,
  busy,
  rename,
  play,
}: {
  lines: readonly T[];
  names?: Record<number, string>;
  merges?: SpeakerMerges;
  title?: string | null;
  busy: boolean;
  rename: (id: number, name: string) => Promise<void>;
  play?: (line: T, label: string) => ReactNode;
}) {
  const [order, setOrder] = useState<number[] | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const listId = useId();
  const { recent, unnamed } = useMemo(() => {
    const recent = new Map<number, T[]>();
    // Live speech may arrive late. Never reorder the original snapshot.
    const chronological = lines.some(
      (line, i) => i > 0 && line.atMs < lines[i - 1].atMs,
    )
      ? [...lines].sort((a, b) => a.atMs - b.atMs)
      : lines;
    for (const line of chronological) {
      if (
        line.speakerId === undefined ||
        line.echo ||
        line.partial ||
        !line.text.trim()
      )
        continue;
      const id = mergedSpeaker(line.speakerId, merges);
      const group = recent.get(id) ?? [];
      group.push(line);
      if (group.length > 10) group.shift();
      recent.set(id, group);
    }
    const unnamed = [...recent.keys()].filter((id) => !names?.[id]);
    return { recent, unnamed };
  }, [lines, merges, names]);
  const focusedRow = useRef<number | null>(null);
  useLayoutEffect(() => {
    const id = focusedRow.current;
    if (id === null || recent.has(id)) return;
    focusedRow.current = null;
    if (!order || document.activeElement !== document.body) return;
    const next = order
      .slice(order.indexOf(id) + 1)
      .find((candidate) => recent.has(candidate));
    const button = trigger.current;
    const nextChip =
      next === undefined
        ? null
        : button?.parentElement?.querySelector<HTMLButtonElement>(
            `[data-speaker-row="${next}"] .transcript-speaker-chip:enabled`,
          );
    (nextChip ?? button)?.focus();
  }, [recent, order]);
  if (!order && !unnamed.length) return null;
  if (order) {
    const added = unnamed.filter((id) => !order.includes(id));
    if (added.length) setOrder([...order, ...added]);
  }
  if (editing !== null && !recent.has(editing)) setEditing(null);
  function close() {
    setOrder(null);
    setEditing(null);
    if (unnamed.length) trigger.current?.focus();
    else {
      const parent = trigger.current?.closest('.speaker-list')?.parentElement;
      const target =
        parent?.querySelector<HTMLElement>(
          '[role="tabpanel"],input[type="search"]',
        ) ?? parent?.querySelector<HTMLElement>('h2');
      target?.focus({ preventScroll: true });
    }
  }
  return (
    <div
      className="speaker-list"
      onKeyDown={(event) => {
        if (event.key === 'Escape' && editing === null && order) {
          event.stopPropagation();
          close();
        }
      }}
    >
      <button
        type="button"
        className="text-button"
        ref={trigger}
        aria-expanded={!!order}
        aria-controls={order ? listId : undefined}
        onClick={() => (order ? close() : setOrder(unnamed))}
      >
        Name speakers ({unnamed.length})
      </button>
      {order && (
        <div id={listId} role="region" aria-label="Name speakers">
          {!unnamed.length && (
            <p className="small" role="status">
              All speakers named.
            </p>
          )}
          {order.map((id) => {
            const group = recent.get(id);
            if (!group) return null;
            const excerpt = group.reduce((a, b) =>
              a.text.length > b.text.length ? a : b,
            );
            const label = speakerLabel(id, names, merges);
            const accessibleLabel = names?.[id]
              ? label + ' (Speaker ' + (id + 1) + ')'
              : label;
            return (
              <div
                key={id}
                className="speaker-list-row"
                data-speaker-row={id}
                onFocusCapture={() => {
                  focusedRow.current = id;
                }}
                onBlurCapture={(event) => {
                  if (event.relatedTarget) focusedRow.current = null;
                }}
              >
                <SpeakerChip
                  speakerId={id}
                  label={label}
                  accessibleLabel={accessibleLabel}
                  quickLabels={speakerQuickLabels(title, label)}
                  disabled={busy}
                  isEditing={editing === id}
                  onStartEdit={() => setEditing(id)}
                  onCancelEdit={() => setEditing(null)}
                  onRename={async (speaker, name) => {
                    await rename(speaker, name);
                    setEditing((current) =>
                      current === speaker ? null : current,
                    );
                  }}
                />
                {play?.(excerpt, accessibleLabel)}
                <span className="small muted" title={excerpt.text}>
                  {excerpt.text}
                </span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
