import { useEffect, useState } from 'react';
import { desktop } from './bridge';
import { historyStatus, type HistoryAvailability } from './meetingHistory';

/** Whether meetings can be saved, read at launch and whenever `revision`
 * changes. Null until known, and always in the browser preview. */
export function useHistoryAvailability(revision: string) {
  const [availability, setAvailability] = useState<HistoryAvailability | null>(
    null,
  );
  useEffect(() => {
    if (!desktop) return;
    let current = true;
    historyStatus()
      .then((status) => {
        if (current) setAvailability(status?.availability ?? null);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [revision]);
  return availability;
}

/** A lab run saves nothing on purpose, so it is not one of these. */
export const cannotSave = (
  history: HistoryAvailability | null,
): history is 'newer' | 'unavailable' =>
  history === 'newer' || history === 'unavailable';

const LAB_RUN = 'Lab runs don’t read or save meetings.';

/** Beside Start, before a session. */
export function cannotSaveBeforeStart(history: HistoryAvailability | null) {
  const lost = 'export the transcript and notes after Stop or you lose them.';
  if (history === 'newer')
    return `A newer TalkQTE saved your meetings, so this version can’t save new ones. Open the newer one. If you start here, ${lost}`;
  if (history === 'unavailable')
    return `TalkQTE can’t save meetings: it can’t find its data folder. If you start now, ${lost}`;
  return null;
}

/** In the header while the session runs. */
export function cannotSaveWhileLive(history: HistoryAvailability | null) {
  return cannotSave(history)
    ? 'This meeting can’t be saved. After Stop, export the transcript and notes or you lose them.'
    : null;
}

/** In place of the ended session's "Not saved" line. The export leaves the
 * transcript out until the person includes it, so this names that choice. */
export function cannotSaveAfterStop(
  history: HistoryAvailability | null,
  hasTranscript: boolean,
) {
  if (!cannotSave(history)) return null;
  const how = hasTranscript
    ? 'export it with “Include transcript and shown cues” on.'
    : 'export your notes.';
  return `This meeting can’t be saved. Before you start another session, return home or quit, ${how}${
    history === 'newer' ? ' Then open the newer TalkQTE.' : ''
  }`;
}

/** The footer's words where nothing is saved, or null where meetings are. */
export function unsavedFooter(
  history: HistoryAvailability | null,
  when: 'ready' | 'live' | 'ended',
) {
  if (history === null || history === 'on') return null;
  if (when === 'ended')
    return 'In memory until you quit or start another session, unless you export it.';
  const start =
    when === 'live' ? 'In memory only.' : 'Notes stay until you quit.';
  if (history === 'labRun') return `${start} ${LAB_RUN}`;
  return when === 'live'
    ? `${start} Nothing is saved on Stop.`
    : `${start} Meetings aren’t saved on Stop.`;
}

/** Without a data folder, and in a lab run, a prepared meeting's notes, focus
 * and session type are held in memory only. */
export const preparedInMemory = (history: HistoryAvailability | null) =>
  history === 'unavailable' || history === 'labRun';
