import { useState } from 'react';
import { setMeetingNotesModel } from '../lib/meetingNotes';

/** Where a notes request would be sent from: the chosen model was retired, and
 * nothing is sent until the person keeps its replacement or picks another. */
export function NotesModelNotice({
  id,
  notice,
  model,
  disabled = false,
  buttonRef,
  onKept,
}: {
  id: string;
  notice: string;
  /** The model that would really be used; the only one Keep keeps. */
  model: string;
  disabled?: boolean;
  buttonRef?: React.Ref<HTMLButtonElement>;
  onKept: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const keep = async () => {
    setBusy(true);
    setError('');
    try {
      await setMeetingNotesModel(model);
      onKept();
    } catch {
      setError('The choice was not changed. Nothing was sent.');
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="notes-model-notice">
      <p id={id}>
        {notice} Nothing is sent until you keep it, or choose another in
        Settings.
      </p>
      <button
        type="button"
        ref={buttonRef}
        className="secondary-button"
        disabled={busy || disabled}
        onClick={() => void keep()}
      >
        Keep {model}
      </button>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}
