import { useEffect, useId, useState } from 'react';
import {
  defaultTitle,
  failure,
  historyStatus,
  keepMeeting,
  type HistoryStatus,
} from '../lib/meetingHistory';
import type { Snapshot } from '../lib/types';
import './meeting-history.css';
import { thisDevice, usePlatform } from '../lib/platform';
import { dropHeldPresses } from '../lib/secondPress';
import { useFocusAfterBusy } from '../lib/useFocusAfterBusy';

/** After a non-empty live session has ended: keeps session history status in
 * sync and offers to keep the meeting when `afterSessionKeep` is `"ask"`.
 * Once kept, the ended session header displays the saved status inline. */
export function KeepInHistory({
  snapshot,
  historyRevision = 0,
  onKept,
  onJustKept,
  onDeclined,
  onStatus,
}: {
  snapshot: Snapshot;
  historyRevision?: number;
  onKept?: () => void;
  /** Called right after the user manually keeps a meeting from Ask mode. */
  onJustKept?: () => void;
  /** Not this one: the offer went with the button pressed on it. */
  onDeclined?: () => void;
  onStatus?: (status: HistoryStatus | null) => void;
}) {
  const platform = usePlatform();
  const id = useId();
  const ended =
    snapshot.live &&
    snapshot.status === 'ended' &&
    (snapshot.transcript.length > 0 || snapshot.notes.trim().length > 0);
  const application =
    snapshot.sources?.application &&
    snapshot.sources.application !== 'System audio'
      ? snapshot.sources.application
      : null;
  const [status, setStatus] = useState<HistoryStatus | null>(null);
  const [title, setTitle] = useState('');
  const [includeApplication, setIncludeApplication] = useState(false);
  // The session the person answered Not this one for.
  const [declined, setDeclined] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const rememberFocus = useFocusAfterBusy(busy);
  const [error, setError] = useState('');

  // Each session starts with a fresh offer and a title from its own date.
  const session = status?.session;
  useEffect(() => {
    if (session === undefined) return;
    setTitle(
      snapshot.meetingTitle || defaultTitle(Date.now() - snapshot.elapsedMs),
    );
    setIncludeApplication(false);
    setError('');
  }, [session]);

  // Whether the session was kept, and whether it changed since, follows
  // every change to the session or kept meetings.
  useEffect(() => {
    if (!ended) {
      setStatus(null);
      onStatus?.(null);
      return;
    }
    let live = true;
    historyStatus()
      .then((value) => {
        if (!live) return;
        setStatus(value);
        onStatus?.(value);
      })
      .catch(() => {
        if (!live) return;
        setStatus(null);
        onStatus?.(null);
      });
    return () => {
      live = false;
    };
  }, [ended, snapshot.revision, historyRevision]);

  if (!ended || !status || status.availability !== 'on') return null;
  const kept = status.kept;
  if (
    kept ||
    (!status.deletedContinuation && status.afterSessionKeep === 'off') ||
    declined === status.session
  )
    return null;

  const act = async (work: () => Promise<unknown>, fallback: string) => {
    rememberFocus();
    setBusy(true);
    setError('');
    try {
      await work();
      const next = await historyStatus();
      setStatus(next);
      onStatus?.(next);
      onKept?.();
      if (next.kept) onJustKept?.();
    } catch (problem) {
      setError(failure(problem, fallback));
      // A failed save can leave a copy waiting, which the session header says.
      const next = await historyStatus().catch(() => null);
      if (next) onStatus?.(next);
    } finally {
      setBusy(false);
    }
  };

  if (status.deletedContinuation) {
    return (
      <section className="keep-history" aria-labelledby={id + '-title'}>
        <h2 id={id + '-title'}>The earlier meeting was deleted</h2>
        <p className="keep-history-help">
          {snapshot.transcript.length > 0
            ? 'You can keep just the new transcript as a separate meeting. Notes, audio and earlier lines are left out.'
            : 'There are no new transcript lines to save. Your notes stay on screen.'}
        </p>
        {snapshot.transcript.length > 0 && (
          <button
            type="button"
            className="primary-button"
            disabled={busy}
            onClick={() =>
              void act(
                () => keepMeeting('', false, snapshot.session),
                'The new transcript could not be saved.',
              )
            }
          >
            {busy ? 'Saving…' : 'Keep new transcript only'}
          </button>
        )}
        {error && <p role="alert">{error}</p>}
      </section>
    );
  }

  return (
    <section
      className="keep-history"
      aria-labelledby={`${id}-title`}
      onKeyDown={dropHeldPresses}
    >
      <h2 id={`${id}-title`}>Keep this meeting?</h2>
      <p className="keep-history-help" id={`${id}-help`}>
        {snapshot.recording?.captured
          ? `Saves the transcript, your notes and Focus lines, the cues shown, any live topics, meeting notes, and this session’s audio recording on ${thisDevice(platform)}. Note reminders are left out.`
          : `Saves the transcript, your notes and Focus lines, the cues shown, any live topics, and meeting notes on ${thisDevice(platform)}. Note reminders are left out.`}
      </p>
      <label className="keep-history-field" htmlFor={`${id}-name`}>
        Title
        <input
          id={`${id}-name`}
          type="text"
          value={title}
          maxLength={200}
          disabled={busy}
          onChange={(event) => setTitle(event.target.value)}
        />
      </label>
      {application && (
        <label className="keep-history-check">
          <input
            type="checkbox"
            checked={includeApplication}
            disabled={busy}
            onChange={(event) => setIncludeApplication(event.target.checked)}
          />
          Include application name ({application})
        </label>
      )}
      <div className="keep-history-actions">
        <button
          className="primary-button"
          disabled={busy || !title.trim()}
          aria-describedby={`${id}-help`}
          onClick={() => {
            void act(
              () => keepMeeting(title, includeApplication),
              'The meeting could not be saved. Nothing was written.',
            );
          }}
        >
          Keep meeting
        </button>
        <button
          className="secondary-button"
          disabled={busy}
          onClick={() => {
            setDeclined(status.session);
            onDeclined?.();
          }}
        >
          Not this one
        </button>
      </div>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
