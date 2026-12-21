import { CalibratedCueMark } from './CallPrompt';

/** The dock offers to stop only when call activity or final lines lapse. */
export interface CallEndPromptOffer {
  id: number;
  /** What raised it; older native builds send no reason. */
  reason?: 'callEnded' | 'noSpeech';
  /** Initial delay rounded up to minutes. The call-end delay is 45 seconds. */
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
  const missingLines = prompt.reason === 'noSpeech';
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
          {missingLines ? 'No final transcript lines' : 'Call ended'}
        </p>
      </div>
      <p id="call-end-prompt-detail" className="call-prompt-detail">
        {missingLines
          ? 'None in 10 min. Transcription may have stalled.'
          : 'Camera and mic look inactive.'}
        {minutes !== undefined &&
          (missingLines
            ? ` Stops and tries to save after ${minutes} min unless a final line arrives.`
            : ` Stops and tries to save after 45 sec unless activity resumes.`)}
      </p>
      {/* Neither button takes focus when the card appears, so a stray Enter
          answers nothing. Call resumption withdraws Call ended; a final line withdraws noSpeech. */}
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
