import { useEffect, useId, useState, type Ref } from 'react';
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
import { dropHeldPresses, dropSecondPress } from '../lib/secondPress';
import { useFocusAfterBusy } from '../lib/useFocusAfterBusy';

/** Whether the ended session is offered to be saved. `declined` is the session
 * the person answered Not this one for. A copy that waits after a failed save
 * is always offered, also under Don't save: it stays until it is answered. */
export function offersToKeep(
  status: HistoryStatus | null,
  declined: number | null,
): status is HistoryStatus {
  return (
    status?.availability === 'on' &&
    !status.kept &&
    (!!status.copyWaits ||
      ((!!status.deletedContinuation || status.afterSessionKeep !== 'off') &&
        declined !== status.session))
  );
}

/** After a non-empty live session has ended: keeps session history status in
 * sync and offers to keep the meeting when `afterSessionKeep` is `"ask"`.
 * Once kept, the ended session header displays the saved status inline. */
export function KeepInHistory({
  snapshot,
  historyRevision = 0,
  declined,
  keepButton,
  onKept,
  onJustKept,
  onDeclined,
  onDiscard,
  onStatus,
}: {
  snapshot: Snapshot;
  historyRevision?: number;
  /** The session the person answered Not this one for. */
  declined: number | null;
  /** The button that saves, the page's main one while it is offered. */
  keepButton?: Ref<HTMLButtonElement>;
  onKept?: () => void;
  /** Called right after the user manually keeps a meeting from Ask mode. */
  onJustKept?: () => void;
  /** Not this one: the offer went with the button pressed on it. */
  onDeclined?: (session: number) => void;
  /** Discard a copy that waits: asks first, and returns to the button. */
  onDiscard: (trigger: HTMLElement) => void;
  /** `failed`: the session has ended, but its status could not be read. */
  onStatus?: (status: HistoryStatus | null, failed?: boolean) => void;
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
        onStatus?.(null, true);
      });
    return () => {
      live = false;
    };
  }, [ended, snapshot.revision, historyRevision]);

  if (!ended || !offersToKeep(status, declined)) return null;

  const act = async (
    press: MouseEvent,
    work: () => Promise<unknown>,
    fallback: string,
  ) => {
    rememberFocus();
    setBusy(true);
    setError('');
    try {
      await work();
      const next = await historyStatus();
      // The offer goes, and what is under it moves up to the pointer.
      dropSecondPress(press);
      setStatus(next);
      onStatus?.(next);
      onKept?.();
      if (next.kept) onJustKept?.();
    } catch (problem) {
      setError(failure(problem, fallback));
      // A failed save can leave a copy waiting, which the session header says.
      const next = await historyStatus().catch(() => null);
      if (next) {
        setStatus(next);
        onStatus?.(next);
      }
    } finally {
      setBusy(false);
    }
  };

  const discard = status.copyWaits && (
    <button
      type="button"
      className="secondary-button"
      disabled={busy}
      onClick={(event) => {
        dropSecondPress(event.nativeEvent);
        onDiscard(event.currentTarget);
      }}
    >
      Discard…
    </button>
  );

  if (status.deletedContinuation) {
    return (
      <section
        className="keep-history"
        aria-labelledby={id + '-title'}
        onKeyDown={dropHeldPresses}
      >
        <h2 id={id + '-title'}>The earlier meeting was deleted</h2>
        <p className="keep-history-help">
          {snapshot.transcript.length > 0
            ? 'You can keep just the new transcript as a separate meeting. Notes, audio and earlier lines are left out.'
            : 'There are no new transcript lines to save. Your notes stay on screen.'}
        </p>
        {(snapshot.transcript.length > 0 || discard) && (
          <div className="keep-history-actions">
            {snapshot.transcript.length > 0 && (
              <button
                ref={keepButton}
                type="button"
                className="primary-button"
                disabled={busy}
                onClick={(event) =>
                  void act(
                    event.nativeEvent,
                    () => keepMeeting('', false, snapshot.session),
                    'The new transcript could not be saved.',
                  )
                }
              >
                {busy ? 'Saving…' : 'Keep new transcript only'}
              </button>
            )}
            {discard}
          </div>
        )}
        {error && <p role="alert">{error}</p>}
      </section>
    );
  }

  // A resumed part goes only into the saved meeting it continues, which has a
  // title already.
  const resumed = !!status.updatesSaved;
  return (
    <section
      className="keep-history"
      aria-labelledby={`${id}-title`}
      onKeyDown={dropHeldPresses}
    >
      <h2 id={`${id}-title`}>
        {resumed ? 'Keep the resumed part?' : 'Keep this meeting?'}
      </h2>
      <p className="keep-history-help" id={`${id}-help`}>
        {resumed
          ? 'Updates the saved meeting it continues.'
          : snapshot.recording?.captured
            ? `Saves the transcript, your notes and Focus lines, the cues shown, any live topics, meeting notes, and this session’s audio recording on ${thisDevice(platform)}. Note reminders are left out.`
            : `Saves the transcript, your notes and Focus lines, the cues shown, any live topics, and meeting notes on ${thisDevice(platform)}. Note reminders are left out.`}
      </p>
      {!resumed && (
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
      )}
      {!resumed && application && (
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
          ref={keepButton}
          className="primary-button"
          disabled={busy || (!resumed && !title.trim())}
          aria-describedby={`${id}-help`}
          onClick={(event) => {
            void act(
              event.nativeEvent,
              () => keepMeeting(title, includeApplication),
              'The meeting could not be saved. Nothing was written.',
            );
          }}
        >
          {resumed ? 'Update saved meeting' : 'Keep meeting'}
        </button>
        {discard || (
          <button
            className="secondary-button"
            disabled={busy}
            onClick={(event) => {
              dropSecondPress(event.nativeEvent);
              onDeclined?.(status.session);
            }}
          >
            Not this one
          </button>
        )}
      </div>
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
