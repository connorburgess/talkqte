import { useEffect, useId, useRef, useState } from 'react';
import {
  editKeptMeetingNotes,
  failure,
  openKeptMeeting,
  type KeptMeeting,
} from '../lib/meetingHistory';
import { NotesMarkdown } from './NotesMarkdown';
import './saved-meeting-notes.css';

/** Keyed only by saved ID: metadata revisions must never discard an editor draft. */
export function SavedMeetingNotes({
  meeting,
  onUpdate,
  sourceGeneration,
  isCurrentSource,
  canCite,
  onCite,
  highlightedLine = null,
}: {
  meeting: KeptMeeting;
  /** Whether the saved transcript has a line at this time ("0:09"). */
  canCite?: (time: string) => boolean;
  /** Shows the saved transcript line at this time. */
  onCite?: (time: string) => void;
  sourceGeneration: number;
  isCurrentSource: (generation: number) => boolean;
  onUpdate: (meeting: KeptMeeting, saved: boolean, generation: number) => void;
  /** Optional 1-based saved note line highlighted from a Since last time citation. */
  highlightedLine?: number | null;
}) {
  const id = useId();
  const effective = meeting.meetingNotesEdit ?? meeting.meetingNotes ?? '';
  const [editing, setEditing] = useState(false);
  const [reverting, setReverting] = useState(false);
  const [draft, setDraft] = useState(effective);
  const [baseRevision, setBaseRevision] = useState(meeting.revision);
  const conflict = (editing || reverting) && baseRevision !== meeting.revision;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [copyStatus, setCopyStatus] = useState('');
  const previousGeneration = useRef(sourceGeneration);
  const mounted = useRef(false);
  const editor = useRef<HTMLTextAreaElement>(null);
  const editButton = useRef<HTMLButtonElement>(null);
  const revertButton = useRef<HTMLButtonElement>(null);
  const errorBox = useRef<HTMLDivElement>(null);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  useEffect(() => {
    if (previousGeneration.current === sourceGeneration) return;
    previousGeneration.current = sourceGeneration;
    // Explicit direct-open can retain this ID-keyed editor while retiring
    // its request. Release only that old UI operation; its callbacks stay stale.
    setBusy(false);
    if (busy)
      setError(
        'This meeting was reopened. The earlier save may have completed; its response will not replace your draft. Review the latest saved notes before saving again.',
      );
  }, [sourceGeneration]);
  useEffect(() => {
    if (editing) editor.current?.focus();
  }, [editing]);
  useEffect(() => {
    if (reverting) revertButton.current?.focus();
  }, [reverting]);
  useEffect(() => {
    if (!editing && !reverting && !busy) {
      setDraft(effective);
      setBaseRevision(meeting.revision);
      setCopyStatus('');
    }
  }, [effective, meeting.revision, editing, reverting, busy]);
  const count = [...draft].length;
  const invalid =
    (meeting.meetingNotes === undefined &&
      meeting.meetingNotesGeneration === undefined) ||
    !draft.trim() ||
    count > 40_000 ||
    /[\p{Cc}]/u.test(draft.replace(/[\r\n\t]/g, ''));
  async function copyDraft() {
    setCopyStatus('');
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(draft);
        setCopyStatus('Draft copied to clipboard.');
        return;
      }
    } catch {
      /* Fall back to selection guidance below. */
    }
    editor.current?.focus();
    editor.current?.select();
    setCopyStatus(
      'Could not access clipboard. Your draft is selected—press ⌘C to copy.',
    );
  }
  async function save(edit: string | null) {
    if (busy || conflict) return;
    const generation = sourceGeneration;
    const current = () => mounted.current && isCurrentSource(generation);
    setBusy(true);
    setError('');
    setCopyStatus('');
    try {
      await editKeptMeetingNotes(meeting.id, baseRevision, edit);
      if (!current()) return;
      // A metadata command may have committed after our write and returned
      // first. Refetch full content rather than attach its revision to old notes.
      const updated = await openKeptMeeting(meeting.id);
      if (!current()) return;
      setDraft(updated.meetingNotesEdit ?? updated.meetingNotes ?? '');
      setBaseRevision(updated.revision);
      setEditing(false);
      setReverting(false);
      onUpdate(updated, true, generation);
    } catch (problem) {
      if (!current()) return;
      setError(
        failure(
          problem,
          'The edit could not be saved. Reopen this meeting to check; your draft is still here.',
        ),
      );
      // Read-only reconciliation after a refused/ambiguous write. Never
      // resend automatically or advance the draft's expected revision.
      try {
        const latest = await openKeptMeeting(meeting.id);
        if (!current()) return;
        onUpdate(latest, false, generation);
      } catch {
        /* Keep the original error and draft when the source is gone/offline. */
      }
      requestAnimationFrame(() => errorBox.current?.focus());
    } finally {
      if (current()) setBusy(false);
    }
  }
  if (
    meeting.meetingNotes === undefined &&
    meeting.meetingNotesEdit === undefined &&
    !editing &&
    !reverting
  )
    return null;
  return (
    <section
      className="history-section saved-meeting-notes"
      aria-labelledby={`${id}-heading`}
      onKeyDown={(event) => {
        if (event.key !== 'Escape' || busy) return;
        if (reverting) {
          event.preventDefault();
          setReverting(false);
          setError('');
          requestAnimationFrame(() => editButton.current?.focus());
        } else if (editing && draft === effective && !conflict && !error) {
          event.preventDefault();
          setEditing(false);
          setError('');
          requestAnimationFrame(() => editButton.current?.focus());
        }
      }}
    >
      <h2 id={`${id}-heading`} tabIndex={-1}>
        Meeting notes
      </h2>
      {meeting.meetingNotes === undefined && !editing && (
        <p className="history-help">
          No earlier kept summary exists for this meeting.
        </p>
      )}
      {editing ? (
        <>
          <p className="history-help">
            Sends nothing. Unsaved typing is lost if you leave; saving clears
            this meeting’s Ask conversation.
          </p>
          <label className="saved-notes-label" htmlFor={`${id}-editor`}>
            Edit saved meeting notes
          </label>
          <textarea
            id={`${id}-editor`}
            ref={editor}
            value={draft}
            disabled={busy}
            aria-describedby={`${id}-limit`}
            onChange={(event) => {
              setDraft(event.target.value);
              if (copyStatus) setCopyStatus('');
            }}
          />
          <p id={`${id}-limit`} className="history-help">
            {count.toLocaleString()} / 40,000 characters. Tabs and line breaks
            are allowed.
          </p>
          <div className="saved-notes-actions">
            <button
              type="button"
              className="primary-button"
              disabled={busy || conflict || invalid || draft === effective}
              onClick={() => void save(draft)}
            >
              {busy ? 'Saving…' : 'Save edit'}
            </button>
            <button
              type="button"
              className="secondary-button"
              disabled={busy}
              onClick={() => {
                setEditing(false);
                setDraft(effective);
                setError('');
                setCopyStatus('');
                requestAnimationFrame(() => editButton.current?.focus());
              }}
            >
              Cancel edit
            </button>
          </div>
        </>
      ) : (
        <>
          {meeting.meetingNotesGeneration ? (
            <p className="history-help">
              Reviewed regeneration · {meeting.meetingNotesGeneration.provider}.{' '}
              {meeting.meetingNotesGeneration.personEdited
                ? 'Edited after generation; edits are not citation-validated.'
                : 'Showing the checked generated draft.'}
            </p>
          ) : (
            meeting.meetingNotesEdit !== undefined && (
              <p className="history-help">Showing your local edit.</p>
            )
          )}
          <NotesMarkdown
            markdown={effective}
            className="history-text"
            sectionTitle="Meeting notes"
            canCite={canCite}
            onCite={onCite}
            highlightedLine={highlightedLine}
          />
          <div className="saved-notes-actions">
            <button
              type="button"
              className="secondary-button"
              ref={editButton}
              disabled={busy || reverting}
              onClick={() => {
                setBaseRevision(meeting.revision);
                setDraft(effective);
                setEditing(true);
              }}
            >
              Edit meeting notes
            </button>
            {meeting.meetingNotesEdit !== undefined &&
              meeting.meetingNotes !== undefined && (
                <button
                  type="button"
                  className="secondary-button"
                  disabled={busy || reverting}
                  onClick={() => {
                    setBaseRevision(meeting.revision);
                    setReverting(true);
                  }}
                >
                  Revert edit…
                </button>
              )}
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
          <p>
            {error} Your draft has not been discarded. Copy it before reopening
            the meeting.
          </p>
          {editing && (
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
      {reverting && (
        <div
          className="saved-notes-revert"
          role="group"
          aria-labelledby={`${id}-revert-title`}
        >
          <p id={`${id}-revert-title`}>
            Replace your local edit with the original kept notes? This does not
            change the transcript and clears this meeting’s Ask conversation.
          </p>
          <div className="saved-notes-actions">
            <button
              type="button"
              className="primary-button"
              ref={revertButton}
              disabled={
                busy ||
                conflict ||
                (meeting.meetingNotes === undefined &&
                  meeting.meetingNotesGeneration === undefined)
              }
              onClick={() => void save(null)}
            >
              {busy ? 'Reverting…' : 'Revert to original'}
            </button>
            <button
              type="button"
              className="secondary-button"
              disabled={busy}
              onClick={() => {
                setReverting(false);
                setError('');
                requestAnimationFrame(() => editButton.current?.focus());
              }}
            >
              Keep edit
            </button>
          </div>
        </div>
      )}
      {conflict && (
        <div
          className="saved-notes-conflict"
          role="group"
          aria-label="Reconcile changed meeting"
        >
          <p className="saved-notes-conflict-title" role="status">
            This meeting changed. Your draft is kept. Review the latest saved
            notes before saving.
          </p>
          <div className="saved-notes-latest-preview">
            <p className="saved-notes-latest-label">Latest saved notes</p>
            {effective ? (
              <NotesMarkdown markdown={effective} className="history-text" />
            ) : (
              <p className="history-text">
                No kept meeting notes are available in this revision.
              </p>
            )}
          </div>
          <div className="saved-notes-actions">
            <button
              type="button"
              className="primary-button"
              disabled={
                busy ||
                (meeting.meetingNotes === undefined &&
                  meeting.meetingNotesGeneration === undefined)
              }
              onClick={() => {
                setBaseRevision(meeting.revision);
                setError('');
                requestAnimationFrame(() => {
                  if (editing) editor.current?.focus();
                  else if (reverting) revertButton.current?.focus();
                });
              }}
            >
              Use latest revision, keep draft
            </button>
            <button
              type="button"
              className="secondary-button"
              disabled={busy}
              onClick={() => {
                setDraft(effective);
                setBaseRevision(meeting.revision);
                setEditing(false);
                setReverting(false);
                setError('');
                setCopyStatus('');
                requestAnimationFrame(() => editButton.current?.focus());
              }}
            >
              Use saved notes and close editor
            </button>
          </div>
        </div>
      )}
      {meeting.meetingNotes !== undefined &&
        (editing || meeting.meetingNotesEdit !== undefined) && (
          <details className="saved-notes-disclosure">
            <summary>Original kept notes</summary>
            <NotesMarkdown
              markdown={meeting.meetingNotes}
              className="history-text"
            />
          </details>
        )}
      {!editing && meeting.meetingNotesGeneration && (
        <details className="saved-notes-disclosure">
          <summary>Note details</summary>
          <dl className="saved-notes-review-meta">
            <div>
              <dt>Provider</dt>
              <dd>{meeting.meetingNotesGeneration.provider}</dd>
            </div>
            <div>
              <dt>Model</dt>
              <dd>{meeting.meetingNotesGeneration.model}</dd>
            </div>
            <div>
              <dt>Source revision</dt>
              <dd>{meeting.meetingNotesGeneration.sourceRevision}</dd>
            </div>
          </dl>
        </details>
      )}
    </section>
  );
}
