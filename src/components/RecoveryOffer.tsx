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
import { dropHeldPresses, dropSecondPresses } from '../lib/secondPress';
import { useFocusAfterBusy } from '../lib/useFocusAfterBusy';

/** After a session that was not saved (a crash, a quit mid-meeting, or a save
 * that failed): offers to keep its unsaved transcript in Meetings, or to
 * discard it. It waits until answered; several are offered one at a time.
 * Shows counts only, never the transcript. */
export function RecoveryOffer({
  historyRevision = 0,
  main = true,
  onAnswered,
  onLast,
}: {
  historyRevision?: number;
  /** Not after a call: the page's one main button is about that call. */
  main?: boolean;
  onAnswered?: () => void;
  /** The last offer went with the button pressed on it. */
  onLast?: () => void;
}) {
  const platform = usePlatform();
  const id = useId();
  const [offer, setOffer] = useState<HistoryStatus['recovery'] | null>(null);
  const [confirmId, setConfirmId] = useState<number | null>(null);
  const confirmDiscard = offer?.offerId === confirmId;
  const heading = useRef<HTMLHeadingElement>(null);
  const [busy, setBusy] = useState(false);
  const rememberFocus = useFocusAfterBusy(busy);
  const [error, setError] = useState<{ offerId: number; message: string }>();
  const section = useRef<HTMLElement>(null);
  const discardButton = useRef<HTMLButtonElement>(null);
  const cancelDiscard = useRef<HTMLButtonElement>(null);
  const withdrawn = useRef<HTMLParagraphElement>(null);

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
    const focused = section.current?.contains(document.activeElement);
    rememberFocus();
    setBusy(true);
    setError(undefined);
    answerRecovery(keep, offer.offerId, offer.uncertainSource)
      .then(() => {
        setOffer((current) =>
          current?.offerId === offer.offerId ? null : current,
        );
        onAnswered?.();
        const { activeElement } = document;
        if (
          focused &&
          !offer.waiting &&
          (activeElement === document.body ||
            section.current?.contains(activeElement))
        )
          onLast?.();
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
      ref={section}
      className="keep-history recovery-offer"
      aria-labelledby={`${id}-title`}
      // The next offer, or the other answers, come under the pointer.
      onKeyDown={dropHeldPresses}
      onClickCapture={dropSecondPresses}
    >
      <h2 ref={heading} tabIndex={-1} id={`${id}-title`}>
        Unsaved meeting found
      </h2>
      <p className="keep-history-help" id={`${id}-help`}>
        {defaultTitle(offer.startedAtMs).replace(/^Meeting, /, '')} ·{' '}
        {minutes(offer.durationMs)} · {lines}. This meeting was not saved.{' '}
        {offer.uncertainSource &&
          'This copy may contain text from a deleted meeting. '}
        {offer.continuesKept && !offer.uncertainSource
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
          <button
            type="button"
            className={main ? 'primary-button' : 'secondary-button'}
            disabled={busy}
            aria-describedby={`${id}-help ${id}-waiting`}
            onClick={() => answer(true)}
          >
            Keep in Meetings
          </button>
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
