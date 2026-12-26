import {
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react';
import {
  lastRemovedCommitment,
  type CommitmentId,
} from '../lib/meetingHistory';
import { SETTLE_MS } from '../lib/secondPress';

/** What the page keeps of a commitment it removed. Rust holds the record. */
export interface Removed {
  id: CommitmentId;
  owner?: string;
  /** Its line in the notes, if it was confirmed from them. */
  noteLine?: number;
  /** The button that removed it. */
  from: Element | null;
}

/** The last removal made in this part of the page, until another removal
 * anywhere replaces it or the part is left. */
export function useRemoved() {
  const [removed, setRemoved] = useState<Removed | null>(null);
  const last = useSyncExternalStore(
    lastRemovedCommitment.subscribe,
    lastRemovedCommitment.get,
  );
  return [
    removed && removed.id.actionId === last?.actionId ? removed : null,
    setRemoved,
  ] as const;
}

/** Says what was removed, with Undo, as Marks does for a mark. Undo takes the
 * focus the removed row had, unless the person has moved on. */
export function RemovedCommitment({
  removed,
  busy,
  onUndo,
}: {
  removed: Removed;
  busy: boolean;
  onUndo: (press: Event) => void;
}) {
  const id = useId();
  const button = useRef<HTMLButtonElement>(null);
  const quietUntil = useRef(0);
  useEffect(() => {
    quietUntil.current = performance.now() + SETTLE_MS;
    const now = document.activeElement;
    if (now && now !== document.body && now !== removed.from) return;
    button.current?.focus();
    // WebKit can leave what takes the focus just out of view.
    button.current?.scrollIntoView({ block: 'nearest' });
  }, [removed]);
  return (
    <p role="status" className="history-help">
      <span id={id}>
        {removed.owner
          ? `Commitment for ${removed.owner} removed.`
          : 'Commitment removed.'}
      </span>{' '}
      <button
        ref={button}
        type="button"
        className="text-button commitment-undo"
        aria-describedby={id}
        // Not `disabled`: Undo keeps the focus while its write is out.
        aria-disabled={busy}
        onClick={(event) => {
          // A key pressed this soon was meant for Remove.
          const meant =
            event.detail > 0 || performance.now() >= quietUntil.current;
          if (meant && !busy) onUndo(event.nativeEvent);
        }}
      >
        Undo
      </button>
    </p>
  );
}
