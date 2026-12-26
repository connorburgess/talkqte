import { useRef } from 'react';
import type { KeptMeeting } from '../lib/meetingHistory';
import { MeetingAsk } from './MeetingAsk';

/** The saved ID/revision owns the citation namespace. Never map an old answer
 * into a newly edited meeting, even if its positional line happens to exist. */
export function SavedMeetingAsk({
  meeting,
  screensRemovedAt,
  onCitation,
  onViewTranscript,
  onWriteNotes,
}: {
  meeting: KeptMeeting;
  /** The revision that removing a screen here made. What was typed for the
   * one before it is kept. */
  screensRemovedAt?: number;
  onCitation: (index: number) => void;
  onViewTranscript: () => void;
  onWriteNotes?: () => void;
}) {
  const draft = useRef({ question: '', out: false });
  return (
    <MeetingAsk
      key={`${meeting.id}-${meeting.revision}`}
      savedMeeting={meeting}
      screens={meeting.screens ?? []}
      draft={draft}
      keepDraft={screensRemovedAt === meeting.revision}
      onCitation={(id) => {
        const match = /^saved-line-(\d+)$/.exec(id);
        if (match) onCitation(Number(match[1]));
      }}
      onViewTranscript={onViewTranscript}
      onWriteNotes={onWriteNotes}
    />
  );
}
