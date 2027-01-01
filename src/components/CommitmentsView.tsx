import { useEffect, useId, useRef, useState } from 'react';
import {
  failure,
  fromMarkedLine,
  listMeetingCommitments,
  meetingDate,
  removeMeetingCommitment,
  undoRemoveMeetingCommitment,
  updateMeetingCommitment,
  type CommitmentRecord,
  type CommitmentsListing,
  type CommitmentStatus,
} from '../lib/meetingHistory';
import {
  MAX_COMMITMENT_DUE_CHARS,
  MAX_COMMITMENT_OWNER_CHARS,
  MAX_COMMITMENT_TEXT_CHARS,
  normalizeCorrection,
  primaryNoteSource,
  transcriptSources,
} from '../lib/commitments';
import {
  commitmentChoice,
  commitmentKey,
  type NextCall,
} from '../lib/nextCall';
import { dropHeldPresses, dropSecondPress } from '../lib/secondPress';
import { clockTime } from '../lib/types';
import { RemovedCommitment, useRemoved } from './RemovedCommitment';
import './meeting-commitments.css';

export interface CommitmentJumpTarget {
  meetingId: string;
  revision: number;
  lineNumber?: number;
  transcriptLineIndex?: number;
}

type StatusFilter = 'open' | 'closed' | 'all';

/** What is chosen for a call, as Rust last read it, and the way to its
 * checklist. */
export interface CallChoice {
  live: boolean;
  /** The key of every chosen row. */
  chosen: ReadonlySet<string>;
  /** Everything on the checklist, questions included. */
  count: number;
  /** The rows whose write is still out. */
  busy: ReadonlySet<string>;
  /** How many choices were ticked on this series' page, for one meeting or
   * for all of them: what an unlink takes with it. */
  under: (seriesId: string, meetingId?: string) => number;
  /** Stores or removes one choice. Rejects with what to say. */
  set: NextCall['set'];
  onOpen: () => void;
}

interface EditDraft {
  owner: string;
  due: string;
  text: string;
}

/**
 * Cross-meeting Commitments view inside Meetings.
 * Filters by Open / Closed / All and exact-match person label (never merging
 * similar names), keeps immutable quotes separate from corrections, and jumps
 * directly to the exact saved note line or cited transcript line.
 */
export function CommitmentsView({
  refreshKey,
  onJumpToSource,
  onChanged,
  call,
}: {
  refreshKey?: number;
  /** `onRefused` runs when the meeting changed and its line was not opened. */
  onJumpToSource: (target: CommitmentJumpTarget, onRefused: () => void) => void;
  onChanged?: () => void;
  call?: CallChoice;
}) {
  const id = useId();
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('open');
  const [ownerFilter, setOwnerFilter] = useState<string>('');
  const [listing, setListing] = useState<CommitmentsListing | null>(null);
  const [loading, setLoading] = useState(false);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [undo, setRemoved] = useRemoved();
  /** Brought back by Undo; takes the focus once the list has been read. */
  const [restored, setRestored] = useState<CommitmentRecord | null>(null);
  /** Why what Undo brought back is not in this list. */
  const [said, setSaid] = useState('');
  const [editingKey, setEditingKey] = useState<string | null>(null);
  const [draft, setDraft] = useState<EditDraft>({
    owner: '',
    due: '',
    text: '',
  });
  /** A commitment made from a marked line was saved with no person typed. */
  const [ownerMissing, setOwnerMissing] = useState(false);
  // The saved history this list was read for. A marked line's words are held
  // back from the moment history changes until the list has been read again:
  // if the line changed, the commitment leaves, and its old words are never
  // shown as the line's.
  const [readFor, setReadFor] = useState<number | undefined>(-1);
  const asked = useRef(refreshKey);
  asked.current = refreshKey;
  const ownerInputRef = useRef<HTMLInputElement>(null);
  const statusButton = useRef<HTMLButtonElement>(null);
  const editButtonRefs = useRef(new Map<string, HTMLButtonElement>());
  const focusEditButton = (key: string) => {
    requestAnimationFrame(() => editButtonRefs.current.get(key)?.focus());
  };
  const view = useRef<HTMLDivElement>(null);
  /** Closed or reopened from this button. A card that left takes the button
   * with it. Focus goes to the card now in its place, where a key does
   * nothing, or to the filter, once the list has been read. */
  const [moved, setMoved] = useState<{ at: number; from: Element } | null>(
    null,
  );
  useEffect(() => {
    if (!moved || loading || busyKey) return;
    setMoved(null);
    const now = document.activeElement;
    if (now !== document.body && now !== moved.from) return;
    const cards =
      view.current?.querySelectorAll<HTMLElement>('.commitment-card');
    (
      cards?.[Math.min(moved.at, cards.length - 1)] ?? statusButton.current
    )?.focus();
  }, [moved, loading, busyKey]);
  const requestRef = useRef(0);

  const load = async (nextStatus: StatusFilter, nextOwner: string) => {
    const req = ++requestRef.current;
    const history = asked.current;
    setLoading(true);
    setError('');
    try {
      const result = await listMeetingCommitments({
        status: nextStatus === 'all' ? null : (nextStatus as CommitmentStatus),
        owner: nextOwner || null,
        includeStale: false,
      });
      if (req !== requestRef.current) return;
      // If a deleted meeting removed the currently selected owner, reset cleanly.
      if (nextOwner && !result.owners.includes(nextOwner)) {
        setOwnerFilter('');
        const refreshed = await listMeetingCommitments({
          status:
            nextStatus === 'all' ? null : (nextStatus as CommitmentStatus),
          owner: null,
          includeStale: false,
        });
        if (req !== requestRef.current) return;
        setListing(refreshed);
        setReadFor(history);
        return;
      }
      setListing(result);
      setReadFor(history);
    } catch (problem) {
      if (req !== requestRef.current) return;
      setError(failure(problem, 'Commitments could not be read.'));
    } finally {
      if (req === requestRef.current) setLoading(false);
    }
  };

  useEffect(() => {
    void load(statusFilter, ownerFilter);
  }, [statusFilter, ownerFilter, refreshKey]);

  useEffect(() => {
    if (editingKey !== null) {
      ownerInputRef.current?.focus();
    }
  }, [editingKey]);

  useEffect(() => {
    if (!restored || loading || busyKey) return;
    setRestored(null);
    const card = view.current?.querySelector<HTMLElement>(
      `[data-commitment="${restored.id.actionId}"]`,
    );
    if (card) setNotice('Commitment restored.');
    else if (!error)
      setSaid(
        `Commitment restored. ${
          !restored.needsReconfirmation
            ? 'This filter leaves it out.'
            : fromMarkedLine(restored)
              ? 'Its line changed, so it is shown only in its meeting.'
              : 'Its notes changed, so it needs reconfirmation in its meeting.'
        }`,
      );
    if (document.activeElement === document.body)
      (card ?? statusButton.current)?.focus();
  }, [restored, loading, busyKey, error]);

  const busy = busyKey !== null;
  const hush = () => {
    setError('');
    setNotice('');
    setSaid('');
  };

  const recordKey = commitmentKey;

  /** Ticks or unticks "Bring to next call". The box changes when Rust has
   * stored it; a refusal reads the list again and says what happened. */
  const bring = async (record: CommitmentRecord) => {
    // A second press while this row's write is out is dropped by `call.set`.
    if (!call || busy) return;
    hush();
    try {
      await call.set(
        commitmentChoice(record),
        !call.chosen.has(recordKey(record)),
      );
    } catch (problem) {
      // The list is read again first; that read clears what was said.
      const message = failure(problem, 'That could not be saved. Try again.');
      await load(statusFilter, ownerFilter);
      setError(message);
    }
  };

  const saveCorrection = async (record: CommitmentRecord) => {
    const key = recordKey(record);
    // A line says nothing about who it is for, so that stays typed.
    if (fromMarkedLine(record) && !draft.owner.trim()) {
      setOwnerMissing(true);
      ownerInputRef.current?.focus();
      return;
    }
    setBusyKey(`edit-${key}`);
    hush();
    try {
      await updateMeetingCommitment({
        id: record.id,
        meetingRevision: record.meetingRevision,
        correction: normalizeCorrection(draft),
      });
      setEditingKey(null);
      setNotice('Commitment correction saved.');
      onChanged?.();
      await load(statusFilter, ownerFilter);
      focusEditButton(key);
    } catch (problem) {
      setError(failure(problem, 'That commitment could not be updated.'));
    } finally {
      setBusyKey(null);
    }
  };

  const toggleStatus = async (record: CommitmentRecord, from: Element) => {
    if (busy) return;
    const key = recordKey(record);
    const nextStatus: CommitmentStatus =
      record.status === 'open' ? 'closed' : 'open';
    const at = commitments.indexOf(record);
    setBusyKey(`status-${key}`);
    hush();
    try {
      await updateMeetingCommitment({
        id: record.id,
        meetingRevision: record.meetingRevision,
        status: nextStatus,
      });
      setNotice(
        nextStatus === 'closed' ? 'Commitment closed.' : 'Commitment reopened.',
      );
      onChanged?.();
      await load(statusFilter, ownerFilter);
      setMoved({ at, from });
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

  const jump = (target: CommitmentJumpTarget) =>
    onJumpToSource(target, () => {
      void load(statusFilter, ownerFilter).then(() =>
        requestAnimationFrame(() => {
          // The chosen commitment may have left with the change.
          if (document.activeElement === document.body)
            statusButton.current?.focus();
        }),
      );
    });

  const removeRecord = async (record: CommitmentRecord, press: Event) => {
    if (busy) return;
    const key = recordKey(record);
    const from = document.activeElement;
    setBusyKey(`remove-${key}`);
    hush();
    try {
      await removeMeetingCommitment(record.id, record.meetingRevision);
      if (editingKey === key) setEditingKey(null);
      onChanged?.();
      await load(statusFilter, ownerFilter);
      setRemoved({ id: record.id, owner: record.correction.owner, from });
      dropSecondPress(press);
    } catch (problem) {
      setError(failure(problem, 'That commitment could not be removed.'));
    } finally {
      setBusyKey(null);
    }
  };

  const undoRemoval = async (press: Event) => {
    if (!undo) return;
    setBusyKey('undo');
    hush();
    try {
      const answer = await undoRemoveMeetingCommitment(undo.id);
      if (answer.kind === 'restored') onChanged?.();
      await load(statusFilter, ownerFilter);
      setRemoved(null);
      if (answer.kind === 'restored') setRestored(answer.record);
      else {
        setError(answer.message);
        requestAnimationFrame(() => {
          if (document.activeElement === document.body)
            statusButton.current?.focus();
        });
      }
      dropSecondPress(press);
    } catch (problem) {
      setError(failure(problem, 'That commitment could not be restored.'));
    } finally {
      setBusyKey(null);
    }
  };

  if (listing && listing.availability !== 'on') {
    return (
      <div className="commitments-view">
        <p className="history-help" role="status">
          {listing.availability === 'labRun'
            ? 'Lab runs don’t read or save commitments.'
            : listing.availability === 'newer'
              ? 'Your meetings were saved by a newer version of TalkQTE and are left as they are.'
              : 'Commitments are not available in this launch.'}
        </p>
      </div>
    );
  }

  const commitments = listing?.commitments ?? [];
  const owners = listing?.owners ?? [];
  const countLabel =
    statusFilter === 'open'
      ? commitments.length === 1
        ? '1 open commitment'
        : `${commitments.length} open commitments`
      : statusFilter === 'closed'
        ? commitments.length === 1
          ? '1 closed commitment'
          : `${commitments.length} closed commitments`
        : commitments.length === 1
          ? '1 commitment'
          : `${commitments.length} commitments`;

  return (
    <div
      ref={view}
      className="commitments-view"
      onKeyDown={dropHeldPresses}
      onClickCapture={(event) => {
        // A double click acts once, however late its second click is handled
        // and whatever the first put under the pointer.
        if (event.detail < 2) return;
        event.preventDefault();
        event.stopPropagation();
      }}
    >
      <p className="visually-hidden" role="status">
        {notice}
      </p>

      <div className="commitments-toolbar">
        <div
          className="commitments-status-group"
          role="group"
          aria-label="Filter commitments by status"
        >
          {(['open', 'closed', 'all'] as const).map((status) => (
            <button
              key={status}
              ref={statusFilter === status ? statusButton : undefined}
              type="button"
              className="commitments-status-btn"
              aria-pressed={statusFilter === status}
              disabled={busy}
              onClick={() => {
                setSaid('');
                setStatusFilter(status);
              }}
            >
              {status === 'open'
                ? 'Open'
                : status === 'closed'
                  ? 'Closed'
                  : 'All'}
            </button>
          ))}
        </div>

        <label
          className="commitments-person-filter"
          htmlFor={`${id}-person-filter`}
        >
          <span>Person</span>
          <select
            id={`${id}-person-filter`}
            className="commitments-person-select"
            value={ownerFilter}
            disabled={busy}
            onChange={(event) => {
              setSaid('');
              setOwnerFilter(event.target.value);
            }}
          >
            <option value="">All people</option>
            {owners.map((owner) => (
              <option key={owner} value={owner}>
                {owner}
              </option>
            ))}
          </select>
        </label>
      </div>

      {error && (
        <p className="commitment-error" role="alert">
          {error}
        </p>
      )}

      {undo && (
        <RemovedCommitment
          removed={undo}
          busy={busy}
          onUndo={(press) => void undoRemoval(press)}
        />
      )}
      {said && (
        <p role="status" className="history-help">
          {said}
        </p>
      )}

      {listing && (
        <div className="commitments-summary-row">
          <p className="commitments-summary">{countLabel}</p>
          {call && call.count > 0 && (
            <button
              type="button"
              className="secondary-button"
              onClick={call.onOpen}
            >
              Open Loose ends in notebook ({call.count})
            </button>
          )}
        </div>
      )}

      {loading && !listing ? (
        <p className="history-help" role="status">
          Loading commitments…
        </p>
      ) : commitments.length === 0 ? (
        <div className="history-empty">
          {ownerFilter || statusFilter !== 'all' ? (
            <>
              <p>
                No {statusFilter === 'all' ? '' : `${statusFilter} `}
                commitments
                {ownerFilter ? ` for “${ownerFilter}”` : ''}.
              </p>
              <div className="history-actions">
                {ownerFilter && (
                  <button
                    type="button"
                    className="secondary-button"
                    onClick={() => setOwnerFilter('')}
                  >
                    All people
                  </button>
                )}
                {statusFilter !== 'all' && (
                  <button
                    type="button"
                    className="secondary-button"
                    onClick={() => setStatusFilter('all')}
                  >
                    Show all statuses
                  </button>
                )}
              </div>
            </>
          ) : (
            <p>
              No confirmed commitments yet. Open a saved meeting with Action
              items in its notes and confirm the ones you want to track here, or
              keep a line you marked as a commitment.
            </p>
          )}
        </div>
      ) : (
        <ul className="commitments-list" aria-label="Confirmed commitments">
          {commitments.map((record) => {
            const key = recordKey(record);
            const isEditing = editingKey === key;
            const noteSource = primaryNoteSource(record.sources);
            const tSources = transcriptSources(record.sources);
            const marked = fromMarkedLine(record);
            const quoteLabel = marked ? 'Marked line' : 'Quoted from notes';
            // Held back while the list is read again; see `readFor`. The
            // words are not in the page at all meanwhile: hiding them would
            // leave them to whatever names or describes a control by them.
            const held = marked && readFor !== refreshKey;
            const quoted = held ? (
              <span className="commitment-held">
                {error ? 'Not shown until the list has been read again.' : ''}
              </span>
            ) : (
              record.quotedText
            );

            return (
              <li key={key}>
                <article
                  tabIndex={-1}
                  data-commitment={record.id.actionId}
                  className={`commitment-card${record.status === 'closed' ? ' is-closed' : ''}`}
                >
                  <div className="commitment-head">
                    <div className="commitment-badges">
                      <span
                        className={`commitment-status ${
                          record.status === 'open' ? 'is-open' : 'is-closed'
                        }`}
                      >
                        {record.status === 'open' ? 'Open' : 'Closed'}
                      </span>
                      {record.correction.owner && (
                        <span className="commitment-meta-chip">
                          <span className="commitment-meta-label">Owner</span>
                          <span>{record.correction.owner}</span>
                        </span>
                      )}
                      {record.correction.due && (
                        <span className="commitment-meta-chip">
                          <span className="commitment-meta-label">Due</span>
                          <span>{record.correction.due}</span>
                        </span>
                      )}
                    </div>
                    {call && record.status === 'open' && (
                      <label className="commitment-bring">
                        <input
                          type="checkbox"
                          checked={call.chosen.has(key)}
                          // Not `disabled`: the box keeps focus while its
                          // write is out.
                          aria-disabled={busy || call.busy.has(key)}
                          aria-describedby={
                            held && !record.correction.text
                              ? undefined
                              : `${id}-wording-${record.id.actionId}`
                          }
                          onChange={() => void bring(record)}
                        />
                        {call.live
                          ? 'Bring to this call'
                          : 'Bring to next call'}
                      </label>
                    )}
                  </div>

                  {record.correction.text ? (
                    <>
                      <div className="commitment-correction">
                        <span className="commitment-correction-label">
                          {marked ? 'Your wording' : 'Your correction'}
                        </span>
                        <p
                          id={`${id}-wording-${record.id.actionId}`}
                          className="commitment-primary-text"
                        >
                          {record.correction.text}
                        </p>
                      </div>
                      <div className="commitment-quote">
                        <span className="commitment-quote-label">
                          {quoteLabel}
                        </span>
                        <p className="commitment-quote-text">{quoted}</p>
                      </div>
                    </>
                  ) : (
                    <div className="commitment-correction">
                      <span className="commitment-quote-label">
                        {quoteLabel}
                      </span>
                      <p
                        id={`${id}-wording-${record.id.actionId}`}
                        className="commitment-primary-text"
                      >
                        {quoted}
                      </p>
                    </div>
                  )}

                  <div className="commitment-source-row">
                    <div className="commitment-source-meta">
                      <span className="commitment-meeting-title">
                        {record.meetingTitle}
                      </span>
                      <span>{meetingDate(record.meetingStartedAtMs)}</span>
                      {record.meetingArchived && (
                        <span className="history-tag">Archived</span>
                      )}
                    </div>
                    <div className="commitment-cite-group">
                      {noteSource && (
                        <button
                          type="button"
                          className="commitment-cite-btn"
                          disabled={busy}
                          onClick={() =>
                            jump({
                              meetingId: record.id.meetingId,
                              revision: record.meetingRevision,
                              lineNumber: noteSource.lineNumber,
                            })
                          }
                        >
                          Saved note · line {noteSource.lineNumber}
                        </button>
                      )}
                      {tSources.map((ref) => (
                        <button
                          key={`t-${ref.lineIndex}`}
                          type="button"
                          className="commitment-cite-btn"
                          disabled={busy}
                          onClick={() =>
                            jump({
                              meetingId: record.id.meetingId,
                              revision: record.meetingRevision,
                              transcriptLineIndex: ref.lineIndex,
                            })
                          }
                        >
                          Transcript {clockTime(ref.atMs)}
                        </button>
                      ))}
                    </div>
                  </div>

                  {isEditing ? (
                    <form
                      className="commitment-form"
                      aria-label={
                        marked
                          ? 'Edit commitment'
                          : 'Edit commitment correction'
                      }
                      noValidate
                      onSubmit={(event) => {
                        event.preventDefault();
                        void saveCorrection(record);
                      }}
                      onKeyDown={(event) => {
                        if (event.key === 'Escape' && !busy) {
                          event.preventDefault();
                          setEditingKey(null);
                          focusEditButton(key);
                        }
                      }}
                    >
                      <p className="history-help">
                        {marked
                          ? 'What you type is stored apart from the marked line, which is read from the transcript each time.'
                          : 'Corrections are stored separately and never rewrite the original quote.'}
                      </p>
                      <div className="commitment-form-grid">
                        <label
                          className="history-field"
                          htmlFor={`${id}-owner-${record.id.actionId}`}
                        >
                          {marked ? 'Owner' : 'Owner (optional)'}
                          <input
                            ref={ownerInputRef}
                            id={`${id}-owner-${record.id.actionId}`}
                            type="text"
                            value={draft.owner}
                            maxLength={MAX_COMMITMENT_OWNER_CHARS}
                            placeholder={
                              marked ? undefined : 'Leave blank if unknown'
                            }
                            aria-required={marked || undefined}
                            aria-invalid={(marked && ownerMissing) || undefined}
                            aria-describedby={
                              marked && ownerMissing
                                ? `${id}-who-${record.id.actionId}`
                                : undefined
                            }
                            disabled={busy}
                            onChange={(event) => {
                              setOwnerMissing(false);
                              setDraft((prev) => ({
                                ...prev,
                                owner: event.target.value,
                              }));
                            }}
                          />
                          {marked && ownerMissing && (
                            <span
                              id={`${id}-who-${record.id.actionId}`}
                              className="commitment-field-error"
                            >
                              Type who this is for.
                            </span>
                          )}
                        </label>
                        <label
                          className="history-field"
                          htmlFor={`${id}-due-${record.id.actionId}`}
                        >
                          Due (optional)
                          <input
                            id={`${id}-due-${record.id.actionId}`}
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
                        htmlFor={`${id}-text-${record.id.actionId}`}
                      >
                        {marked
                          ? 'Your wording (optional)'
                          : 'Corrected wording (optional)'}
                        <input
                          id={`${id}-text-${record.id.actionId}`}
                          type="text"
                          value={draft.text}
                          maxLength={MAX_COMMITMENT_TEXT_CHARS}
                          placeholder={
                            marked
                              ? undefined
                              : 'Keep separate from the original quote'
                          }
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
                          {busyKey === `edit-${key}`
                            ? 'Saving…'
                            : marked
                              ? 'Save'
                              : 'Save correction'}
                        </button>
                        <button
                          type="button"
                          className="secondary-button"
                          disabled={busy}
                          onClick={() => {
                            setEditingKey(null);
                            focusEditButton(key);
                          }}
                        >
                          Cancel
                        </button>
                      </div>
                    </form>
                  ) : (
                    <div className="commitment-actions">
                      <button
                        ref={(node) => {
                          if (node) editButtonRefs.current.set(key, node);
                          else editButtonRefs.current.delete(key);
                        }}
                        type="button"
                        className="secondary-button"
                        disabled={busy}
                        onClick={() => {
                          setDraft({
                            owner: record.correction.owner ?? '',
                            due: record.correction.due ?? '',
                            text: record.correction.text ?? '',
                          });
                          setOwnerMissing(false);
                          setEditingKey(key);
                        }}
                      >
                        Edit
                      </button>
                      <button
                        type="button"
                        className="secondary-button"
                        // Not `disabled`: the button keeps the focus while
                        // its write is out, and after one that failed.
                        aria-disabled={busy}
                        onClick={(event) =>
                          void toggleStatus(record, event.currentTarget)
                        }
                      >
                        {record.status === 'open' ? 'Close' : 'Reopen'}
                      </button>
                      <button
                        type="button"
                        className="secondary-button"
                        aria-disabled={busy}
                        onClick={(event) =>
                          void removeRecord(record, event.nativeEvent)
                        }
                      >
                        Remove
                      </button>
                    </div>
                  )}
                </article>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
