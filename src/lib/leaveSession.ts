import type { HistoryStatus } from './meetingHistory';
import type { MeetingNotesPhase } from './meetingNotes';

export interface LeaveQuestion {
  title: string;
  detail: string;
  /** The label of the button that leaves without saving. */
  discard: string;
  /** Whether Save & return home is offered. */
  save: boolean;
}

/** What leaving the ended session would lose, for the question that asks
 * first. Whether the meeting is saved decides the text: an unsaved one is
 * deleted, whatever its meeting notes are doing. */
export function leaveQuestion(
  to: 'home' | 'newSession',
  history: Pick<HistoryStatus, 'kept' | 'updatesSaved'> | null,
  meetingNotes: MeetingNotesPhase | undefined,
): LeaveQuestion {
  const starting = to === 'newSession';
  const leaving = starting
    ? 'Starting another session'
    : 'Returning to Notebook home';
  const question = {
    title: starting ? 'Start another session?' : 'Return to Notebook home?',
    discard: starting ? 'Discard & start' : 'Discard & return home',
    save: false,
  };
  const draft = meetingNotes === 'draft';
  const writing = meetingNotes === 'writing';
  const kept = history?.kept;
  if (!kept) {
    const resumed = !!history?.updatesSaved;
    return {
      ...question,
      discard: resumed ? 'Discard changes' : question.discard,
      detail: [
        resumed
          ? 'The resumed part hasn’t been saved.'
          : 'This session hasn’t been saved to Meetings.',
        `${leaving} deletes its transcript, notes${draft ? ', draft meeting notes' : ''} and any audio${writing ? ', and stops the meeting notes being written' : ''}.`,
        ...(resumed ? ['The saved meeting stays.'] : []),
      ].join(' '),
    };
  }
  if (draft || writing) {
    const lost = draft
      ? `deletes the draft meeting notes${kept.changed ? ' and your changes since the save' : ''}`
      : `stops the meeting notes being written${kept.changed ? ' and discards your changes since the save' : ''}`;
    return {
      ...question,
      detail: `${leaving} ${lost}. The saved meeting stays.`,
    };
  }
  if (kept.changed && !starting)
    return {
      title: 'Save changes before returning to Notebook?',
      detail:
        'Changes can include updated topics, notes or transcript edits. Discarding changes leaves the saved meeting as it is.',
      discard: 'Discard changes',
      save: true,
    };
  // It was saved while the question was open.
  return {
    ...question,
    detail: 'This session is saved in Meetings.',
    discard: starting ? 'Start session' : 'Return home',
  };
}
