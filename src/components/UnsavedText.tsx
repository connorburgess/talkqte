import { useState } from 'react';
import { copyMarkdownToClipboard } from '../lib/copyMarkdown';
import { usePlatform } from '../lib/platform';

/** Under Notes or Focus while the field still shows an earlier meeting's text
 * that is stored nowhere: the field is read-only and the notebook already has
 * other text. */
export function UnsavedText({
  id,
  field,
  from,
  text,
  inSession,
  onShowCurrent,
}: {
  id: string;
  field: 'notes' | 'focus';
  /** The earlier meeting's title, if it had one. */
  from?: string;
  text: string;
  inSession: boolean;
  onShowCurrent: () => void;
}) {
  const [copied, setCopied] = useState('');
  const platform = usePlatform();
  return (
    <div className="unsaved-text" role="group" aria-labelledby={id}>
      <p id={id}>{unsavedReason(field, from, inSession)}</p>
      <div className="unsaved-text-actions">
        <button
          type="button"
          className="secondary-button"
          onClick={() =>
            void copyMarkdownToClipboard(
              text,
              document.getElementById(`meeting-${field}`),
              platform,
            ).then(setCopied)
          }
        >
          Copy text
        </button>
        <button
          type="button"
          className="secondary-button"
          onClick={onShowCurrent}
        >
          Show current {field}
        </button>
        <span className="small muted" role="status">
          {copied}
        </span>
      </div>
    </div>
  );
}

export function unsavedReason(
  field: 'notes' | 'focus',
  from: string | undefined,
  inSession: boolean,
) {
  const [these, were] =
    field === 'notes' ? ['These notes are', 'were'] : ['This focus is', 'was'];
  return `${these} from ${from ?? 'the meeting before'} and ${were} not saved. ${inSession ? 'This session' : 'The notebook'} has its own ${field}.`;
}
