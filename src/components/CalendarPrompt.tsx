import { BookOpen } from 'lucide-react';
import { CalibratedCueMark } from './CallPrompt';
import './calendar-agenda.css';

/** Narrow pre-call prompt from opt-in local Calendar awareness. */
export interface CalendarPromptOffer {
  id: number;
  title: string;
  minutesUntilStart: number;
}

export type CalendarPromptAnswer = 'start' | 'dismiss';

function whenText(minutesUntilStart: number): string {
  if (minutesUntilStart > 0) return `starts in ${minutesUntilStart} min`;
  if (minutesUntilStart === 0) return 'starting now';
  return `started ${Math.abs(minutesUntilStart)} min ago`;
}

/** Calm floating dock card for an upcoming or just-started calendar meeting.
 * Never takes focus or starts capture on its own. */
export function CalendarPrompt({
  offer,
  busy,
  large = false,
  onAnswer,
}: {
  offer: CalendarPromptOffer;
  busy: boolean;
  large?: boolean;
  onAnswer: (answer: CalendarPromptAnswer) => void;
}) {
  return (
    <section
      className={`call-prompt calendar-prompt${large ? ' is-large' : ''}`}
      aria-labelledby="calendar-prompt-title"
    >
      <div className="call-prompt-head calendar-prompt-head">
        <CalibratedCueMark />
        <p
          id="calendar-prompt-title"
          className="call-prompt-title calendar-prompt-title"
          role="status"
        >
          {/* The title may be clamped; when it starts sits on its own line
              so it is never cut off. Read together as one sentence. */}
          <span className="calendar-prompt-name">{offer.title}</span>{' '}
          <span className="calendar-prompt-when">
            {whenText(offer.minutesUntilStart)}
          </span>
        </p>
      </div>
      <p className="call-prompt-detail">
        Prepares the notebook title locally; nothing is captured or sent.
      </p>
      <div className="call-prompt-actions">
        <button
          type="button"
          className="primary-button"
          disabled={busy}
          onClick={() => onAnswer('start')}
        >
          <BookOpen size={13} aria-hidden="true" />
          Prepare session
        </button>
        <button
          type="button"
          className="secondary-button"
          disabled={busy}
          onClick={() => onAnswer('dismiss')}
        >
          Dismiss
        </button>
      </div>
    </section>
  );
}
