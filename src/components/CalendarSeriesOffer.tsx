import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { Link2 } from 'lucide-react';
import {
  acceptCalendarSeries,
  declineCalendarSeries,
  offerText,
  readCalendarSeries,
  type CalendarSeriesView,
} from '../lib/calendarSeries';
import {
  unlinkMeetingFromSeries,
  type MeetingSeries,
} from '../lib/meetingHistory';
import { dropSecondPress } from '../lib/secondPress';
import './calendar-series.css';

/** As long as lib/secondPress.ts ignores a second click in the same place. */
const SETTLE_MS = 500;

type Outcome =
  | { kind: 'linked'; series: MeetingSeries }
  | { kind: 'declined' }
  | { kind: 'removed'; name: string }
  | { kind: 'refused'; message: string };

/** One quiet row for a saved meeting that came from a repeating Google
 * Calendar event: an offer to link it with the earlier meetings of that
 * event, or, after an earlier yes, the line saying it joined. It asks once,
 * takes no focus when it appears, and is never shown during a call (Rust
 * answers with nothing then). Titles are never compared anywhere. */
export function CalendarSeriesOffer({
  meetingId,
  afterStop,
  live = false,
  refreshKey,
  seriesButton,
  onOpenSeries,
  onChanged,
}: {
  /** The saved meeting; nothing shows without one. */
  meetingId: string | undefined;
  /** The ended session, which asks for the second and third occurrence. */
  afterStop: boolean;
  /** A session is starting, running, paused or finishing. Nothing is shown
   * or asked then, also for a row that was open when the call began; Rust
   * refuses both answers too. */
  live?: boolean;
  /** Read again whenever this changes: saved history, or the series. */
  refreshKey: number | string;
  /** Whether a result offers **Since last time** itself. Meetings shows that
   * button in the meeting's header already. */
  seriesButton: boolean;
  onOpenSeries: (seriesId: string) => void;
  onChanged?: () => void;
}) {
  const id = useId();
  const [view, setView] = useState<CalendarSeriesView>({});
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const busy = useRef(false);
  const result = useRef<HTMLParagraphElement>(null);
  const open = useRef<HTMLButtonElement>(null);
  const moveFocus = useRef(false);
  // A yes puts another button under the pointer and under the keyboard
  // focus. For this long after it, a second click in the same place and any
  // key press do nothing there.
  const keysQuietUntil = useRef(0);

  useEffect(() => {
    setOutcome(null);
    setView({});
  }, [meetingId, live]);
  useEffect(() => {
    if (!meetingId || live) return;
    let current = true;
    void readCalendarSeries(meetingId, afterStop).then((next) => {
      if (current) setView(next);
    });
    return () => {
      current = false;
    };
  }, [meetingId, afterStop, live, refreshKey]);
  useLayoutEffect(() => {
    if (!moveFocus.current) return;
    moveFocus.current = false;
    (open.current ?? result.current)?.focus();
  }, [outcome]);

  const sentence = outcome
    ? outcome.kind === 'linked'
      ? `Linked as ${outcome.series.name}.`
      : outcome.kind === 'declined'
        ? 'Not linked. TalkQTE won’t ask again for this calendar event. You can still use Link meetings.'
        : outcome.kind === 'removed'
          ? `Removed from ${outcome.name}.`
          : outcome.message
    : view.joined
      ? `Added to ${view.joined.name}.`
      : '';

  // The words reach the status region one step after it exists, also when
  // the row arrives already holding them ("Added to …"), so that they are a
  // change to announce.
  const [said, setSaid] = useState('');
  useEffect(() => setSaid(sentence), [sentence]);

  if (!meetingId || live) return null;
  const { offer, joined } = view;
  if (!outcome && !offer && !joined) return null;

  const settle = (next: Outcome) => {
    keysQuietUntil.current = performance.now() + SETTLE_MS;
    moveFocus.current = true;
    setOutcome(next);
    onChanged?.();
  };
  /** One press, one command: a press while one is out does nothing. */
  const press = (
    event: React.MouseEvent,
    send: () => Promise<Outcome>,
    refused: string,
  ) => {
    if (busy.current) return;
    busy.current = true;
    if (event.detail) dropSecondPress(event.nativeEvent);
    send()
      .catch((problem): Outcome => ({
        kind: 'refused',
        message: typeof problem === 'string' && problem ? problem : refused,
      }))
      .then(settle)
      .finally(() => {
        busy.current = false;
      });
  };
  const noRepeat = (event: React.KeyboardEvent) => {
    // A held key repeats onto whatever takes the focus next.
    if (event.repeat) event.preventDefault();
  };
  const series =
    outcome?.kind === 'linked' ? outcome.series : !outcome ? joined : undefined;
  return (
    <div
      className="calendar-series-offer"
      role="group"
      aria-labelledby={`${id}-title`}
    >
      <div className="calendar-series-words">
        {!outcome && offer ? (
          <>
            <p id={`${id}-title`} className="calendar-series-title">
              Part of {offer.name}?
            </p>
            <p className="calendar-series-text">{offerText(offer)}</p>
          </>
        ) : (
          <p id={`${id}-title`} className="calendar-series-heading">
            Repeating calendar event
          </p>
        )}
        {/* Always here once the row is, so a change in it is announced. */}
        <p
          ref={result}
          role="status"
          tabIndex={-1}
          className="calendar-series-text calendar-series-result"
        >
          {said}
        </p>
      </div>
      {!outcome && offer && (
        <div className="calendar-series-actions">
          <button
            type="button"
            className="primary-button"
            onKeyDown={noRepeat}
            onClick={(event) =>
              press(
                event,
                async () => ({
                  kind: 'linked',
                  series: await acceptCalendarSeries(meetingId, offer),
                }),
                'These meetings could not be linked. Nothing was changed.',
              )
            }
          >
            {offer.seriesId ? 'Add to series' : 'Link meetings'}
          </button>
          <button
            type="button"
            className="secondary-button"
            onKeyDown={noRepeat}
            onClick={(event) =>
              press(
                event,
                async () => {
                  await declineCalendarSeries(meetingId);
                  return { kind: 'declined' };
                },
                'Your answer could not be saved. Nothing was changed.',
              )
            }
          >
            Not a series
          </button>
        </div>
      )}
      {series && (
        <div className="calendar-series-actions">
          {seriesButton && (
            <button
              ref={open}
              type="button"
              className="secondary-button"
              onKeyDown={noRepeat}
              onClick={(event) => {
                // A key press reports no click count.
                if (!event.detail && performance.now() < keysQuietUntil.current)
                  return;
                onOpenSeries(series.id);
              }}
            >
              <Link2 size={14} aria-hidden="true" />
              Since last time: {series.name}
            </button>
          )}
          {!outcome && joined && (
            <button
              type="button"
              className="secondary-button"
              onKeyDown={noRepeat}
              onClick={(event) =>
                press(
                  event,
                  async () => {
                    await unlinkMeetingFromSeries(joined.id, meetingId);
                    return { kind: 'removed', name: joined.name };
                  },
                  'This meeting could not be removed from the series. Nothing was changed.',
                )
              }
            >
              Remove from series
            </button>
          )}
        </div>
      )}
    </div>
  );
}
