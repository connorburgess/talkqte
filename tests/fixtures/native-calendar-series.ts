// Fictional stand-in for the native side of a series suggested by the
// calendar. Authored replies only, not a second implementation of the Rust
// rules: the test says which saved meetings the native side holds under one
// repeating event's fingerprint, and whether an existing series holds some of
// them; this answers the five commands from that. Which events share a
// fingerprint, the counting, the bounds and every removal are native and
// covered by the Rust tests. No calendar, event ID, fingerprint or account
// exists anywhere in this fixture, as none reaches the page in the app.
import './native-direct-calendar';
import type {} from './native-meeting-history';
import type { CalendarSeriesView } from '../../src/lib/calendarSeries';
import type { MeetingSeries } from '../../src/lib/meetingHistory';

type Call = { cmd: string; args: Record<string, unknown> };

declare global {
  interface Window {
    calendarSeriesTest: {
      /** The saved meetings the native side holds for one repeating event,
       * and the name it would give their series. */
      occurrences: (name: string, meetingIds: string[]) => void;
      /** The next meeting saved came from that event too, as when its
       * session was started from one of the event's occurrences. */
      nextSaveIsAnOccurrence: () => void;
      /** The person linked them earlier: later ones join when saved. */
      linkedAs: (series: MeetingSeries) => void;
      /** The meetings changed after the offer was shown. */
      refuseNext: () => void;
      failNextWrite: () => void;
      /** Whether the stand-in counts a session as live now. */
      live: () => boolean;
      enabled: () => boolean;
      state: () => { meetingIds: string[]; declined: boolean; linked: boolean };
      calls: () => Call[];
    };
  }
}

/** Off until the person turns it on; `series=on` opens as if they had. */
let enabled = new URLSearchParams(location.search).get('series') === 'on';
/** `series=unread` opens as if the saved answer could not be read at launch,
 * which is off; any answer, or Reset settings, ends that. */
let fileUnread =
  new URLSearchParams(location.search).get('series') === 'unread';
let answerUnread = fileUnread;
let name = '';
let meetingIds: string[] = [];
let declined = false;
let linked: MeetingSeries | null = null;
let joined: { meetingId: string; series: MeetingSeries } | null = null;
let armed = false;
let refuseNext = false;
let failNextWrite = false;
const calls: Call[] = [];

const internals = (
  window as unknown as {
    __TAURI_INTERNALS__: {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
    };
  }
).__TAURI_INTERNALS__;
const previous = internals.invoke.bind(internals);

/** As Rust's `live_session_open`: starting, running, paused or finishing. */
let starting = 0;
let finishing = 0;
function live() {
  const session = window.liveTest.session();
  return (
    starting > 0 ||
    finishing > 0 ||
    (!!session.live &&
      (session.status === 'running' || session.status === 'paused'))
  );
}
const DURING_A_CALL =
  'These meetings changed since this was shown. Open the meeting again.';

const forget = () => {
  meetingIds = [];
  declined = false;
  linked = null;
  joined = null;
  armed = false;
};

async function view(
  meetingId: string,
  afterStop: boolean,
): Promise<CalendarSeriesView | null> {
  if (!enabled || live()) return null;
  if (afterStop && joined?.meetingId === meetingId)
    return { joined: joined.series };
  if (declined || linked || !meetingIds.includes(meetingId)) return null;
  const saved = window.historyTest
    .meetings()
    .filter((meeting) => meetingIds.includes(meeting.id));
  if (saved.length < 2) return null;
  // The ended session asks for the second and the third occurrence only, and
  // only about the meeting it just saved.
  if (
    afterStop &&
    (saved.length > 3 ||
      saved.some(
        (meeting) =>
          meeting.id !== meetingId &&
          meeting.startedAtMs >
            saved.find((item) => item.id === meetingId)!.startedAtMs,
      ))
  )
    return null;
  const listing = (await previous('list_meeting_series')) as {
    series?: MeetingSeries[];
  } | null;
  const holding = (listing?.series ?? []).filter((series) =>
    series.meetingIds.some((id) => meetingIds.includes(id)),
  );
  if (holding.length > 1) return null;
  const [existing] = holding;
  const inSeries = existing
    ? saved.filter((meeting) => existing.meetingIds.includes(meeting.id)).length
    : 0;
  if (existing && inSeries === saved.length) return null;
  return {
    offer: {
      name: existing?.name ?? name,
      ...(existing ? { seriesId: existing.id } : {}),
      members: saved.map(({ id, revision }) => ({ id, revision })),
      otherStartedAtMs: saved
        .filter((meeting) => meeting.id !== meetingId)
        .map((meeting) => meeting.startedAtMs)
        .sort((a, b) => b - a),
      inSeries,
      thisInSeries: !!existing?.meetingIds.includes(meetingId),
    },
  };
}

/** What the native side does with the save, seen from the page: the first
 * read after Stop finds the meeting already recorded, or already joined. */
let saving: Promise<void> | null = null;
/** Every read waits for the one save: the page may ask twice at once. */
function recordSaved(meetingId: string) {
  return (saving ??= recordOnce(meetingId).finally(() => {
    saving = null;
  }));
}

async function recordOnce(meetingId: string) {
  if (!armed) return;
  armed = false;
  if (!enabled || declined) return;
  if (linked) {
    const series = (await previous('add_meetings_to_series', {
      seriesId: linked.id,
      members: [
        {
          id: meetingId,
          revision: window.historyTest
            .meetings()
            .find((meeting) => meeting.id === meetingId)!.revision,
        },
      ],
    })) as MeetingSeries;
    linked = series;
    joined = { meetingId, series };
  } else meetingIds = [...meetingIds, meetingId];
}

internals.invoke = async (cmd: string, args: Record<string, unknown> = {}) => {
  switch (cmd) {
    case 'calendar_series_state':
      calls.push({ cmd, args: structuredClone(args) });
      if (args.afterStop === true) await recordSaved(args.meetingId as string);
      return view(args.meetingId as string, args.afterStop === true);
    case 'accept_calendar_series': {
      calls.push({ cmd, args: structuredClone(args) });
      if (live()) throw DURING_A_CALL;
      if (refuseNext) {
        refuseNext = false;
        throw 'These meetings changed since this was shown. Open the meeting again.';
      }
      const held = (
        (await previous('list_meeting_series')) as { series: MeetingSeries[] }
      ).series.find((item) => item.id === args.seriesId);
      const series = (await (args.seriesId
        ? previous('add_meetings_to_series', {
            seriesId: args.seriesId,
            members: (args.members as { id: string }[]).filter(
              (member) => !held?.meetingIds.includes(member.id),
            ),
          })
        : previous('create_meeting_series', {
            name,
            members: args.members,
          }))) as MeetingSeries;
      linked = series;
      meetingIds = [];
      return series;
    }
    case 'decline_calendar_series':
      calls.push({ cmd, args: structuredClone(args) });
      if (live()) throw DURING_A_CALL;
      declined = true;
      meetingIds = [];
      return null;
    case 'suggest_calendar_series':
      calls.push({ cmd, args: structuredClone(args) });
      return enabled;
    case 'set_suggest_calendar_series':
      calls.push({ cmd, args: structuredClone(args) });
      if (failNextWrite) {
        failNextWrite = false;
        throw 'The fictional settings file could not be written.';
      }
      enabled = args.enabled === true;
      answerUnread = false;
      // Turning it off removes every record.
      if (!enabled) forget();
      return enabled;
    case 'reset_settings':
      // Back to undecided, which is off and keeps nothing.
      enabled = false;
      fileUnread = false;
      answerUnread = false;
      forget();
      return previous(cmd, args);
    case 'settings_status': {
      const status = (await previous(cmd, args)) as object;
      return {
        ...status,
        ...(fileUnread && { unread: 'some' }),
        ...(answerUnread && { seriesAnswerUnread: true }),
      };
    }
    case 'start_live_session': {
      starting += 1;
      try {
        return await previous(cmd, args);
      } finally {
        starting -= 1;
      }
    }
    case 'stop_live_session': {
      finishing += 1;
      try {
        return await previous(cmd, args);
      } finally {
        finishing -= 1;
      }
    }
    case 'unlink_meeting_from_series': {
      const result = await previous(cmd, args);
      if (joined?.meetingId === args.meetingId) joined = null;
      return result;
    }
    default:
      return previous(cmd, args);
  }
};

window.calendarSeriesTest = {
  occurrences: (value, ids) => {
    name = value;
    meetingIds = [...ids];
    declined = false;
  },
  nextSaveIsAnOccurrence: () => {
    armed = true;
  },
  linkedAs: (series) => {
    linked = structuredClone(series);
    meetingIds = [];
  },
  refuseNext: () => {
    refuseNext = true;
  },
  failNextWrite: () => {
    failNextWrite = true;
  },
  live,
  enabled: () => enabled,
  state: () => ({ meetingIds: [...meetingIds], declined, linked: !!linked }),
  calls: () => structuredClone(calls),
};
