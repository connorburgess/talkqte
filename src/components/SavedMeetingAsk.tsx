import type { KeptMeeting } from '../lib/meetingHistory';
import { MeetingAsk } from './MeetingAsk';

/** The saved ID/revision owns the citation namespace. Never map an old answer
 * into a newly edited meeting, even if its positional line happens to exist. */
export function SavedMeetingAsk({
  meeting,
  onCitation,
  onViewTranscript,
  onWriteNotes,
}: {
  meeting: KeptMeeting;
  onCitation: (index: number) => void;
  onViewTranscript: () => void;
  onWriteNotes?: () => void;
}) {
  return (
    <MeetingAsk
      key={`${meeting.id}-${meeting.revision}`}
      savedMeeting={meeting}
      onCitation={(id) => {
        const match = /^saved-line-(\d+)$/.exec(id);
        if (match) onCitation(Number(match[1]));
      }}
      onViewTranscript={onViewTranscript}
      onWriteNotes={onWriteNotes}
    />
  );
}
