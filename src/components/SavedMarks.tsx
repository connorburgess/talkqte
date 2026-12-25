import { useId, useLayoutEffect, useRef, useState } from 'react';
import { Pause, Play, X } from 'lucide-react';
import type { KeptLine, KeptMeeting } from '../lib/meetingHistory';
import { lineSpeaker } from '../lib/speakerMerges';
import { clockTime } from '../lib/types';
import './saved-marks.css';

/** The lines the person marked, in a saved meeting. */
export function SavedMarks({
  meeting,
  busy,
  change,
  jump,
  canPlay,
  playing,
  toggleAudio,
}: {
  meeting: KeptMeeting;
  busy: boolean;
  /** Resolves to a message when the mark was left as it is. */
  change: (index: number, marked: boolean) => Promise<string | undefined>;
  jump: (index: number) => void;
  canPlay: (atMs: number) => boolean;
  /** What the player was asked to play, while it plays. */
  playing: string | null;
  toggleAudio: (turnId: string, atMs: number, active: boolean) => void;
}) {
  const id = useId();
  const section = useRef<HTMLElement>(null);
  const { revision, transcript } = meeting;
  // A mark does not raise the revision, so a read that began before a change
  // here can arrive after it and look just as new. What was changed holds.
  const [changed, setChanged] = useState({
    revision,
    marks: new Map<number, boolean>(),
  });
  const [removed, setRemoved] = useState<{
    index: number;
    line: KeptLine;
    lines: number;
  } | null>(null);
  const [refused, setRefused] = useState<{
    index: number;
    message: string;
  } | null>(null);
  const focusNext = useRef<string | null>(null);

  const changes = changed.revision === revision ? changed.marks : undefined;
  const marks = transcript.flatMap((line, index) =>
    !line.echo && (changes?.get(index) ?? line.marked) ? [{ line, index }] : [],
  );
  // The line is known by its place, so Undo ends if the transcript changes.
  const now = removed && transcript[removed.index];
  const undo =
    removed &&
    transcript.length === removed.lines &&
    now?.atMs === removed.line.atMs &&
    now.text === removed.line.text
      ? removed
      : null;

  useLayoutEffect(() => {
    const target = focusNext.current;
    if (!target) return;
    focusNext.current = null;
    section.current?.querySelector<HTMLElement>(target)?.focus();
  });

  const set = async (index: number, marked: boolean) => {
    if (busy) return;
    setRefused(null);
    const message = await change(index, marked);
    if (message) return setRefused({ index, message });
    setChanged((last) => ({
      revision,
      marks: new Map(last.revision === revision ? last.marks : []).set(
        index,
        marked,
      ),
    }));
    setRemoved(
      marked
        ? null
        : { index, line: transcript[index], lines: transcript.length },
    );
    focusNext.current = marked
      ? `[data-mark-index="${index}"] .saved-mark-line`
      : '.saved-marks-undo';
  };

  if (!marks.length && !undo && !refused) return null;
  const anyPlays = marks.some(({ line }) => canPlay(line.atMs));
  const alert = refused && (
    <p role="alert" className="saved-marks-refused">
      {refused.message}
    </p>
  );
  return (
    <section
      ref={section}
      className="history-section saved-marks"
      aria-labelledby={`${id}-heading`}
    >
      <h2 id={`${id}-heading`}>Marks ({marks.length})</h2>
      {undo && (
        <p role="status" className="history-help">
          <span id={`${id}-removed`}>
            Mark at {clockTime(undo.line.atMs)} removed.
          </span>{' '}
          <button
            type="button"
            className="text-button saved-marks-undo"
            aria-describedby={`${id}-removed`}
            aria-disabled={busy}
            onClick={() => void set(undo.index, true)}
          >
            Undo
          </button>
        </p>
      )}
      {!marks.some(({ index }) => index === refused?.index) && alert}
      {marks.length > 0 && (
        <ul>
          {marks.map(({ line, index }) => {
            const time = clockTime(line.atMs);
            const speaker = lineSpeaker(
              line,
              meeting.speakerNames,
              meeting.speakerMerges,
            );
            const turnId = `mark-${index}`;
            const active = playing === turnId;
            const PlayIcon = active ? Pause : Play;
            return (
              <li key={index} data-mark-index={index}>
                <div className="saved-mark-row">
                  {canPlay(line.atMs) ? (
                    <button
                      type="button"
                      className="icon-button"
                      aria-label={`${active ? 'Pause' : 'Play from'} ${time}`}
                      title={active ? 'Pause' : 'Play from here'}
                      onClick={() => toggleAudio(turnId, line.atMs, active)}
                    >
                      <PlayIcon size={16} aria-hidden="true" />
                    </button>
                  ) : (
                    anyPlays && <span className="saved-mark-no-play" />
                  )}
                  <button
                    type="button"
                    className="saved-mark-line"
                    onClick={() => jump(index)}
                  >
                    <time>{time}</time>
                    <span>
                      {speaker && <strong>{speaker}</strong>} {line.text}
                    </span>
                  </button>
                  <button
                    type="button"
                    className="icon-button"
                    aria-label={`Remove mark at ${time}`}
                    title="Remove mark"
                    aria-disabled={busy}
                    onClick={() => void set(index, false)}
                  >
                    <X size={16} aria-hidden="true" />
                  </button>
                </div>
                {refused?.index === index && alert}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
