import { CalibratedCueMark } from './CallPrompt';

/** Compact companion card shown while a live session is running, when a
 * previously active call's camera and microphone go inactive, or when no one
 * has been heard for a long stretch. The one place the dock offers to end a
 * session. A Call ended prompt saves shortly unless the call resumes or the
 * user chooses Keep recording; a No one heard prompt withdraws on speech. */
export interface CallEndPromptOffer {
  id: number;
  /** What raised it; older native builds send no reason. */
  reason?: 'callEnded' | 'noSpeech';
  /** Minutes until it stops and saves by itself if unanswered (and still quiet for noSpeech). */
  autoSaveMinutes?: number;
}
export type CallEndPromptAnswer = 'stopAndSave' | 'keepRecording';

export function CallEndPrompt({
  prompt,
  busy,
  large = false,
  onAnswer,
}: {
  prompt: CallEndPromptOffer;
  busy: boolean;
  large?: boolean;
  onAnswer: (answer: CallEndPromptAnswer) => void;
}) {
  const quiet = prompt.reason === 'noSpeech';
  const minutes = prompt.autoSaveMinutes;
  return (
    <section
      className={`call-prompt call-end-prompt${large ? ' is-large' : ''}`}
      aria-labelledby="call-end-prompt-title"
      aria-describedby="call-end-prompt-detail"
    >
      <div className="call-prompt-head">
        <CalibratedCueMark />
        <p
          id="call-end-prompt-title"
          className="call-prompt-title"
          role="status"
        >
          {quiet ? 'No one heard for a while' : 'Call ended'}
        </p>
      </div>
      <p id="call-end-prompt-detail" className="call-prompt-detail">
        {quiet
          ? 'Nothing transcribed for 10 min.'
          : 'Camera and mic look inactive.'}
        {minutes !== undefined &&
          (quiet
            ? ` Saves itself in about ${minutes} min if no one speaks.`
            : ` Saves itself in about ${minutes} min unless resumed.`)}
      </p>
      {/* Neither button takes focus when the card appears, so a stray Enter
          answers nothing. Call resumption withdraws Call ended; speech withdraws noSpeech. */}
      <div className="call-prompt-actions">
        <button
          type="button"
          className="primary-button"
          disabled={busy}
          onClick={() => onAnswer('stopAndSave')}
        >
          Stop &amp; save
        </button>
        <button
          type="button"
          className="secondary-button"
          disabled={busy}
          onClick={() => onAnswer('keepRecording')}
        >
          Keep recording
        </button>
      </div>
    </section>
  );
}
