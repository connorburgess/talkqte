import { useEffect, useId, useMemo, useRef, useState } from 'react';
import * as bridge from '../lib/bridge';
import type { Snapshot } from '../lib/types';
import {
  ExportItemPicker,
  buildSessionExportLines,
  defaultExportPickerState,
  toExportSelection,
  type ExportPickerState,
} from './ExportItemPicker';
import './keep-meeting.css';

/** In the export review, after a session with a transcript has ended: the
 * person's choice, for this session only and off by default, to keep the
 * meeting by including its transcript and the cues shown. Changing it asks
 * Rust for a new preview, so the text on screen is always what is saved. */
export function KeepMeetingChoice({
  snapshot,
  onPreview,
  onBusyChange,
}: {
  snapshot: Snapshot;
  onPreview: (markdown: string) => void;
  onBusyChange?: (busy: boolean) => void;
}) {
  const id = useId();
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    onBusyChange?.(busy);
  }, [busy, onBusyChange]);
  useEffect(() => () => onBusyChange?.(false), [onBusyChange]);
  const [error, setError] = useState('');
  const requestId = useRef(0);
  const ended =
    snapshot.transcript.length > 0 &&
    snapshot.status !== 'running' &&
    snapshot.status !== 'paused';
  const cues = useMemo(() => snapshot.shownCues ?? [], [snapshot.shownCues]);
  const lines = useMemo(() => buildSessionExportLines(snapshot), [snapshot]);
  const [picker, setPicker] = useState<ExportPickerState>(() =>
    defaultExportPickerState(cues.length, lines.length),
  );
  if (!ended) return null;
  const keep = snapshot.keepMeeting === true;

  const choose = async (next: boolean) => {
    const req = ++requestId.current;
    setBusy(true);
    setError('');
    const reset = defaultExportPickerState(cues.length, lines.length);
    setPicker(reset);
    try {
      await bridge.command('set_keep_meeting', { keep: next });
      const markdown = await bridge.exportPreview();
      if (req === requestId.current) onPreview(markdown);
    } catch {
      if (req === requestId.current) {
        setError('The export could not be updated. Nothing was saved.');
      }
    } finally {
      if (req === requestId.current) setBusy(false);
    }
  };

  const updateSelection = async (next: ExportPickerState) => {
    const req = ++requestId.current;
    setPicker(next);
    setBusy(true);
    setError('');
    try {
      const markdown = await bridge.exportPreview(toExportSelection(next));
      if (req === requestId.current) onPreview(markdown);
    } catch {
      if (req === requestId.current) {
        setError('The export could not be updated. Nothing was saved.');
      }
    } finally {
      if (req === requestId.current) setBusy(false);
    }
  };

  return (
    <div className={keep ? 'keep-meeting is-kept' : 'keep-meeting'}>
      <input
        id={`${id}-keep`}
        type="checkbox"
        checked={keep}
        disabled={busy}
        aria-describedby={`${id}-help`}
        onChange={(event) => void choose(event.target.checked)}
      />
      <div className="keep-meeting-body">
        <label htmlFor={`${id}-keep`}>Include transcript and shown cues</label>
        <p id={`${id}-help`}>
          This session only. Excludes note reminders and Focus lines. Preview
          updates below; nothing saves until you choose a destination.
        </p>
        {keep && (
          <ExportItemPicker
            cues={cues}
            lines={lines}
            selection={picker}
            disabled={busy}
            embedded
            onChange={(next) => void updateSelection(next)}
          />
        )}
        {error && <p role="alert">{error}</p>}
      </div>
    </div>
  );
}
