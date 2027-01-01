import { useEffect, useId, useRef, useState } from 'react';
import { copyBlocked } from '../lib/copyMarkdown';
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
import { NotesModelNotice } from './NotesModelNotice';
import './saved-meeting-notes.css';

const money = (value?: number | null) =>
  value == null ? 'unavailable' : `$${(value / 1_000_000).toFixed(4)}`;

/** Parent keys by ID + revision + navigation epoch. Old drafts/citations never
 * migrate into a changed source; the Rust ticket independently enforces this. */
export function SavedNotesRegeneration({
  meeting,
  onUpdate,
  onCitation,
}: {
  meeting: KeptMeeting;
  onUpdate: (meeting: KeptMeeting) => void;
  onCitation: (index: number) => void;
}) {
  const id = useId();
  const [includeNotes, setIncludeNotes] = useState(false);
  const [plan, setPlan] = useState<SavedNotesPlan>();
  const [draft, setDraft] = useState<SavedNotesDraft>();
  const [text, setText] = useState('');
  const [busy, setBusy] = useState<'review' | 'send' | 'replace' | ''>('');
  const [error, setError] = useState('');
  const [copyStatus, setCopyStatus] = useState('');
  const mounted = useRef(false);
  const epoch = useRef(0);
  const running = useRef<number | null>(null);
  const ticket = useRef<string | undefined>(undefined);
  const heading = useRef<HTMLHeadingElement>(null);
  const sendButton = useRef<HTMLButtonElement>(null);
  const keepButton = useRef<HTMLButtonElement>(null);
  const reviewButton = useRef<HTMLButtonElement>(null);
  const editor = useRef<HTMLTextAreaElement>(null);
  const errorBox = useRef<HTMLDivElement>(null);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      epoch.current++;
      if (ticket.current) void cancelSavedNotes(ticket.current).catch(() => {});
    };
  }, []);
  // Without notes there is nothing to write again or to replace.
  const first =
    meeting.meetingNotesEdit === undefined &&
    meeting.meetingNotesGeneration === undefined &&
    meeting.meetingNotes === undefined;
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
    setCopyStatus('');
    requestAnimationFrame(() => reviewButton.current?.focus());
  }
  async function copyDraft() {
    setCopyStatus('');
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
        setCopyStatus('Draft copied to clipboard.');
        return;
      }
    } catch {
      /* Fall back to selection guidance below. */
    }
    editor.current?.focus();
    editor.current?.select();
    setCopyStatus(copyBlocked('Your draft'));
  }
  async function review() {
    if (running.current !== null) return;
    const operation = ++epoch.current;
    running.current = operation;
    setError('');
    setCopyStatus('');
    setBusy('review');
    try {
      const next = await planSavedNotes(source, includeNotes);
      if (!current(operation)) {
        void cancelSavedNotes(next.ticket).catch(() => {});
        return;
      }
      ticket.current = next.ticket;
      setPlan(next);
      requestAnimationFrame(() =>
        (keepButton.current ?? sendButton.current)?.focus(),
      );
    } catch (cause) {
      if (current(operation)) {
        setError(failure(cause, 'The saved notes operation could not finish.'));
        requestAnimationFrame(() => errorBox.current?.focus());
      }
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
    setCopyStatus('');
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
        requestAnimationFrame(() => errorBox.current?.focus());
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
    setCopyStatus('');
    try {
      const updated = await replaceSavedNotes(source, draft.ticket, text);
      if (!current(operation)) return;
      ticket.current = undefined;
      onUpdate(updated);
    } catch (cause) {
      if (current(operation)) {
        setError(
          `${failure(cause, 'The saved notes operation could not finish.')} Your draft is kept here. You can retry ${first ? 'Save notes' : 'Replace'} if the saved revision is unchanged, without another provider send. Copy your draft before reopening; reopening discards it.`,
        );
        requestAnimationFrame(() => errorBox.current?.focus());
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
      onKeyDown={(event) => {
        if (event.key === 'Escape' && plan && !busy) {
          event.preventDefault();
          clear();
        }
      }}
    >
      <div className="saved-notes-regen-head">
        <div>
          <h2 id={`${id}-heading`} ref={heading} tabIndex={-1}>
            {first ? 'Generate meeting notes' : 'Regenerate meeting notes'}
          </h2>
          <p className="history-help">
            {first
              ? 'This meeting has no meeting notes yet.'
              : 'Existing notes stay until you replace them.'}
          </p>
        </div>
        {!plan && !draft && (
          <div className="saved-notes-actions">
            <button
              type="button"
              ref={reviewButton}
              className="secondary-button"
              disabled={
                !!busy ||
                meeting.transcriptCut === true ||
                !meeting.transcript.some((line) => line.text.trim())
              }
              onClick={() => void review()}
            >
              {busy === 'review'
                ? 'Preparing review…'
                : first
                  ? 'Review request'
                  : 'Review regeneration'}
            </button>
          </div>
        )}
      </div>
      {!plan && !draft && (
        <>
          <label className="history-check">
            <input
              type="checkbox"
              checked={includeNotes}
              disabled={!!busy}
              onChange={(event) => setIncludeNotes(event.target.checked)}
            />
            <span>Include my written notes</span>
          </label>
          {meeting.transcriptCut === true && (
            <p className="history-help">
              This saved transcript is known to omit earlier lines. Whole-source
              {first ? ' generation' : ' regeneration'} is unavailable.
            </p>
          )}
        </>
      )}
      {plan && (
        <div className="saved-notes-review-card">
          <h3>Review this request</h3>
          <p>
            <strong>{plan.title}</strong>
          </p>
          <p className="history-help">
            Whole available saved transcript:{' '}
            {plan.plan.transcriptLines.toLocaleString()} nonblank lines.{' '}
            {plan.transcriptCut == null
              ? 'Capture completeness is unknown for this older saved meeting.'
              : 'This is the available saved record, not a guarantee of complete meeting capture.'}
          </p>
          <p className="history-help">
            {includeNotes
              ? `${plan.plan.noteLines ?? 0} written-note lines included.`
              : 'Your written notes are excluded.'}{' '}
            Previous summaries, prior Q&amp;A, imported notes, other meetings
            and Calendar are excluded.
          </p>
          <dl className="saved-notes-review-meta">
            <div>
              <dt>Destination</dt>
              <dd>
                {plan.plan.providerName} · {plan.plan.model} (
                {plan.plan.destination})
              </dd>
            </div>
            <div>
              <dt>Request size</dt>
              <dd>{plan.plan.kilobytes} kB</dd>
            </div>
            <div>
              <dt>Estimated cost</dt>
              <dd>
                Likely {money(plan.plan.likelyMicroUsd)}; worst case{' '}
                {money(plan.plan.worstMicroUsd)}
              </dd>
            </div>
            <div>
              <dt>Run allowance</dt>
              <dd>
                {plan.usage.sentAttempts} of 2 sent attempts used (
                {money(plan.usage.reservedMicroUsd)} reserved of $1 shared
                estimate)
              </dd>
            </div>
          </dl>
          <p className="history-help">
            Reopening or clearing a draft does not reset this app run’s
            allowance. Estimates are not a billing guarantee.
          </p>
          {plan.plan.modelNotice && (
            <NotesModelNotice
              id={`${id}-retired`}
              notice={plan.plan.modelNotice}
              model={plan.plan.model}
              disabled={!!busy}
              buttonRef={keepButton}
              onKept={() => {
                // The same model at the same price: only the answer was missing.
                setPlan({
                  ...plan,
                  plan: { ...plan.plan, modelNotice: undefined },
                });
                requestAnimationFrame(() => sendButton.current?.focus());
              }}
            />
          )}
          <div className="saved-notes-actions">
            <button
              type="button"
              ref={sendButton}
              className="primary-button"
              aria-describedby={
                plan.plan.modelNotice ? `${id}-retired` : undefined
              }
              disabled={!!busy || !!plan.plan.modelNotice}
              onClick={() => void send()}
            >
              {busy === 'send' ? 'Generating…' : 'Send reviewed request'}
            </button>
            <button
              type="button"
              className="secondary-button"
              disabled={busy === 'replace'}
              onClick={clear}
            >
              {busy === 'send' ? 'Stop waiting' : 'Cancel review'}
            </button>
          </div>
          {busy === 'send' && (
            <p className="history-help" role="status">
              Waiting for checked notes. Anything already sent may be billed;
              stopping does not refund a sent attempt.
            </p>
          )}
        </div>
      )}
      {draft && (
        <>
          <p className="history-help">
            Generated with {draft.providerName} ({draft.model}). Inspect the
            checked sources before {first ? 'saving' : 'replacing'}. Your edits
            are not citation-validated.
          </p>
          {draft.draft.notice && (
            <p className="history-help saved-notes-notice">
              {draft.draft.notice}
            </p>
          )}
          <label className="saved-notes-label" htmlFor={`${id}-draft`}>
            Review and edit {first ? 'generated' : 'regenerated'} notes
          </label>
          <textarea
            id={`${id}-draft`}
            ref={editor}
            value={text}
            disabled={!!busy}
            onChange={(event) => {
              setText(event.target.value);
              if (copyStatus) setCopyStatus('');
            }}
            aria-describedby={`${id}-limit`}
          />
          <details className="saved-notes-disclosure">
            <summary>Where each generated item came from</summary>
            {draft.draft.items.map((item, index) => (
              <div key={index} className="saved-notes-citation-group">
                <p>
                  {item.text}
                  {item.shortened && ' (shortened)'}
                </p>
                {item.sources.map((line, sourceIndex) => (
                  <blockquote key={sourceIndex}>
                    <p>{line.text}</p>
                    {line.sourceIndex == null ? (
                      <span>{line.label}</span>
                    ) : (
                      <button
                        type="button"
                        className="text-button"
                        onClick={() => {
                          if (line.sourceIndex != null)
                            onCitation(line.sourceIndex);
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
          <p id={`${id}-limit`} className="history-help">
            {[...text].length.toLocaleString()} / 40,000 characters. Tabs and
            line breaks are allowed.
          </p>
          <div className="saved-notes-actions">
            <button
              type="button"
              className="primary-button"
              disabled={!!busy || invalid}
              onClick={() => void replace()}
            >
              {busy === 'replace'
                ? first
                  ? 'Saving…'
                  : 'Replacing…'
                : first
                  ? 'Save notes'
                  : 'Replace saved notes'}
            </button>
            <button
              type="button"
              className="secondary-button"
              disabled={!!busy}
              onClick={clear}
            >
              Discard {first ? 'draft' : 'regenerated draft'}
            </button>
          </div>
        </>
      )}
      {error && (
        <div
          ref={errorBox}
          tabIndex={-1}
          role="alert"
          className="saved-notes-error"
        >
          <p>{error} Nothing will be sent automatically.</p>
          {draft && (
            <div className="saved-notes-actions">
              <button
                type="button"
                className="secondary-button"
                onClick={() => void copyDraft()}
              >
                Copy draft
              </button>
            </div>
          )}
          {copyStatus && (
            <p className="history-help" role="status">
              {copyStatus}
            </p>
          )}
        </div>
      )}
    </section>
  );
}
