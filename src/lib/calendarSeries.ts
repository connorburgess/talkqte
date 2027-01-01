import { invoke } from '@tauri-apps/api/core';
import { desktop } from './bridge';
import type { MeetingRef, MeetingSeries } from './meetingHistory';

/** An offer to link saved meetings that came from the same repeating Google
 * Calendar event. Rust decides it; the page gets saved-meeting IDs, dates and
 * a series name, never anything from the calendar. */
export interface CalendarSeriesOffer {
  /** The name the new series would get, or the existing series' name. */
  name: string;
  /** The existing series one press adds to; absent for a new series. */
  seriesId?: string;
  /** Sent back with the press, which is refused if any of it changed. */
  members: MeetingRef[];
  /** When the other meetings of the event started, newest first. */
  otherStartedAtMs: number[];
  /** How many of the meetings the existing series already holds. */
  inSeries: number;
  thisInSeries: boolean;
}

export interface CalendarSeriesView {
  offer?: CalendarSeriesOffer;
  /** The series this meeting joined when it was saved, after an earlier yes.
   * Only on the ended session. */
  joined?: MeetingSeries;
}

/** What to show for a saved meeting. Nothing in the browser preview, during
 * a live session, or when the read fails. */
export async function readCalendarSeries(
  meetingId: string,
  afterStop: boolean,
): Promise<CalendarSeriesView> {
  if (!desktop) return {};
  try {
    const view = await invoke<CalendarSeriesView | null>(
      'calendar_series_state',
      { meetingId, afterStop },
    );
    return view ?? {};
  } catch {
    return {};
  }
}

/** **Link meetings** or **Add to series**. */
export function acceptCalendarSeries(
  meetingId: string,
  offer: CalendarSeriesOffer,
) {
  return invoke<MeetingSeries>('accept_calendar_series', {
    meetingId,
    members: offer.members,
    seriesId: offer.seriesId ?? null,
  });
}

/** **Not a series**. */
export function declineCalendarSeries(meetingId: string) {
  return invoke<void>('decline_calendar_series', { meetingId });
}

/** Whether TalkQTE offers a series for repeating Google Calendar meetings.
 * Off until turned on; null in the browser preview, which has no such setting.
 * Rejects when it could not be read: every desktop build has it. */
export async function readSuggestCalendarSeries(): Promise<boolean | null> {
  if (!desktop) return null;
  const value = await invoke<unknown>('suggest_calendar_series');
  if (typeof value !== 'boolean') throw new Error('not read');
  return value;
}

/** Turning it off also removes every fingerprint. */
export function setSuggestCalendarSeries(enabled: boolean) {
  return invoke<boolean>('set_suggest_calendar_series', { enabled });
}

/** As the meeting's header beside it writes its date: short month, year. */
const day = (startedAtMs: number) =>
  new Date(startedAtMs).toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  });

const meetings = (count: number) =>
  count === 1 ? '1 meeting' : `${count} meetings`;

/** The offer's sentences: what the meetings have in common, and what one
 * press does, including for later meetings. */
export function offerText(offer: CalendarSeriesOffer): string {
  const others = offer.otherStartedAtMs.length;
  if (!offer.seriesId) {
    const with_ =
      others === 1
        ? `the one on ${day(offer.otherStartedAtMs[0])}`
        : `${others} others`;
    return `This meeting and ${with_} came from the same repeating calendar event. Link them to see what was left open last time. Later meetings from this event join when they are saved.`;
  }
  const toAdd = offer.members.length - offer.inSeries;
  if (offer.thisInSeries)
    return `${toAdd === 1 ? '1 other meeting' : `${toAdd} other meetings`} from the same repeating calendar event ${toAdd === 1 ? 'is' : 'are'} not in your series ${offer.name}. Add ${toAdd === 1 ? 'it' : 'them'}, and later ones when they are saved.`;
  const also = toAdd - 1;
  const subject =
    also === 0
      ? 'This meeting'
      : `This meeting and ${also === 1 ? '1 other' : `${also} others`}`;
  return `${subject} came from the same repeating calendar event as ${meetings(offer.inSeries)} in your series ${offer.name}. Add ${also === 0 ? 'it' : 'them'}, and later ones when they are saved.`;
}
