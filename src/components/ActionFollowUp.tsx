import { useId, useRef, useState } from 'react';
import type { CheckItem } from '../lib/meetingNotes';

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

export function ActionFollowUp({
  items,
  busy,
}: {
  items: CheckItem[];
  busy: boolean;
}) {
  const id = useId();
  const editor = useRef<HTMLTextAreaElement>(null);
  const [selected, setSelected] = useState<number[]>([]);
  const [preview, setPreview] = useState<string | null>(null);
  const [copying, setCopying] = useState(false);
  const [status, setStatus] = useState('');
  const actions = items.filter(
    (item) => item.section === 'actions' && item.sources.length,
  );
  if (!actions.length) return null;

  async function copy() {
    if (!preview?.trim() || copying) return;
    setCopying(true);
    setStatus('');
    try {
      await navigator.clipboard.writeText(preview);
      setStatus('Follow-up copied.');
    } catch {
      if (editor.current?.isConnected) {
        editor.current.focus();
        editor.current.select();
        setStatus('Clipboard unavailable. Copy the selected text manually.');
      }
    } finally {
      setCopying(false);
    }
  }

  return (
    <details className="meeting-notes-sources action-follow-up">
      <summary>Prepare a follow-up</summary>
      <p>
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
                  setSelected(
                    event.target.checked
                      ? [...selected, index]
                      : selected.filter((n) => n !== index),
                  )
                }
              />
              <label htmlFor={id + '-' + index}>{actionLine(action)}</label>
            </div>
            <ul>
              {action.sources.map((source, i) => (
                <li key={i}>
                  <span className="meeting-notes-at">{source.label}</span> “
                  {source.text}”
                </li>
              ))}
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
              setPreview(
                actions
                  .filter((_, i) => selected.includes(i))
                  .map((item) => '- ' + actionLine(item))
                  .join('\n'),
              )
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
            readOnly={copying}
            onChange={(event) => {
              setPreview(event.target.value);
              setStatus('');
            }}
          />
          <p>
            Keeping or discarding notes clears this preview. It won’t clear a
            copy already on your clipboard.
          </p>
          <div className="meeting-notes-actions">
            <button
              type="button"
              className="secondary-button"
              disabled={busy || copying || !preview.trim()}
              onClick={() => void copy()}
            >
              {copying ? 'Copying…' : 'Copy follow-up'}
            </button>
            <button
              type="button"
              className="secondary-button"
              disabled={busy || copying}
              onClick={() => {
                setPreview(null);
                setStatus('');
              }}
            >
              Discard preview and reselect
            </button>
          </div>
          {status && <p role="status">{status}</p>}
        </>
      )}
    </details>
  );
}
