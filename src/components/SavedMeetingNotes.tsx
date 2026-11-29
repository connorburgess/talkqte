import { useEffect, useId, useRef, useState } from 'react';
import {
  editKeptMeetingNotes,
  failure,
  type KeptMeeting,
} from '../lib/meetingHistory';
import './saved-meeting-notes.css';

/** Keyed by saved ID + revision by the parent; late work cannot update another source. */
export function SavedMeetingNotes({
  meeting,
  onSaved,
}: {
  meeting: KeptMeeting;
  onSaved: (meeting: KeptMeeting) => void;
}) {
  const id = useId();
  const effective = meeting.meetingNotesEdit ?? meeting.meetingNotes ?? '';
  const [editing, setEditing] = useState(false);
  const [reverting, setReverting] = useState(false);
  const [draft, setDraft] = useState(effective);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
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
    if (editing) editor.current?.focus();
  }, [editing]);
  useEffect(() => {
    if (reverting) revertButton.current?.focus();
  }, [reverting]);
  const count = [...draft].length;
  const invalid =
    !draft.trim() ||
    count > 40_000 ||
    /[\p{Cc}]/u.test(draft.replace(/[\r\n\t]/g, ''));
  async function save(edit: string | null) {
    if (busy) return;
    setBusy(true);
    setError('');
    try {
      const updated = await editKeptMeetingNotes(
        meeting.id,
        meeting.revision,
        edit,
      );
      if (!mounted.current) return;
      onSaved(updated);
    } catch (problem) {
      if (!mounted.current) return;
      setError(
        failure(
          problem,
          'The edit could not be saved. Reopen this meeting to check; your draft is still here.',
        ),
      );
      requestAnimationFrame(() => errorBox.current?.focus());
    } finally {
      if (mounted.current) setBusy(false);
    }
  }
  return (
    <section
      className="history-section saved-meeting-notes"
      aria-labelledby={`${id}-heading`}
    >
      <h2 id={`${id}-heading`} tabIndex={-1}>
        Meeting notes
      </h2>
      <p className="history-help">
        Local edits do not change the transcript or send anything to a provider.
        The original kept notes stay available.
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
              disabled={busy || invalid || draft === effective}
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
          {meeting.meetingNotesEdit !== undefined && (
            <p className="history-help">Showing your local edit.</p>
          )}
          <pre className="history-text">{effective}</pre>
          <div className="saved-notes-actions">
            <button
              className="secondary-button"
              ref={editButton}
              disabled={busy || reverting}
              onClick={() => setEditing(true)}
            >
              Edit meeting notes
            </button>
            {meeting.meetingNotesEdit !== undefined && (
              <button
                className="secondary-button"
                disabled={busy || reverting}
                onClick={() => setReverting(true)}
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
              disabled={busy}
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
      {(editing || meeting.meetingNotesEdit !== undefined) && (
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
