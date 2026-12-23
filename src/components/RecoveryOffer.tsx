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

/** After a session that was not saved (a crash, a quit mid-meeting, or a save
 * that failed): offers to keep its unsaved transcript in Meetings, or to
 * discard it. It waits until answered; several are offered one at a time.
 * Shows counts only, never the transcript. */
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
  const [newer, setNewer] = useState(false);
  const [confirmId, setConfirmId] = useState<number | null>(null);
  const confirmDiscard = offer?.offerId === confirmId;
  const heading = useRef<HTMLHeadingElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<{ offerId: number; message: string }>();
  const discardButton = useRef<HTMLButtonElement>(null);
  const cancelDiscard = useRef<HTMLButtonElement>(null);
  const withdrawn = useRef<HTMLParagraphElement>(null);

  useEffect(() => {
    let live = true;
    historyStatus()
      .then((status) => {
        if (!live) return;
        setOffer(status.recovery ?? null);
        setNewer(status.availability === 'newer');
      })
      .catch(() => {
        if (live) setOffer(null);
      });
    return () => {
      live = false;
    };
  }, [historyRevision]);
  useEffect(() => {
    setConfirmId(null);
    heading.current?.focus();
  }, [offer?.offerId]);
  useEffect(() => {
    if (confirmDiscard) cancelDiscard.current?.focus();
  }, [confirmDiscard]);

  // The answered offer is gone, so its card cannot say why.
  const unexplained = !offer && error?.message;
  useEffect(() => {
    if (unexplained) withdrawn.current?.focus();
  }, [unexplained]);

  if (!offer)
    return unexplained ? (
      <p role="alert" ref={withdrawn} tabIndex={-1}>
        {unexplained}
      </p>
    ) : null;
  const answer = (keep: boolean) => {
    setBusy(true);
    setError(undefined);
    answerRecovery(keep, offer.offerId, offer.uncertainSource)
      .then(() => {
        setOffer((current) =>
          current?.offerId === offer.offerId ? null : current,
        );
        onAnswered?.();
      })
      .catch((e) =>
        setError({
          offerId: offer.offerId,
          message: failure(
            e,
            'The transcript could not be saved. It is still here to try again.',
          ),
        }),
      )
      .finally(() => setBusy(false));
  };
  const waiting = offer.waiting ?? 0;
  const lines = `${offer.lines} ${offer.lines === 1 ? 'line' : 'lines'}`;
  return (
    <section
      className="keep-history recovery-offer"
      aria-labelledby={`${id}-title`}
    >
      <h2 ref={heading} tabIndex={-1} id={`${id}-title`}>
        Unsaved meeting found
      </h2>
      <p className="keep-history-help" id={`${id}-help`}>
        {defaultTitle(offer.startedAtMs).replace(/^Meeting, /, '')} ·{' '}
        {minutes(offer.durationMs)} · {lines}. This meeting was not saved.{' '}
        {offer.uncertainSource &&
          'This copy may contain text from a deleted meeting. '}
        {newer
          ? 'This version can’t save it. Open the newer TalkQTE to keep it.'
          : offer.continuesKept && !offer.uncertainSource
            ? 'Keeping it updates the saved meeting it continued.'
            : `Keeping it adds it to Meetings on ${thisDevice(platform)}.`}
      </p>
      <p className="keep-history-help" id={`${id}-waiting`}>
        {waiting === 1 &&
          '1 more unsaved meeting is waiting. It is offered after this one. '}
        {waiting > 1 &&
          `${waiting} more unsaved meetings are waiting. They are offered one at a time after this one. `}
        {waiting > 0 ? 'Each' : 'It'} stays on {thisDevice(platform)}, with any
        audio, until you answer.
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
              setConfirmId(null);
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
          {!newer && (
            <button
              type="button"
              className="primary-button"
              disabled={busy}
              aria-describedby={`${id}-help ${id}-waiting`}
              onClick={() => answer(true)}
            >
              Keep in Meetings
            </button>
          )}
          <button
            ref={discardButton}
            type="button"
            className="secondary-button"
            disabled={busy}
            onClick={() => setConfirmId(offer.offerId)}
          >
            Discard
          </button>
        </div>
      )}
      {error &&
        (error.offerId === offer.offerId ||
          error.offerId === offer.retryOf) && (
          <p role="alert">{error.message}</p>
        )}
    </section>
  );
}
