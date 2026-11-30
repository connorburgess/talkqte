import { useLayoutEffect, useRef, useState } from 'react';
import { ArrowDown, X } from 'lucide-react';
import { clockTime, type Segment } from '../lib/types';
import { groupTranscriptTurns } from '../lib/transcriptTurns';
import './companion-transcript-peek.css';

/** How close to the end still counts as following the conversation. */
const FOLLOW_SLACK_PX = 24;

/** Read-only view of the last transcript lines inside the companion, like a
 * chat: one name above a speaker's run, a bubble per pause-separated part of
 * it, newest at the bottom. It follows new lines unless the person scrolls
 * up, never moves keyboard focus when lines arrive, and stores nothing; the
 * lines are the notebook's own (the native peek projection). Turns come from
 * the notebook's grouping, so its fixes apply here too. */
export function CompanionTranscriptPeek({
  lines,
  size,
  transcriptionStopped,
  hasLiveCue,
  onClose,
  onShowLiveCue,
  onOpenNotebook,
}: {
  lines: Segment[];
  size: 'standard' | 'large';
  transcriptionStopped: boolean;
  hasLiveCue: boolean;
  onClose: () => void;
  onShowLiveCue?: () => void;
  /** Opens the notebook's Transcript and Ask panel. */
  onOpenNotebook?: () => void;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const [behind, setBehind] = useState(false);

  const turns = groupTranscriptTurns(
    lines.map((segment) => ({
      id: segment.id,
      atMs: segment.atMs,
      text: segment.text,
      speaker: segment.speaker,
      speakerId: segment.speakerId,
      partial: segment.partial,
    })),
  );
  // Text and the forming state of the newest line: when either changes,
  // the view follows (or offers the way back to the latest).
  const last = lines[lines.length - 1];
  const signature = `${lines.length}:${last?.id ?? ''}:${last?.text.length ?? 0}:${last?.partial ? 1 : 0}`;

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    if (following.current) {
      el.scrollTop = el.scrollHeight;
      setBehind(false);
    } else {
      setBehind(true);
    }
  }, [signature, size]);

  const onScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    const atEnd =
      el.scrollHeight - el.clientHeight - el.scrollTop <= FOLLOW_SLACK_PX;
    following.current = atEnd;
    if (atEnd) setBehind(false);
  };

  const jumpToLatest = () => {
    const el = scrollRef.current;
    if (!el) return;
    following.current = true;
    el.scrollTop = el.scrollHeight;
    setBehind(false);
  };

  return (
    <section
      id="companion-transcript-peek"
      className={`companion-transcript-peek${size === 'large' ? ' is-large' : ''}`}
      aria-labelledby="companion-transcript-peek-title"
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.preventDefault();
          onClose();
        }
      }}
    >
      <div className="companion-transcript-head">
        <h2
          id="companion-transcript-peek-title"
          className="companion-transcript-title"
        >
          Live transcript
        </h2>
        {onOpenNotebook && (
          <button
            type="button"
            className="companion-transcript-open"
            title="Open the full transcript and Ask in the notebook"
            onClick={onOpenNotebook}
          >
            Open in notebook
          </button>
        )}
        <button
          type="button"
          className="companion-transcript-close"
          aria-label="Close live transcript"
          title="Close live transcript"
          onClick={onClose}
        >
          <X size={15} aria-hidden="true" />
        </button>
      </div>

      {hasLiveCue && (
        <button
          type="button"
          className="companion-transcript-cue-return"
          onClick={onShowLiveCue}
        >
          Show the current cue
        </button>
      )}

      {/* A log the person reads at a glance; it is not read aloud line by
          line, so a screen reader is not talking over the meeting. */}
      <div
        ref={scrollRef}
        className={`companion-transcript-scroll${behind ? ' has-latest' : ''}`}
        role="log"
        aria-live="off"
        aria-label="Latest transcript lines"
        tabIndex={0}
        onScroll={onScroll}
      >
        {turns.length === 0 ? (
          <p className="companion-transcript-empty">
            {transcriptionStopped
              ? 'Transcription stopped. Nothing more will appear here.'
              : 'Nothing transcribed yet. Lines appear here as people speak.'}
          </p>
        ) : (
          turns.map((turn) => (
            <div key={turn.id} className="companion-transcript-turn">
              <p className="companion-transcript-who">
                <span>{turn.speaker.trim() || 'Speaker'}</span>
                <time>{clockTime(turn.startAtMs)}</time>
              </p>
              {turn.paragraphs.map((paragraph) => (
                <p
                  key={paragraph[0].id}
                  className="companion-transcript-bubble"
                >
                  {paragraph.map((line, index) => (
                    <span
                      key={line.id}
                      className={
                        line.partial
                          ? 'companion-transcript-forming'
                          : undefined
                      }
                      title={line.partial ? 'Still forming' : undefined}
                    >
                      {index > 0 ? ' ' : null}
                      {line.text}
                    </span>
                  ))}
                </p>
              ))}
            </div>
          ))
        )}
      </div>

      {behind && (
        <button
          type="button"
          className="companion-transcript-latest"
          onClick={jumpToLatest}
        >
          <ArrowDown size={13} aria-hidden="true" />
          Latest
        </button>
      )}
      {transcriptionStopped && turns.length > 0 && (
        <p className="companion-transcript-stopped" role="status">
          Transcription stopped.
        </p>
      )}
    </section>
  );
}
