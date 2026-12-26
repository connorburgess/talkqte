import { useEffect, useId, useMemo, useRef, useState } from 'react';
import {
  confirmMeetingCommitment,
  failure,
  openKeptMeeting,
  removeMeetingCommitment,
  updateMeetingCommitment,
  type ConfirmedCommitment,
  type KeptMeeting,
} from '../lib/meetingHistory';
import {
  effectiveNotesRevision,
  extractConfirmableActionItems,
  isCommitmentFresh,
  MAX_COMMITMENT_DUE_CHARS,
  MAX_COMMITMENT_OWNER_CHARS,
  MAX_COMMITMENT_TEXT_CHARS,
  normalizeCorrection,
  primaryNoteSource,
  transcriptSources,
  type ConfirmableActionItem,
} from '../lib/commitments';
import { dropHeldPresses, dropSecondPress } from '../lib/secondPress';
import { clockTime } from '../lib/types';
import './meeting-commitments.css';

interface DraftFields {
  owner: string;
  due: string;
  text: string;
}

const EMPTY_DRAFT: DraftFields = { owner: '', due: '', text: '' };

/**
 * Per-meeting wrap-up & saved-notes commitments panel.
 * Lets the person confirm cited Action items from kept meeting notes (with
 * optional separate Owner, Due, and Wording corrections), close/reopen or
 * remove confirmed commitments, and clear stale confirmations after notes edits.
 */
export function MeetingCommitmentsPanel({
  meeting,
  onUpdated,
  onCiteTranscript,
  onJumpToNoteLine,
}: {
  meeting: KeptMeeting;
  onUpdated: (updated: KeptMeeting, announcement: string) => void;
  onCiteTranscript?: (lineIndex: number) => void;
  onJumpToNoteLine?: (lineNumber: number) => void;
}) {
  const id = useId();
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [confirmingLine, setConfirmingLine] = useState<number | null>(null);
  const [editingActionId, setEditingActionId] = useState<string | null>(null);
  const [draft, setDraft] = useState<DraftFields>(EMPTY_DRAFT);
  const ownerInputRef = useRef<HTMLInputElement>(null);
  const rowTriggerRefs = useRef(new Map<number, HTMLButtonElement>());
  const focusRowTrigger = (lineNumber: number) => {
    requestAnimationFrame(() =>
      rowTriggerRefs.current.get(lineNumber)?.focus(),
    );
  };

  const panel = useRef<HTMLElement>(null);
  /** A removed commitment takes the pressed button with it. Focus goes to
   * the row now in its place, where a key does nothing, or to the heading. */
  const focusPlace = (list: 'fresh' | 'stale', at: number) =>
    requestAnimationFrame(() => {
      if (document.activeElement !== document.body) return;
      const rows = [
        ...(panel.current?.querySelectorAll<HTMLElement>('.commitment-row') ??
          []),
      ].filter(
        (row) => row.classList.contains('is-stale') === (list === 'stale'),
      );
      (
        rows[Math.min(at, rows.length - 1)] ??
        panel.current?.querySelector('h2') ??
        // The last one of a meeting with no action items left: this section
        // is gone too.
        document.getElementById('saved-meeting-title')
      )?.focus();
    });

  const notesRevision = effectiveNotesRevision(meeting);

  const actionItems = useMemo(
    () => extractConfirmableActionItems(meeting),
    [meeting.meetingNotes, meeting.meetingNotesEdit, meeting.transcript],
  );

  const { freshByLine, staleCommitments } = useMemo(() => {
    const byLine = new Map<number, ConfirmedCommitment>();
    const stale: ConfirmedCommitment[] = [];
    for (const item of meeting.commitments ?? []) {
      if (isCommitmentFresh(meeting, item, actionItems)) {
        const note = primaryNoteSource(item.sources);
        if (note) byLine.set(note.lineNumber, item);
      } else {
        stale.push(item);
      }
    }
    return { freshByLine: byLine, staleCommitments: stale };
  }, [meeting, actionItems]);

  // Reset inline editors when switching meetings or notes revision.
  useEffect(() => {
    setConfirmingLine(null);
    setEditingActionId(null);
    setDraft(EMPTY_DRAFT);
    setError('');
  }, [meeting.id, notesRevision]);

  useEffect(() => {
    if (confirmingLine !== null || editingActionId !== null) {
      ownerInputRef.current?.focus();
    }
  }, [confirmingLine, editingActionId]);

  if (actionItems.length === 0 && staleCommitments.length === 0) {
    return null;
  }

  const busy = busyKey !== null;

  const confirmAction = async (
    action: ConfirmableActionItem,
    fields: DraftFields,
  ) => {
    setBusyKey(`confirm-${action.lineNumber}`);
    setError('');
    try {
      await confirmMeetingCommitment({
        meetingId: meeting.id,
        meetingRevision: meeting.revision,
        notesRevision,
        sources: action.sources,
        quotedText: action.quotedText,
        correction: normalizeCorrection(fields),
      });
      const updated = await openKeptMeeting(meeting.id);
      setConfirmingLine(null);
      setDraft(EMPTY_DRAFT);
      onUpdated(updated, 'Commitment confirmed.');
      focusRowTrigger(action.lineNumber);
    } catch (problem) {
      setError(failure(problem, 'That commitment could not be confirmed.'));
    } finally {
      setBusyKey(null);
    }
  };

  const saveCorrection = async (
    commitment: ConfirmedCommitment,
    lineNumber: number,
  ) => {
    setBusyKey(`edit-${commitment.actionId}`);
    setError('');
    try {
      await updateMeetingCommitment({
        id: {
          meetingId: meeting.id,
          notesRevision: commitment.notesRevision,
          actionId: commitment.actionId,
        },
        meetingRevision: meeting.revision,
        correction: normalizeCorrection(draft),
      });
      const updated = await openKeptMeeting(meeting.id);
      setEditingActionId(null);
      setDraft(EMPTY_DRAFT);
      onUpdated(updated, 'Commitment correction saved.');
      focusRowTrigger(lineNumber);
    } catch (problem) {
      setError(failure(problem, 'That commitment could not be updated.'));
    } finally {
      setBusyKey(null);
    }
  };

  const toggleStatus = async (commitment: ConfirmedCommitment) => {
    const nextStatus = commitment.status === 'open' ? 'closed' : 'open';
    setBusyKey(`status-${commitment.actionId}`);
    setError('');
    try {
      await updateMeetingCommitment({
        id: {
          meetingId: meeting.id,
          notesRevision: commitment.notesRevision,
          actionId: commitment.actionId,
        },
        meetingRevision: meeting.revision,
        status: nextStatus,
      });
      const updated = await openKeptMeeting(meeting.id);
      onUpdated(
        updated,
        nextStatus === 'closed' ? 'Commitment closed.' : 'Commitment reopened.',
      );
    } catch (problem) {
      setError(
        failure(
          problem,
          nextStatus === 'closed'
            ? 'That commitment could not be closed.'
            : 'That commitment could not be reopened.',
        ),
      );
    } finally {
      setBusyKey(null);
    }
  };

  const removeCommitment = async (
    commitment: ConfirmedCommitment,
    list: 'fresh' | 'stale',
    at: number,
  ) => {
    setBusyKey(`remove-${commitment.actionId}`);
    setError('');
    try {
      await removeMeetingCommitment(
        {
          meetingId: meeting.id,
          notesRevision: commitment.notesRevision,
          actionId: commitment.actionId,
        },
        meeting.revision,
      );
      const updated = await openKeptMeeting(meeting.id);
      if (editingActionId === commitment.actionId) {
        setEditingActionId(null);
        setDraft(EMPTY_DRAFT);
      }
      onUpdated(updated, 'Commitment removed.');
      focusPlace(list, at);
    } catch (problem) {
      setError(failure(problem, 'That commitment could not be removed.'));
    } finally {
      setBusyKey(null);
    }
  };

  return (
    <section
      ref={panel}
      className="history-section meeting-commitments"
      onKeyDown={dropHeldPresses}
      aria-labelledby={`${id}-heading`}
    >
      <div className="history-section-head">
        <h2 id={`${id}-heading`} tabIndex={-1}>
          Confirm commitments
        </h2>
      </div>
      <p className="history-help">
        Only confirmed actions appear in Commitments across meetings. Original
        note quotes stay unchanged; missing owners and dates stay blank.
      </p>

      {error && (
        <p className="commitment-error" role="alert">
          {error}
        </p>
      )}

      {actionItems.length > 0 && (
        <ul
          className="meeting-commitments-list"
          aria-label="Action items from kept notes"
        >
          {actionItems.map((action, at) => {
            const confirmed = freshByLine.get(action.lineNumber);
            const isConfirmFormOpen = confirmingLine === action.lineNumber;
            const isEditFormOpen =
              confirmed !== undefined && editingActionId === confirmed.actionId;
            const tSources = transcriptSources(
              confirmed ? confirmed.sources : action.sources,
            );

            return (
              <li
                key={`line-${action.lineNumber}`}
                tabIndex={-1}
                className={`commitment-row${confirmed?.status === 'closed' ? ' is-closed' : ''}`}
              >
                <div className="commitment-head">
                  <div className="commitment-badges">
                    {confirmed ? (
                      <span
                        className={`commitment-status ${
                          confirmed.status === 'open' ? 'is-open' : 'is-closed'
                        }`}
                      >
                        {confirmed.status === 'open' ? 'Open' : 'Closed'}
                      </span>
                    ) : (
                      <span className="commitment-status">Unconfirmed</span>
                    )}
                    {confirmed?.correction?.owner && (
                      <span className="commitment-meta-chip">
                        <span className="commitment-meta-label">Owner</span>
                        <span>{confirmed.correction.owner}</span>
                      </span>
                    )}
                    {confirmed?.correction?.due && (
                      <span className="commitment-meta-chip">
                        <span className="commitment-meta-label">Due</span>
                        <span>{confirmed.correction.due}</span>
                      </span>
                    )}
                  </div>
                  <div className="commitment-cite-group">
                    {onJumpToNoteLine ? (
                      <button
                        type="button"
                        className="commitment-cite-btn"
                        disabled={busy}
                        onClick={() => onJumpToNoteLine(action.lineNumber)}
                      >
                        Saved note · line {action.lineNumber}
                      </button>
                    ) : (
                      <span className="commitment-meta-chip">
                        Saved note · line {action.lineNumber}
                      </span>
                    )}
                    {onCiteTranscript &&
                      tSources.map((ref) => (
                        <button
                          key={`t-${ref.lineIndex}`}
                          type="button"
                          className="commitment-cite-btn"
                          disabled={busy}
                          onClick={() => onCiteTranscript(ref.lineIndex)}
                        >
                          Transcript {clockTime(ref.atMs)}
                        </button>
                      ))}
                  </div>
                </div>

                {confirmed?.correction?.text ? (
                  <>
                    <div className="commitment-correction">
                      <span className="commitment-correction-label">
                        Your correction
                      </span>
                      <p className="commitment-primary-text">
                        {confirmed.correction.text}
                      </p>
                    </div>
                    <div className="commitment-quote">
                      <span className="commitment-quote-label">
                        Quoted from notes
                      </span>
                      <p className="commitment-quote-text">
                        {confirmed.quotedText}
                      </p>
                    </div>
                  </>
                ) : (
                  <p className="commitment-primary-text">
                    {confirmed ? confirmed.quotedText : action.quotedText}
                  </p>
                )}

                {isConfirmFormOpen && !confirmed && (
                  <form
                    className="commitment-form"
                    aria-label="Optional commitment details"
                    onSubmit={(event) => {
                      event.preventDefault();
                      void confirmAction(action, draft);
                    }}
                    onKeyDown={(event) => {
                      if (event.key === 'Escape' && !busy) {
                        event.preventDefault();
                        setConfirmingLine(null);
                        setDraft(EMPTY_DRAFT);
                        focusRowTrigger(action.lineNumber);
                      }
                    }}
                  >
                    <p className="history-help">
                      Optional corrections stay separate from the quoted line.
                      Leave owner or due blank if unknown.
                    </p>
                    <div className="commitment-form-grid">
                      <label
                        className="history-field"
                        htmlFor={`${id}-confirm-owner-${action.lineNumber}`}
                      >
                        Owner (optional)
                        <input
                          ref={ownerInputRef}
                          id={`${id}-confirm-owner-${action.lineNumber}`}
                          type="text"
                          value={draft.owner}
                          maxLength={MAX_COMMITMENT_OWNER_CHARS}
                          placeholder="Leave blank if unknown"
                          disabled={busy}
                          onChange={(event) =>
                            setDraft((prev) => ({
                              ...prev,
                              owner: event.target.value,
                            }))
                          }
                        />
                      </label>
                      <label
                        className="history-field"
                        htmlFor={`${id}-confirm-due-${action.lineNumber}`}
                      >
                        Due (optional)
                        <input
                          id={`${id}-confirm-due-${action.lineNumber}`}
                          type="text"
                          value={draft.due}
                          maxLength={MAX_COMMITMENT_DUE_CHARS}
                          placeholder="Leave blank if unknown"
                          disabled={busy}
                          onChange={(event) =>
                            setDraft((prev) => ({
                              ...prev,
                              due: event.target.value,
                            }))
                          }
                        />
                      </label>
                    </div>
                    <label
                      className="history-field"
                      htmlFor={`${id}-confirm-text-${action.lineNumber}`}
                    >
                      Corrected wording (optional)
                      <input
                        id={`${id}-confirm-text-${action.lineNumber}`}
                        type="text"
                        value={draft.text}
                        maxLength={MAX_COMMITMENT_TEXT_CHARS}
                        placeholder="Keep separate from the original quote"
                        disabled={busy}
                        onChange={(event) =>
                          setDraft((prev) => ({
                            ...prev,
                            text: event.target.value,
                          }))
                        }
                      />
                    </label>
                    <div className="commitment-actions">
                      <button
                        type="submit"
                        className="primary-button"
                        disabled={busy}
                      >
                        {busyKey === `confirm-${action.lineNumber}`
                          ? 'Confirming…'
                          : 'Confirm commitment'}
                      </button>
                      <button
                        type="button"
                        className="secondary-button"
                        disabled={busy}
                        onClick={() => {
                          setConfirmingLine(null);
                          setDraft(EMPTY_DRAFT);
                          focusRowTrigger(action.lineNumber);
                        }}
                      >
                        Cancel
                      </button>
                    </div>
                  </form>
                )}

                {isEditFormOpen && confirmed && (
                  <form
                    className="commitment-form"
                    aria-label="Edit commitment correction"
                    onSubmit={(event) => {
                      event.preventDefault();
                      void saveCorrection(confirmed, action.lineNumber);
                    }}
                    onKeyDown={(event) => {
                      if (event.key === 'Escape' && !busy) {
                        event.preventDefault();
                        setEditingActionId(null);
                        setDraft(EMPTY_DRAFT);
                        focusRowTrigger(action.lineNumber);
                      }
                    }}
                  >
                    <p className="history-help">
                      Corrections are stored separately and never rewrite the
                      original quote.
                    </p>
                    <div className="commitment-form-grid">
                      <label
                        className="history-field"
                        htmlFor={`${id}-edit-owner-${confirmed.actionId}`}
                      >
                        Owner (optional)
                        <input
                          ref={ownerInputRef}
                          id={`${id}-edit-owner-${confirmed.actionId}`}
                          type="text"
                          value={draft.owner}
                          maxLength={MAX_COMMITMENT_OWNER_CHARS}
                          placeholder="Leave blank if unknown"
                          disabled={busy}
                          onChange={(event) =>
                            setDraft((prev) => ({
                              ...prev,
                              owner: event.target.value,
                            }))
                          }
                        />
                      </label>
                      <label
                        className="history-field"
                        htmlFor={`${id}-edit-due-${confirmed.actionId}`}
                      >
                        Due (optional)
                        <input
                          id={`${id}-edit-due-${confirmed.actionId}`}
                          type="text"
                          value={draft.due}
                          maxLength={MAX_COMMITMENT_DUE_CHARS}
                          placeholder="Leave blank if unknown"
                          disabled={busy}
                          onChange={(event) =>
                            setDraft((prev) => ({
                              ...prev,
                              due: event.target.value,
                            }))
                          }
                        />
                      </label>
                    </div>
                    <label
                      className="history-field"
                      htmlFor={`${id}-edit-text-${confirmed.actionId}`}
                    >
                      Corrected wording (optional)
                      <input
                        id={`${id}-edit-text-${confirmed.actionId}`}
                        type="text"
                        value={draft.text}
                        maxLength={MAX_COMMITMENT_TEXT_CHARS}
                        placeholder="Keep separate from the original quote"
                        disabled={busy}
                        onChange={(event) =>
                          setDraft((prev) => ({
                            ...prev,
                            text: event.target.value,
                          }))
                        }
                      />
                    </label>
                    <div className="commitment-actions">
                      <button
                        type="submit"
                        className="primary-button"
                        disabled={busy}
                      >
                        {busyKey === `edit-${confirmed.actionId}`
                          ? 'Saving…'
                          : 'Save correction'}
                      </button>
                      <button
                        type="button"
                        className="secondary-button"
                        disabled={busy}
                        onClick={() => {
                          setEditingActionId(null);
                          setDraft(EMPTY_DRAFT);
                          focusRowTrigger(action.lineNumber);
                        }}
                      >
                        Cancel
                      </button>
                    </div>
                  </form>
                )}

                {!isConfirmFormOpen && !isEditFormOpen && (
                  <div className="commitment-actions">
                    {!confirmed ? (
                      <>
                        <button
                          key="confirm"
                          type="button"
                          className="primary-button"
                          disabled={busy}
                          onClick={() =>
                            void confirmAction(action, EMPTY_DRAFT)
                          }
                        >
                          {busyKey === `confirm-${action.lineNumber}`
                            ? 'Confirming…'
                            : 'Confirm'}
                        </button>
                        <button
                          key="edit-confirm"
                          ref={(node) => {
                            if (node)
                              rowTriggerRefs.current.set(
                                action.lineNumber,
                                node,
                              );
                            else
                              rowTriggerRefs.current.delete(action.lineNumber);
                          }}
                          type="button"
                          className="secondary-button"
                          disabled={busy}
                          onClick={() => {
                            setEditingActionId(null);
                            setDraft(EMPTY_DRAFT);
                            setConfirmingLine(action.lineNumber);
                          }}
                        >
                          Edit &amp; confirm
                        </button>
                      </>
                    ) : (
                      <>
                        <button
                          key="edit-correction"
                          ref={(node) => {
                            if (node)
                              rowTriggerRefs.current.set(
                                action.lineNumber,
                                node,
                              );
                            else
                              rowTriggerRefs.current.delete(action.lineNumber);
                          }}
                          type="button"
                          className="secondary-button"
                          disabled={busy}
                          onClick={() => {
                            setConfirmingLine(null);
                            setDraft({
                              owner: confirmed.correction?.owner ?? '',
                              due: confirmed.correction?.due ?? '',
                              text: confirmed.correction?.text ?? '',
                            });
                            setEditingActionId(confirmed.actionId);
                          }}
                        >
                          Edit
                        </button>
                        <button
                          key="toggle-status"
                          type="button"
                          className="secondary-button"
                          disabled={busy}
                          onClick={() => void toggleStatus(confirmed)}
                        >
                          {confirmed.status === 'open' ? 'Close' : 'Reopen'}
                        </button>
                        <button
                          key="remove"
                          type="button"
                          className="secondary-button"
                          disabled={busy}
                          onClick={(event) => {
                            dropSecondPress(event.nativeEvent);
                            void removeCommitment(confirmed, 'fresh', at);
                          }}
                        >
                          Remove
                        </button>
                      </>
                    )}
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}

      {staleCommitments.length > 0 && (
        <div
          className="commitment-stale-section"
          role="region"
          aria-labelledby={`${id}-stale-heading`}
        >
          <h3 id={`${id}-stale-heading`} className="commitment-stale-heading">
            Needs reconfirmation ({staleCommitments.length})
          </h3>
          <p className="history-help">
            Kept notes changed after these commitments were confirmed. They are
            excluded from Commitments until you remove them or confirm the
            updated action items above.
          </p>
          <ul className="meeting-commitments-list">
            {staleCommitments.map((item, at) => (
              <li
                key={`stale-${item.notesRevision}-${item.actionId}`}
                tabIndex={-1}
                className="commitment-row is-stale"
              >
                <div className="commitment-head">
                  <div className="commitment-badges">
                    <span className="commitment-status is-stale">
                      Needs reconfirmation
                    </span>
                    {item.correction?.owner && (
                      <span className="commitment-meta-chip">
                        <span className="commitment-meta-label">Owner</span>
                        <span>{item.correction.owner}</span>
                      </span>
                    )}
                    {item.correction?.due && (
                      <span className="commitment-meta-chip">
                        <span className="commitment-meta-label">Due</span>
                        <span>{item.correction.due}</span>
                      </span>
                    )}
                  </div>
                </div>
                {item.correction?.text && (
                  <div className="commitment-correction">
                    <span className="commitment-correction-label">
                      Your correction
                    </span>
                    <p className="commitment-primary-text">
                      {item.correction.text}
                    </p>
                  </div>
                )}
                <div className="commitment-quote">
                  <span className="commitment-quote-label">
                    Previous quote (notes revision {item.notesRevision})
                  </span>
                  <p className="commitment-quote-text">{item.quotedText}</p>
                </div>
                <div className="commitment-actions">
                  <button
                    type="button"
                    className="secondary-button"
                    disabled={busy}
                    onClick={(event) => {
                      // The next row's button comes under the pointer.
                      dropSecondPress(event.nativeEvent);
                      void removeCommitment(item, 'stale', at);
                    }}
                  >
                    Remove
                  </button>
                </div>
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}
