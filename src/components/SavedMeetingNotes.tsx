import { useEffect, useId, useRef, useState } from 'react';
import {
  editKeptMeetingNotes,
  failure,
  openKeptMeeting,
  type KeptMeeting,
} from '../lib/meetingHistory';
import './saved-meeting-notes.css';

/** Keyed only by saved ID: metadata revisions must never discard an editor draft. */
export function SavedMeetingNotes({
  meeting,
  onUpdate,
  sourceGeneration,
  isCurrentSource,
}: {
  meeting: KeptMeeting;
  sourceGeneration: number;
  isCurrentSource: (generation: number) => boolean;
  onUpdate: (meeting: KeptMeeting, saved: boolean, generation: number) => void;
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
  const previousGeneration = useRef(sourceGeneration);
  const mounted = useRef(false);
  const editor = useRef<HTMLTextAreaElement>(null);
  const editButton = useRef<HTMLButtonElement>(null);
  const revertButton = useRef<HTMLButtonElement>(null);
  const errorBox = useRef<HTMLParagraphElement>(null);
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
    }
  }, [effective, meeting.revision, editing, reverting, busy]);
  const count = [...draft].length;
  const invalid =
    (meeting.meetingNotes === undefined &&
      meeting.meetingNotesGeneration === undefined) ||
    !draft.trim() ||
    count > 40_000 ||
    /[\p{Cc}]/u.test(draft.replace(/[\r\n\t]/g, ''));
  async function save(edit: string | null) {
    if (busy || conflict) return;
    const generation = sourceGeneration;
    const current = () => mounted.current && isCurrentSource(generation);
    setBusy(true);
    setError('');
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
    >
      <h2 id={`${id}-heading`} tabIndex={-1}>
        Meeting notes
      </h2>
      <p className="history-help">
        Local edits do not change the transcript or send anything to a provider.{' '}
        {meeting.meetingNotes === undefined
          ? 'No earlier kept summary exists for this meeting.'
          : 'The original kept notes stay available.'}
      </p>
      {editing ? (
        <>
          <label htmlFor={`${id}-editor`}>Edit saved meeting notes</label>
          <textarea
            id={`${id}-editor`}
            ref={editor}
            value={draft}
            disabled={busy}
            aria-describedby={`${id}-limit`}
            onChange={(event) => setDraft(event.target.value)}
          />
          <p id={`${id}-limit`} className="history-help">
            {count.toLocaleString()} / 40,000 characters. Tabs and line breaks
            are allowed.
          </p>
          <div className="saved-notes-actions">
            <button
              className="primary-button"
              disabled={busy || conflict || invalid || draft === effective}
              onClick={() => void save(draft)}
            >
              {busy ? 'Saving…' : 'Save edit'}
            </button>
            <button
              className="secondary-button"
              disabled={busy}
              onClick={() => {
                setEditing(false);
                setDraft(effective);
                setError('');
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
              Reviewed regeneration · {meeting.meetingNotesGeneration.provider}{' '}
              · {meeting.meetingNotesGeneration.model} · source revision{' '}
              {meeting.meetingNotesGeneration.sourceRevision}.{' '}
              {meeting.meetingNotesGeneration.personEdited
                ? 'Edited after generation; edits are not citation-validated.'
                : 'Showing the checked generated draft.'}
            </p>
          ) : (
            meeting.meetingNotesEdit !== undefined && (
              <p className="history-help">Showing your local edit.</p>
            )
          )}
          <pre className="history-text">{effective}</pre>
          <div className="saved-notes-actions">
            <button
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
      {reverting && (
        <div className="saved-notes-revert">
          <p>
            Replace your local edit with the original kept notes? This does not
            change the transcript.
          </p>
          <div className="saved-notes-actions">
            <button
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
          className="saved-notes-revert"
          role="group"
          aria-label="Reconcile changed meeting"
        >
          <p role="status">
            This meeting changed. Your draft is kept. Review the latest saved
            notes before saving.
          </p>
          <pre className="history-text">
            {effective ||
              'No kept meeting notes are available in this revision.'}
          </pre>
          <div className="saved-notes-actions">
            <button
              className="secondary-button"
              disabled={
                busy ||
                (meeting.meetingNotes === undefined &&
                  meeting.meetingNotesGeneration === undefined)
              }
              onClick={() => {
                setBaseRevision(meeting.revision);
                setError('');
              }}
            >
              Use latest revision, keep draft
            </button>
            <button
              className="secondary-button"
              disabled={busy}
              onClick={() => {
                setDraft(effective);
                setBaseRevision(meeting.revision);
                setEditing(false);
                setReverting(false);
                setError('');
                requestAnimationFrame(() => editButton.current?.focus());
              }}
            >
              Use saved notes and close editor
            </button>
          </div>
        </div>
      )}
      {error && (
        <p
          ref={errorBox}
          tabIndex={-1}
          role="alert"
          className="saved-notes-error"
        >
          {error} Your draft has not been discarded. Copy it before reopening
          the meeting.
        </p>
      )}
      {meeting.meetingNotes !== undefined &&
        (editing || meeting.meetingNotesEdit !== undefined) && (
          <details>
            <summary>Original kept notes</summary>
            <pre className="history-text">{meeting.meetingNotes}</pre>
          </details>
        )}
      <p className="history-help">
        Leaving this meeting discards unsaved typing. Saving an edit changes its
        revision and clears this meeting’s Ask conversation. Export and a later
        Prior context import use the edited text; provider sharing still
        requires its existing approval.
      </p>
    </section>
  );
}
