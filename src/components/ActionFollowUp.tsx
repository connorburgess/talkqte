import { useEffect, useId, useRef, useState } from 'react';
import type { Snapshot } from '../lib/types';
import type { CheckItem, CitedLine } from '../lib/meetingNotes';

// Keep source references with the selection. Only the reviewed text is copied.
function actionLine(item: CheckItem) {
  return [
    item.text,
    item.shortened && '(shortened)',
    item.owner && 'Owner: ' + item.owner,
    item.owner && item.due && '·',
    item.due && 'Due: ' + item.due,
  ]
    .filter(Boolean)
    .join(' ');
}

// Owned by the notebook shell so changing views cannot drop a draft.
const empty = {
  deleted: false,
  open: false,
  selected: [] as number[],
  preview: null as string | null,
  dirty: false,
};
export function useFollowUp(snapshot: Snapshot | null) {
  const phase = snapshot?.meetingNotes;
  const session =
    snapshot && (phase === 'writing' || phase === 'draft' || phase === 'failed')
      ? snapshot.session
      : null;
  const [draft, setDraft] = useState({ ...empty, session });
  if (session !== draft.session) setDraft({ ...empty, session });
  return {
    draft,
    remove: () =>
      setDraft((old) =>
        old.session === session && session !== null
          ? { ...empty, session, deleted: true }
          : old,
      ),
    update: (patch: Partial<typeof empty>) =>
      setDraft((old) =>
        old.session === session && !old.deleted ? { ...old, ...patch } : old,
      ),
  };
}
export type FollowUp = ReturnType<typeof useFollowUp>;

function resolveLine(source: CitedLine, transcript: Snapshot['transcript']) {
  if (!source.segmentId) return;
  const line = transcript.find(
    (candidate) => candidate.id === source.segmentId,
  );
  if (
    line &&
    !line.partial &&
    line.text.trim().replace(/\s+/g, ' ') === source.text
  )
    return line.id;
}

export function ActionFollowUp({
  items,
  busy,
  followUp,
  transcript,
  onCitation,
}: {
  items: CheckItem[];
  busy: boolean;
  followUp: FollowUp;
  transcript: Snapshot['transcript'];
  onCitation: (line: string, origin: HTMLButtonElement) => void;
}) {
  const id = useId();
  const editor = useRef<HTMLTextAreaElement>(null);
  const copyButton = useRef<HTMLButtonElement>(null);
  const {
    draft: { selected, preview, open },
    update,
  } = followUp;
  const attempt = useRef(0);
  const [status, setStatus] = useState('');
  useEffect(
    () => () => {
      attempt.current++;
    },
    [],
  );
  const actions = items.filter(
    (item) => item.section === 'actions' && item.sources.length,
  );
  if (!actions.length) return null;

  async function copy() {
    if (!preview?.trim()) return;
    const token = ++attempt.current;
    const current = () =>
      attempt.current === token && editor.current?.value === preview;
    let offered = false;
    function manual() {
      if (!current() || offered) return;
      offered = true;
      editor.current?.focus();
      editor.current?.select();
      setStatus('Clipboard unavailable. Copy the selected text manually.');
    }
    setStatus('Copying…');
    copyButton.current?.focus();
    const timeout = window.setTimeout(manual, 2000);
    try {
      await navigator.clipboard.writeText(preview);
      if (current()) {
        if (offered && document.activeElement === editor.current)
          copyButton.current?.focus();
        update({ dirty: false });
        setStatus('Follow-up copied.');
      }
    } catch {
      manual();
    } finally {
      window.clearTimeout(timeout);
    }
  }

  return (
    <details
      open={open}
      onToggle={(event) => {
        if (event.currentTarget.open !== open)
          update({ open: event.currentTarget.open });
      }}
      className="meeting-notes-sources action-follow-up"
    >
      <summary>Prepare a follow-up</summary>
      <p className="meeting-notes-help">
        Check the original actions against their sources. Edits to the notes
        above are separate. Copy sends only the preview to your system
        clipboard. Other apps may read it.
      </p>
      <ul>
        {actions.map((action, index) => (
          <li key={index}>
            <div className="meeting-notes-choice">
              <input
                type="checkbox"
                id={id + '-' + index}
                checked={selected.includes(index)}
                disabled={busy || preview !== null}
                onChange={(event) =>
                  update({
                    selected: event.target.checked
                      ? [...selected, index]
                      : selected.filter((n) => n !== index),
                  })
                }
              />
              <label htmlFor={id + '-' + index}>{actionLine(action)}</label>
            </div>
            <ul>
              {action.sources.map((source, i) => {
                const line = resolveLine(source, transcript);
                return (
                  <li key={i}>
                    {line ? (
                      <button
                        type="button"
                        className="text-button"
                        onClick={(event) =>
                          onCitation(line, event.currentTarget)
                        }
                      >
                        {source.label}
                      </button>
                    ) : (
                      <span className="meeting-notes-at">{source.label}</span>
                    )}{' '}
                    “{source.text}”
                  </li>
                );
              })}
            </ul>
          </li>
        ))}
      </ul>
      {preview === null ? (
        <div className="meeting-notes-actions">
          <button
            type="button"
            className="secondary-button"
            disabled={busy || !selected.length}
            onClick={() =>
              update({
                preview: actions
                  .filter((_, i) => selected.includes(i))
                  .map((item) => '- ' + actionLine(item))
                  .join('\n'),
                dirty: false,
              })
            }
          >
            Preview follow-up
          </button>
        </div>
      ) : (
        <>
          <label htmlFor={id}>Follow-up to copy</label>
          <textarea
            autoFocus
            id={id}
            ref={editor}
            value={preview}
            onChange={(event) => {
              attempt.current++;
              update({ preview: event.target.value, dirty: true });
              setStatus('');
            }}
          />
          <div className="action-follow-up-meta">
            <p
              className="meeting-notes-help action-follow-up-status"
              role="status"
            >
              {status}
            </p>
            <p className="meeting-notes-help">
              Keeping or discarding notes clears this preview. It won’t clear a
              copy already on your clipboard.
            </p>
          </div>
          <div className="meeting-notes-actions">
            <button
              type="button"
              className="secondary-button"
              ref={copyButton}
              disabled={busy || !preview.trim()}
              onClick={() => void copy()}
            >
              Copy follow-up
            </button>
            <button
              type="button"
              className="secondary-button"
              disabled={busy}
              onClick={() => {
                attempt.current++;
                update({ preview: null, dirty: false });
                setStatus('');
              }}
            >
              Discard preview and reselect
            </button>
          </div>
        </>
      )}
    </details>
  );
}
