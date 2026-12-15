import { useEffect, useId, useRef, useState } from 'react';
import {
  answerRecovery,
  defaultTitle,
  failure,
  historyStatus,
  minutes,
  type HistoryStatus,
} from '../lib/meetingHistory';
import './meeting-history.css';
import { thisDevice, usePlatform } from '../lib/platform';

/** At launch, after a session that did not end normally (a crash, or a quit
 * mid-meeting): offers to keep its unsaved transcript in Meetings, or to
 * discard it. Shows counts only, never the transcript. */
export function RecoveryOffer({
  historyRevision = 0,
  onAnswered,
}: {
  historyRevision?: number;
  onAnswered?: () => void;
}) {
  const platform = usePlatform();
  const id = useId();
  const [offer, setOffer] = useState<HistoryStatus['recovery'] | null>(null);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const discardButton = useRef<HTMLButtonElement>(null);
  const cancelDiscard = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let live = true;
    historyStatus()
      .then((status) => {
        if (live) setOffer(status.recovery ?? null);
      })
      .catch(() => {
        if (live) setOffer(null);
      });
    return () => {
      live = false;
    };
  }, [historyRevision]);
  useEffect(() => {
    if (confirmDiscard) cancelDiscard.current?.focus();
  }, [confirmDiscard]);

  if (!offer) return null;
  const answer = (keep: boolean) => {
    setBusy(true);
    setError('');
    answerRecovery(keep, offer.uncertainSource)
      .then(() => {
        setOffer(null);
        onAnswered?.();
      })
      .catch((e) =>
        setError(
          failure(
            e,
            'The transcript could not be saved. It is still here to try again.',
          ),
        ),
      )
      .finally(() => setBusy(false));
  };
  const lines = `${offer.lines} ${offer.lines === 1 ? 'line' : 'lines'}`;
  return (
    <section
      className="keep-history recovery-offer"
      aria-labelledby={`${id}-title`}
    >
      <h2 id={`${id}-title`}>Unsaved meeting found</h2>
      <p className="keep-history-help" id={`${id}-help`}>
        {defaultTitle(offer.startedAtMs).replace(/^Meeting, /, '')} ·{' '}
        {minutes(offer.durationMs)} · {lines}. TalkQTE closed before this
        meeting was saved.{' '}
        {offer.uncertainSource &&
          'This copy may contain text from a deleted meeting. '}
        {offer.continuesKept && !offer.uncertainSource
          ? 'Keeping it updates the saved meeting it continued.'
          : `Keeping it adds it to Meetings on ${thisDevice(platform)}.`}
      </p>
      {confirmDiscard ? (
        <div className="keep-history-actions">
          <p className="keep-history-help">Discard this transcript for good?</p>
          <button
            ref={cancelDiscard}
            type="button"
            className="secondary-button"
            disabled={busy}
            onClick={() => {
              setConfirmDiscard(false);
              requestAnimationFrame(() => discardButton.current?.focus());
            }}
          >
            Keep it for now
          </button>
          <button
            type="button"
            className="secondary-button history-danger"
            disabled={busy}
            onClick={() => answer(false)}
          >
            Discard for good
          </button>
        </div>
      ) : (
        <div className="keep-history-actions">
          <button
            type="button"
            className="primary-button"
            disabled={busy}
            aria-describedby={`${id}-help`}
            onClick={() => answer(true)}
          >
            Keep in Meetings
          </button>
          <button
            ref={discardButton}
            type="button"
            className="secondary-button"
            disabled={busy}
            onClick={() => setConfirmDiscard(true)}
          >
            Discard
          </button>
        </div>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
