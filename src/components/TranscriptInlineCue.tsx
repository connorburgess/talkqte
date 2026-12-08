import {
  cueDisplayText,
  formatCueTimestamp,
  type InlineTranscriptCue,
} from '../lib/transcriptCues';

/** Quiet inline marker placed in the transcript where a cue appeared. */
export function TranscriptInlineCue({ cue }: { cue: InlineTranscriptCue }) {
  const text = cueDisplayText(cue);
  const time = formatCueTimestamp(cue);
  const kind = cue.kind?.trim();
  const outcome = cue.outcome?.trim();

  return (
    <div
      className="transcript-inline-cue"
      role="note"
      aria-label={time ? `Cue at ${time}` : 'Cue'}
    >
      <div className="transcript-inline-cue-head">
        <span className="transcript-inline-cue-label">Cue</span>
        {kind && <span className="transcript-inline-cue-kind">{kind}</span>}
        {outcome && (
          <span className="transcript-inline-cue-kind">{outcome}</span>
        )}
        {time && <time className="transcript-inline-cue-time">{time}</time>}
      </div>
      {text && <p className="transcript-inline-cue-text">{text}</p>}
    </div>
  );
}
