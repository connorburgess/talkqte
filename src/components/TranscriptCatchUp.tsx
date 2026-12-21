import { useId, useLayoutEffect, useRef, useState } from 'react';
import { clockTime, type Segment, type Snapshot } from '../lib/types';
import { transcriptLines, visibleTranscriptLine } from '../lib/transcriptLines';
import { speakerLabel } from '../lib/speakerMerges';
import { TranscriptMarks } from './TranscriptMarks';
import './transcript-catch-up.css';

function missedAudio({ transcription, sources }: Snapshot) {
  return Boolean(
    transcription?.droppedAudio ||
    (transcription?.lostMs ?? 0) > 0 ||
    sources?.applicationEnded ||
    sources?.microphoneUnavailable,
  );
}

function captureExcerpt(snapshot: Snapshot) {
  const { elapsedMs, transcript, liveList, speakerNames, speakerMerges } =
    snapshot;
  const topic =
    liveList?.phase !== 'off' &&
    liveList?.items.find(
      (item) =>
        item.section === 'topic' &&
        item.current &&
        !item.sourceRemoved &&
        item.text.trim(),
    );
  const lines = transcriptLines(snapshot)
    .filter(visibleTranscriptLine)
    .map(({ segment }) => segment)
    .filter(
      (line) =>
        !line.partial &&
        line.atMs >= elapsedMs - 120_000 &&
        line.atMs <= elapsedMs,
    )
    .map(({ id, atMs, speaker, speakerId, text }) => ({
      id,
      atMs,
      text,
      speaker:
        speakerId === undefined
          ? speaker
          : speakerLabel(speakerId, speakerNames, speakerMerges),
    }));
  return {
    lines,
    hadTranscript:
      transcript.length > 0 ||
      !!snapshot.sources?.echoes?.some((echo) =>
        visibleTranscriptLine({ echo }),
      ),
    missed: missedAudio(snapshot),
    topic: topic
      ? {
          text: topic.text,
          changedAtMs: topic.changedAtMs,
          sources: topic.citations.map((c) => c.id),
        }
      : null,
  };
}

type Excerpt = ReturnType<typeof captureExcerpt>;

export function TranscriptCatchUp({
  snapshot,
  searching,
  backToLive,
  ...marks
}: {
  snapshot: Snapshot;
  searching: boolean;
  backToLive: () => void;
  marked: Segment[];
  toggle: (id: string) => void;
  jump: (id: string) => void;
}) {
  const [marksOpen, setMarksOpen] = useState(false);
  const [excerpt, setExcerpt] = useState<Excerpt | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const title = useId();
  const open = !!excerpt;

  function close() {
    dialog.current?.close();
    setExcerpt(null);
    backToLive();
    trigger.current?.focus({ preventScroll: true });
  }

  useLayoutEffect(() => {
    if (!open) return;
    const node = dialog.current!;
    const panel = node.closest<HTMLElement>('[role="tabpanel"]');
    node.showModal();
    return () => {
      if (node.open) {
        node.close();
        panel?.focus({ preventScroll: true });
      }
    };
  }, [open]);

  // Keep corrections still, but never infer why an ID disappeared.
  useLayoutEffect(() => {
    if (!excerpt) return;
    const current = new Set(
      snapshot.transcript
        .filter((line) => !line.partial)
        .map((line) => line.id),
    );
    for (const echo of snapshot.sources?.echoes ?? []) {
      if (visibleTranscriptLine({ echo })) current.add(echo.id);
    }
    const lines = excerpt.lines.filter((line) => current.has(line.id));
    const hadTranscript = snapshot.transcript.length > 0 || current.size > 0;
    if (
      (excerpt.lines.length && !lines.length) ||
      (!hadTranscript && excerpt.hadTranscript)
    ) {
      close();
      return;
    }
    const topic =
      snapshot.liveList?.phase === 'off' ||
      excerpt.topic?.sources.some((id) => !current.has(id))
        ? null
        : excerpt.topic;
    const missed = excerpt.missed || missedAudio(snapshot);
    if (
      lines.length !== excerpt.lines.length ||
      hadTranscript !== excerpt.hadTranscript ||
      missed !== excerpt.missed ||
      topic !== excerpt.topic
    )
      setExcerpt({ hadTranscript, lines, missed, topic });
  }, [snapshot, excerpt]);

  return (
    <>
      <TranscriptMarks {...marks} open={marksOpen} setOpen={setMarksOpen} />
      {!searching && (
        <button
          type="button"
          className="text-button"
          aria-haspopup="dialog"
          ref={trigger}
          onClick={() => {
            setMarksOpen(false);
            setExcerpt(captureExcerpt(snapshot));
          }}
        >
          Last two minutes
        </button>
      )}
      {excerpt && (
        <dialog
          ref={dialog}
          className="export-dialog catch-up"
          aria-labelledby={title}
          onCancel={(event) => {
            event.preventDefault();
            close();
          }}
          onKeyDown={(event) => {
            if (event.key === 'Escape') event.stopPropagation();
          }}
        >
          <div className="dialog-heading">
            <h2 id={title}>Last two minutes</h2>
            <button type="button" className="text-button" onClick={close}>
              Back to live
            </button>
          </div>
          <div
            className="catch-up-content"
            tabIndex={0}
            role="region"
            aria-label="Recent transcript"
          >
            <p className="small muted">
              This view stays still while the conversation continues.
            </p>
            {excerpt.topic && (
              <p>
                <strong>Last topic</strong> <bdi>{excerpt.topic.text}</bdi>{' '}
                <span className="small muted">
                  · Updated&nbsp;{clockTime(excerpt.topic.changedAtMs)}
                </span>
              </p>
            )}
            <div role="status">
              {excerpt.missed &&
                'Some audio was missed during this session. It may be missing here.'}
            </div>
            {!excerpt.lines.length && (
              <p>No finished transcript lines in the last two minutes.</p>
            )}
            {excerpt.lines.map((line) => (
              <p key={line.id}>
                <time className="small muted">{clockTime(line.atMs)}</time>{' '}
                <strong>{line.speaker}</strong> <bdi>{line.text}</bdi>
              </p>
            ))}
          </div>
        </dialog>
      )}
    </>
  );
}
