import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ComponentProps,
} from 'react';
import {
  failure,
  removeSessionScreens,
  sessionScreens,
  type SessionScreens,
} from '../lib/meetingHistory';
import type { Snapshot } from '../lib/types';
import { MeetingAsk } from './MeetingAsk';
import { ScreenReadingLine } from './ScreenReadingLine';
import { SharedScreens } from './SharedScreens';

/** Ask about the running or just ended meeting, with the text from shared
 * screens it has and whether the meeting window is being read. Without
 * either, this is `MeetingAsk` and asks Rust nothing. */
export function SessionAsk({
  snapshot,
  onScreensRemoved,
  ...ask
}: Omit<
  ComponentProps<typeof MeetingAsk>,
  'snapshot' | 'savedMeeting' | 'screens' | 'removal' | 'draft'
> & {
  snapshot: Snapshot;
  /** A removal can change the saved meeting too. */
  onScreensRemoved?: () => void;
}) {
  const { session } = snapshot;
  const changes = snapshot.screens?.changes;
  const [read, setRead] = useState<{
    session: string;
    held: SessionScreens | null;
  }>();
  const [removal, setRemoval] = useState<{ withdrew: boolean }>();
  // Only the newest read is shown.
  const reads = useRef(0);
  const readScreens = useCallback(async () => {
    const mine = ++reads.current;
    const held = await sessionScreens(session).catch(() => null);
    if (mine === reads.current) setRead({ session, held });
  }, [session]);
  useEffect(() => {
    if (changes !== undefined) void readScreens();
    return () => {
      reads.current++;
    };
  }, [changes, readScreens]);

  const now =
    changes !== undefined && read?.session === session ? read : undefined;
  return (
    <>
      <MeetingAsk
        {...ask}
        snapshot={snapshot}
        screens={now ? (now.held?.screens ?? null) : undefined}
        removal={removal}
      />
      {snapshot.live &&
        snapshot.status === 'running' &&
        snapshot.screenReading && (
          <ScreenReadingLine
            key={`reading-${session}`}
            session={session}
            state={snapshot.screenReading}
            kept={snapshot.screens?.kept ?? 0}
          />
        )}
      {now?.held === null ? (
        <section
          className="history-section shared-screens"
          aria-label="Text from shared screens"
        >
          <p role="alert">Text from shared screens could not be read.</p>
          <div className="history-actions">
            <button
              type="button"
              className="secondary-button"
              onClick={() => void readScreens()}
            >
              Try again
            </button>
          </div>
        </section>
      ) : (
        now?.held && (
          <SharedScreens
            key={session}
            screens={now.held.screens}
            earlier={now.held.earlier}
            remove={async (screen) => {
              try {
                const withdrew = await removeSessionScreens(session, screen);
                setRemoval({ withdrew });
                await readScreens();
                onScreensRemoved?.();
              } catch (problem) {
                await readScreens();
                return `Not removed. ${failure(problem, 'Try again.')}`;
              }
            }}
          />
        )
      )}
    </>
  );
}
