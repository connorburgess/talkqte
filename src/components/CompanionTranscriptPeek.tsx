import { useLayoutEffect, useRef, useState } from 'react';
import { ArrowDown, Maximize2, Minimize2, X } from 'lucide-react';
import { clockTime, type Segment } from '../lib/types';
import { groupTranscriptTurns } from '../lib/transcriptTurns';
import {
  TRANSCRIPT_PEEK_MAX_HEIGHT,
  TRANSCRIPT_PEEK_MIN_HEIGHT,
  TRANSCRIPT_PEEK_TALL_HEIGHT,
} from '../lib/bridge';
import './companion-transcript-peek.css';

/** How close to the end still counts as following the conversation. */
const FOLLOW_SLACK_PX = 24;
const KEYBOARD_HEIGHT_STEP = 24;
const KEYBOARD_HEIGHT_LARGE_STEP = 64;

/** Read-only view of the last transcript lines inside the companion, like a
 * chat: one name above a speaker's run, a bubble per pause-separated part of
 * it, newest at the bottom. It follows new lines unless the person scrolls
 * up, never moves keyboard focus when lines arrive, and stores nothing; the
 * lines are the notebook's own (the native peek projection). Turns come from
 * the notebook's grouping, so its fixes apply here too. */
export function CompanionTranscriptPeek({
  lines,
  size,
  edge = 'top',
  height,
  transcriptionStopped,
  hasLiveCue,
  onClose,
  onShowLiveCue,
  onOpenNotebook,
  onChangeHeight,
}: {
  lines: Segment[];
  size: 'standard' | 'large';
  edge?: 'top' | 'bottom';
  height?: number;
  transcriptionStopped: boolean;
  hasLiveCue: boolean;
  onClose: () => void;
  onShowLiveCue?: () => void;
  /** Opens the notebook's Transcript and Ask panel. */
  onOpenNotebook?: () => void;
  onChangeHeight?: (height: number) => void;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const [behind, setBehind] = useState(false);
  const compactHeight = size === 'large' ? 276 : TRANSCRIPT_PEEK_MIN_HEIGHT;
  const currentHeight = height ?? compactHeight;
  const isExpanded = currentHeight > compactHeight + 12;
  const dragRef = useRef<{
    pointerId: number;
    startY: number;
    startHeight: number;
    raf: number | null;
    pending: number | null;
  } | null>(null);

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
    const atEnd =
      el.scrollHeight - el.clientHeight - el.scrollTop <= FOLLOW_SLACK_PX;
    if (following.current || atEnd) {
      el.scrollTop = el.scrollHeight;
      following.current = true;
      setBehind(false);
    } else {
      setBehind(true);
    }
  }, [signature, size, currentHeight]);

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

  const commitHeight = (raw: number) => {
    if (!onChangeHeight) return;
    const clamped = Math.min(
      TRANSCRIPT_PEEK_MAX_HEIGHT,
      Math.max(TRANSCRIPT_PEEK_MIN_HEIGHT, Math.round(raw)),
    );
    onChangeHeight(clamped);
  };

  const clearDrag = () => {
    if (dragRef.current?.raf != null) {
      cancelAnimationFrame(dragRef.current.raf);
    }
    dragRef.current = null;
  };

  const resizeHandle = onChangeHeight ? (
    <div
      role="separator"
      tabIndex={0}
      aria-orientation="horizontal"
      aria-label="Resize live transcript height"
      aria-valuemin={TRANSCRIPT_PEEK_MIN_HEIGHT}
      aria-valuemax={TRANSCRIPT_PEEK_MAX_HEIGHT}
      aria-valuenow={Math.round(currentHeight)}
      title="Drag or use arrow keys to adjust transcript height"
      className={`companion-transcript-resize${edge === 'bottom' ? ' is-top-edge' : ' is-bottom-edge'}`}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        // Preventing the default also stops the click focusing the handle,
        // and Escape on the body closes the peek. Focus it, so Escape
        // cancels the drag instead, as with the notebook's panel divider.
        event.currentTarget.focus({ preventScroll: true });
        event.currentTarget.setPointerCapture?.(event.pointerId);
        dragRef.current = {
          pointerId: event.pointerId,
          startY: event.clientY,
          startHeight: currentHeight,
          raf: null,
          pending: null,
        };
      }}
      onPointerMove={(event) => {
        const drag = dragRef.current;
        if (!drag || event.pointerId !== drag.pointerId) return;
        const delta =
          edge === 'bottom'
            ? drag.startY - event.clientY
            : event.clientY - drag.startY;
        drag.pending = drag.startHeight + delta;
        if (drag.raf == null) {
          drag.raf = requestAnimationFrame(() => {
            if (!dragRef.current) return;
            const pending = dragRef.current.pending;
            dragRef.current.raf = null;
            if (pending != null) commitHeight(pending);
          });
        }
      }}
      onPointerUp={(event) => {
        const drag = dragRef.current;
        if (!drag || event.pointerId !== drag.pointerId) return;
        const delta =
          edge === 'bottom'
            ? drag.startY - event.clientY
            : event.clientY - drag.startY;
        const target = drag.startHeight + delta;
        clearDrag();
        commitHeight(target);
      }}
      onPointerCancel={(event) => {
        const drag = dragRef.current;
        if (!drag || event.pointerId !== drag.pointerId) return;
        const start = drag.startHeight;
        clearDrag();
        commitHeight(start);
      }}
      onKeyDown={(event) => {
        if (event.key === 'Escape' && dragRef.current) {
          event.preventDefault();
          event.stopPropagation();
          const start = dragRef.current.startHeight;
          clearDrag();
          commitHeight(start);
          return;
        }
        const step = event.shiftKey
          ? KEYBOARD_HEIGHT_LARGE_STEP
          : KEYBOARD_HEIGHT_STEP;
        if (event.key === 'ArrowUp' || event.key === 'ArrowRight') {
          event.preventDefault();
          commitHeight(currentHeight + step);
        } else if (event.key === 'ArrowDown' || event.key === 'ArrowLeft') {
          event.preventDefault();
          commitHeight(currentHeight - step);
        } else if (event.key === 'Home') {
          event.preventDefault();
          commitHeight(TRANSCRIPT_PEEK_MIN_HEIGHT);
        } else if (event.key === 'End') {
          event.preventDefault();
          commitHeight(TRANSCRIPT_PEEK_MAX_HEIGHT);
        }
      }}
    >
      <span className="companion-transcript-resize-grip" aria-hidden="true" />
    </div>
  ) : null;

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
      {edge === 'bottom' && resizeHandle}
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
        {onChangeHeight && (
          <button
            type="button"
            className="companion-transcript-size"
            aria-label={
              isExpanded
                ? 'Compact transcript height'
                : 'Expand transcript height'
            }
            title={
              isExpanded
                ? 'Return to compact transcript height'
                : 'Expand transcript height'
            }
            onClick={() =>
              commitHeight(
                isExpanded ? compactHeight : TRANSCRIPT_PEEK_TALL_HEIGHT,
              )
            }
          >
            {isExpanded ? (
              <Minimize2 size={14} aria-hidden="true" />
            ) : (
              <Maximize2 size={14} aria-hidden="true" />
            )}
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
              : 'Nothing transcribed yet.'}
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
      {edge !== 'bottom' && resizeHandle}
    </section>
  );
}
