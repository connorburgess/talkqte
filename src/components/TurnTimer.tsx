import { useLayoutEffect, useRef, useState } from 'react';
import { Timer, X } from 'lucide-react';
import { clockTime } from '../lib/types';
import './turn-timer.css';

// Keep the offset in the notebook across view changes. Only the session
// clock drives the reading, including while cues are paused.
export function useTurnTimer(session: string | undefined, elapsedMs: number) {
  const [turn, setTurn] = useState<{ session: string; startMs: number } | null>(
    null,
  );
  const action = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (turn && turn.session !== session) setTurn(null);
  }, [session, turn]);

  if (!session) return null;
  const running = turn?.session === session;
  return (
    <span className="turn-timer">
      {running && (
        <span role="timer" aria-label="Elapsed turn time">
          Turn {clockTime(Math.max(0, elapsedMs - turn.startMs))}
        </span>
      )}
      <button
        type="button"
        ref={action}
        className="text-button"
        onClick={() => setTurn({ session, startMs: elapsedMs })}
      >
        {!running && <Timer size={15} aria-hidden="true" />}
        {running ? 'Restart turn' : 'Start turn'}
      </button>
      {running && (
        <button
          className="icon-button"
          type="button"
          aria-label="Dismiss turn timer"
          title="Dismiss turn timer"
          onClick={() => {
            setTurn(null);
            action.current?.focus({ preventScroll: true });
          }}
        >
          <X size={16} aria-hidden="true" />
        </button>
      )}
    </span>
  );
}
