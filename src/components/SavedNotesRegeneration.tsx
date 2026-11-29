import { useEffect, useId, useRef, useState } from 'react';
import type { KeptMeeting } from '../lib/meetingHistory';
import { failure } from '../lib/meetingHistory';
import {
  cancelSavedNotes,
  planSavedNotes,
  replaceSavedNotes,
  writeSavedNotes,
  type SavedNotesDraft,
  type SavedNotesPlan,
} from '../lib/savedMeetingNotes';
import './saved-meeting-notes.css';

const money = (value?: number | null) =>
  value == null ? 'unavailable' : `$${(value / 1_000_000).toFixed(4)}`;

/** Parent keys by ID + revision + navigation epoch. Old drafts/citations never
 * migrate into a changed source; the Rust ticket independently enforces this. */
export function SavedNotesRegeneration({
  meeting,
  onUpdate,
  onRevealTranscript,
}: {
  meeting: KeptMeeting;
  onUpdate: (meeting: KeptMeeting) => void;
  onRevealTranscript: () => void;
}) {
  const id = useId();
  const [includeNotes, setIncludeNotes] = useState(false);
  const [plan, setPlan] = useState<SavedNotesPlan>();
  const [draft, setDraft] = useState<SavedNotesDraft>();
  const [text, setText] = useState('');
  const [busy, setBusy] = useState<'review' | 'send' | 'replace' | ''>('');
  const [error, setError] = useState('');
  const mounted = useRef(false);
  const epoch = useRef(0);
  const running = useRef<number | null>(null);
  const ticket = useRef<string | undefined>(undefined);
  const heading = useRef<HTMLHeadingElement>(null);
  const sendButton = useRef<HTMLButtonElement>(null);
  const reviewButton = useRef<HTMLButtonElement>(null);
  const editor = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      epoch.current++;
      if (ticket.current) void cancelSavedNotes(ticket.current).catch(() => {});
    };
  }, []);
  const source = { id: meeting.id, revision: meeting.revision };
  const current = (operation: number) =>
    mounted.current && epoch.current === operation;
  function clear() {
    epoch.current++;
    running.current = null;
    if (ticket.current) void cancelSavedNotes(ticket.current).catch(() => {});
    ticket.current = undefined;
    setPlan(undefined);
    setDraft(undefined);
    setText('');
    setBusy('');
    setError('');
    requestAnimationFrame(() => reviewButton.current?.focus());
  }
  async function review() {
    if (running.current !== null) return;
    const operation = ++epoch.current;
    running.current = operation;
    setError('');
    setBusy('review');
    try {
      const next = await planSavedNotes(source, includeNotes);
      if (!current(operation)) {
        void cancelSavedNotes(next.ticket).catch(() => {});
        return;
      }
      ticket.current = next.ticket;
      setPlan(next);
      requestAnimationFrame(() => sendButton.current?.focus());
    } catch (cause) {
      if (current(operation))
        setError(failure(cause, 'The saved notes operation could not finish.'));
    } finally {
      if (running.current === operation) running.current = null;
      if (current(operation)) setBusy('');
    }
  }
  async function send() {
    if (!plan || running.current !== null) return;
    const operation = ++epoch.current;
    running.current = operation;
    setBusy('send');
    setError('');
    try {
      const next = await writeSavedNotes(source, plan.ticket);
      if (!current(operation)) return;
      setDraft(next);
      setPlan(undefined);
      setText(next.draft.markdown);
      requestAnimationFrame(() => editor.current?.focus());
    } catch (cause) {
      if (current(operation)) {
        setPlan(undefined);
        setError(failure(cause, 'The saved notes operation could not finish.'));
        requestAnimationFrame(() => heading.current?.focus());
      }
    } finally {
      if (running.current === operation) running.current = null;
      if (current(operation)) setBusy('');
    }
  }
  async function replace() {
    if (!draft || running.current !== null) return;
    const operation = ++epoch.current;
    running.current = operation;
    setBusy('replace');
    setError('');
    try {
      const updated = await replaceSavedNotes(source, draft.ticket, text);
      if (!current(operation)) return;
      ticket.current = undefined;
      onUpdate(updated);
    } catch (cause) {
      if (current(operation)) {
        setError(
          `${failure(cause, 'The saved notes operation could not finish.')} Your draft is kept here. You can retry Replace if the saved revision is unchanged, without another provider send. Copy your draft before reopening; reopening discards it.`,
        );
        requestAnimationFrame(() => heading.current?.focus());
      }
    } finally {
      if (running.current === operation) running.current = null;
      if (current(operation)) setBusy('');
    }
  }
  const invalid =
    !text.trim() ||
    [...text].length > 40_000 ||
    /[\p{Cc}]/u.test(text.replace(/[\r\n\t]/g, ''));
  return (
    <section
      className="history-section saved-meeting-notes saved-notes-regeneration"
      aria-labelledby={`${id}-heading`}
    >
      <h2 id={`${id}-heading`} ref={heading} tabIndex={-1}>
        Regenerate meeting notes
      </h2>
      <p className="history-help">
        Review one saved meeting before sending. Its existing summary stays
        unchanged until you choose Replace saved notes.
      </p>
      {!plan && !draft && (
        <>
          <label>
            <input
              type="checkbox"
              checked={includeNotes}
              disabled={!!busy}
              onChange={(event) => setIncludeNotes(event.target.checked)}
            />{' '}
            Include my written notes
          </label>
          <div className="saved-notes-actions">
            <button
              ref={reviewButton}
              className="secondary-button"
              disabled={
                !!busy ||
                meeting.transcriptCut === true ||
                !meeting.transcript.some((line) => line.text.trim())
              }
              onClick={() => void review()}
            >
              {busy === 'review' ? 'Preparing review…' : 'Review regeneration'}
            </button>
          </div>
          {meeting.transcriptCut === true && (
            <p className="history-help">
              This saved transcript is known to omit earlier lines. Whole-source
              regeneration is unavailable.
            </p>
          )}
        </>
      )}
      {plan && (
        <div className="saved-notes-revert">
          <h3>Review this request</h3>
          <p>
            <strong>{plan.title}</strong> · saved revision{' '}
            {plan.source.revision}
          </p>
          <p>
            Whole available saved transcript:{' '}
            {plan.plan.transcriptLines.toLocaleString()} nonblank lines.{' '}
            {plan.transcriptCut == null
              ? 'Capture completeness is unknown for this older saved meeting.'
              : 'This is the available saved record, not a guarantee of complete meeting capture.'}
          </p>
          <p>
            {includeNotes
              ? `${plan.plan.noteLines ?? 0} written-note lines included.`
              : 'Your written notes are excluded.'}{' '}
            Previous summaries, prior Q&amp;A, imported notes, other meetings
            and Calendar are excluded.
          </p>
          <p>
            {plan.plan.providerName} · {plan.plan.model} ·{' '}
            {plan.plan.destination}
          </p>
          <p>
            Serialized request: {plan.plan.kilobytes} kB. Likely estimate{' '}
            {money(plan.plan.likelyMicroUsd)}; worst case{' '}
            {money(plan.plan.worstMicroUsd)}.
          </p>
          <p>
            {plan.usage.sentAttempts} of 2 sent attempts used;{' '}
            {money(plan.usage.reservedMicroUsd)} already reserved against the
            shared $1 estimate for this notebook/saved meeting in this app run.
            Reopening or clearing a draft does not reset it. Restart begins a
            new memory-only allowance. Estimates are not a billing guarantee.
          </p>
          <div className="saved-notes-actions">
            <button
              ref={sendButton}
              className="primary-button"
              disabled={!!busy}
              onClick={() => void send()}
            >
              {busy === 'send' ? 'Generating…' : 'Send reviewed request'}
            </button>
            <button
              className="secondary-button"
              disabled={busy === 'replace'}
              onClick={clear}
            >
              {busy === 'send' ? 'Stop waiting' : 'Cancel review'}
            </button>
          </div>
          {busy === 'send' && (
            <p role="status">
              Waiting for checked notes. Anything already sent may be billed;
              stopping does not refund a sent attempt.
            </p>
          )}
        </div>
      )}
      {draft && (
        <>
          <p className="history-help">
            Generated with {draft.providerName} · {draft.model} from saved
            revision {draft.source.revision}. Inspect the checked sources before
            replacing. Your edits are not citation-validated.
          </p>
          <label htmlFor={`${id}-draft`}>
            Review and edit regenerated notes
          </label>
          <textarea
            id={`${id}-draft`}
            ref={editor}
            value={text}
            disabled={!!busy}
            onChange={(event) => setText(event.target.value)}
            aria-describedby={`${id}-limit`}
          />
          <p id={`${id}-limit`} className="history-help">
            {[...text].length.toLocaleString()} / 40,000 characters. Tabs and
            line breaks are allowed.
          </p>
          <details>
            <summary>Where each generated item came from</summary>
            {draft.draft.items.map((item, index) => (
              <div key={index}>
                <p>{item.text}</p>
                {item.sources.map((line, sourceIndex) => (
                  <blockquote key={sourceIndex}>
                    <p>{line.text}</p>
                    {line.sourceIndex == null ? (
                      <span>{line.label}</span>
                    ) : (
                      <button
                        className="text-button"
                        onClick={() => {
                          onRevealTranscript();
                          requestAnimationFrame(() =>
                            requestAnimationFrame(() => {
                              const node = document.getElementById(
                                `saved-transcript-${meeting.id}-${meeting.revision}-saved-line-${line.sourceIndex}`,
                              );
                              node?.scrollIntoView({ block: 'center' });
                              node?.focus({ preventScroll: true });
                            }),
                          );
                        }}
                      >
                        {line.label}
                      </button>
                    )}
                  </blockquote>
                ))}
              </div>
            ))}
          </details>
          <div className="saved-notes-actions">
            <button
              className="primary-button"
              disabled={!!busy || invalid}
              onClick={() => void replace()}
            >
              {busy === 'replace' ? 'Replacing…' : 'Replace saved notes'}
            </button>
            <button
              className="secondary-button"
              disabled={!!busy}
              onClick={clear}
            >
              Discard regenerated draft
            </button>
          </div>
        </>
      )}
      {error && (
        <p role="alert" className="saved-notes-error">
          {error} Nothing will be sent automatically.
        </p>
      )}
    </section>
  );
}
