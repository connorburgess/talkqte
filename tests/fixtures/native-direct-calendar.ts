// Fictional direct Google Calendar & Microsoft Outlook host fixture for browser
// tests. Wraps native-microphone (which itself composes native-calendar-agenda)
// and intercepts strictly the 6 direct_calendar_* IPC commands plus
// `direct-calendar:changed` events. Never touches real OAuth, Google, or Microsoft.
import './native-microphone';
import { emit } from '@tauri-apps/api/event';
import type {
  DirectCalendarAccount,
  DirectCalendarEvent,
  DirectCalendarProvider,
  DirectCalendarStatus,
} from '../../src/lib/directCalendar';

declare global {
  interface Window {
    directCalendarTest?: {
      status: () => DirectCalendarStatus;
      calls: () => { cmd: string; args: Record<string, unknown> }[];
      completePendingConnect: (
        provider?: DirectCalendarProvider,
      ) => Promise<void>;
      pushStatus: (next: DirectCalendarStatus) => Promise<void>;
      setNextDisconnectFails: (fail: boolean) => void;
      holdNextSync: () => void;
      releaseHeldSync: () => void;
      holdSyncForAccount: (accountId: string) => void;
      releaseHeldSyncForAccount: (accountId: string) => void;
    };
  }
}

function localIso(date: Date): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, '0');
  const d = String(date.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

function addIsoDays(iso: string, delta: number): string {
  const [y, m, d] = iso.split('-').map(Number);
  const dt = new Date(Date.UTC(y, m - 1, d + delta));
  return `${dt.getUTCFullYear()}-${String(dt.getUTCMonth() + 1).padStart(2, '0')}-${String(dt.getUTCDate()).padStart(2, '0')}`;
}

function isoDateTimeLocal(iso: string, hour: number, minute: number): string {
  const [y, m, d] = iso.split('-').map(Number);
  return new Date(y, m - 1, d, hour, minute, 0).toISOString();
}

const today = localIso(new Date());
const tomorrow = addIsoDays(today, 1);
const dayAfterTomorrow = addIsoDays(today, 2);

const LIMITS = {
  maxAccounts: 8,
  maxCalendars: 100,
  maxSelectedCalendars: 10,
  maxEvents: 5000,
  windowDays: 31,
};

const FICTIONAL_GOOGLE_WORK_ACCOUNT: DirectCalendarAccount = {
  id: 'acc-google-work',
  provider: 'google',
  label: 'alex@northwind.example',
  calendars: [
    { id: 'g-primary', name: 'Primary', selected: true },
    { id: 'g-launches', name: 'Product Launches', selected: true },
    { id: 'g-team-pto', name: 'Team PTO', selected: false },
  ],
  state: 'ready',
  lastSyncedAt: Date.now() - 4 * 60 * 1000,
  lastIssue: null,
  resultsLimited: false,
  autoSyncEnabled: false,
  nextSyncAt: null,
  waitUntil: null,
  calendarsNotLoaded: 0,
};

const FICTIONAL_GOOGLE_PERSONAL_ACCOUNT: DirectCalendarAccount = {
  id: 'acc-google-personal',
  provider: 'google',
  label: 'alex.studio@harbor.example',
  calendars: [
    { id: 'gp-main', name: 'Harbor Studio', selected: true },
    { id: 'gp-hold', name: 'Personal Holds', selected: false },
  ],
  state: 'ready',
  lastSyncedAt: Date.now() - 8 * 60 * 1000,
  lastIssue: null,
  resultsLimited: false,
  autoSyncEnabled: false,
  nextSyncAt: null,
  waitUntil: null,
  calendarsNotLoaded: 0,
};

const FICTIONAL_MICROSOFT_ACCOUNT: DirectCalendarAccount = {
  id: 'acc-ms-work',
  provider: 'microsoft',
  label: 'alex@solstice-ops.example',
  calendars: [
    { id: 'ms-main', name: 'Calendar', selected: true },
    { id: 'ms-board', name: 'Board & Reviews', selected: true },
    { id: 'ms-travel', name: 'Travel', selected: false },
  ],
  state: 'ready',
  lastSyncedAt: Date.now() - 6 * 60 * 1000,
  lastIssue: null,
  resultsLimited: false,
  autoSyncEnabled: false,
  nextSyncAt: null,
  waitUntil: null,
  calendarsNotLoaded: 0,
};

const FICTIONAL_EVENTS: DirectCalendarEvent[] = [
  {
    accountId: 'acc-google-work',
    provider: 'google',
    calendarId: 'g-primary',
    id: 'evt-g-design-sync',
    title: 'Northwind Q4 launch readiness',
    start: { dateTime: isoDateTimeLocal(today, 10, 0) },
    end: { dateTime: isoDateTimeLocal(today, 10, 45) },
    meetingUrl: 'https://meet.google.com/abc-defg-hij',
  },
  {
    accountId: 'acc-google-work',
    provider: 'google',
    calendarId: 'g-launches',
    id: 'evt-g-allday-freeze',
    title: 'Harbor release freeze',
    start: { date: today },
    end: { date: tomorrow }, // exclusive per Google Calendar API
    meetingUrl: null,
  },
  {
    accountId: 'acc-microsoft-placeholder',
    provider: 'microsoft',
    calendarId: 'ms-main',
    id: 'evt-should-filter',
    title: 'Unmatched account event',
    start: { dateTime: isoDateTimeLocal(today, 12, 0) },
    end: { dateTime: isoDateTimeLocal(today, 12, 30) },
    meetingUrl: null,
  },
  {
    accountId: 'acc-ms-work',
    provider: 'microsoft',
    calendarId: 'ms-main',
    id: 'evt-ms-ops-review',
    title: 'Solstice partner architecture review',
    start: { dateTime: isoDateTimeLocal(today, 14, 30) },
    end: { dateTime: isoDateTimeLocal(today, 15, 15) },
    meetingUrl: 'https://teams.microsoft.com/l/meetup-join/fictional',
  },
  {
    accountId: 'acc-ms-work',
    provider: 'microsoft',
    calendarId: 'ms-board',
    id: 'evt-ms-tomorrow-brief',
    title: 'Quarterly board materials check',
    start: { dateTime: isoDateTimeLocal(tomorrow, 9, 30) },
    end: { dateTime: isoDateTimeLocal(tomorrow, 10, 15) },
    meetingUrl: 'https://teams.microsoft.com/l/meetup-join/fictional-2',
  },
  {
    accountId: 'acc-ms-work',
    provider: 'microsoft',
    calendarId: 'ms-travel',
    id: 'evt-ms-unselected',
    title: 'Flight to Harbor Summit (unselected)',
    start: { date: tomorrow },
    end: { date: dayAfterTomorrow },
    meetingUrl: null,
  },
  {
    accountId: 'acc-google-personal',
    provider: 'google',
    calendarId: 'gp-main',
    id: 'evt-gp-studio',
    title: 'Harbor Studio mentorship chat',
    start: { dateTime: isoDateTimeLocal(today, 16, 0) },
    end: { dateTime: isoDateTimeLocal(today, 16, 30) },
    meetingUrl: 'https://meet.google.com/xyz-uvwx-rst',
  },
];

/** Error::RateLimited in src-tauri/src/direct_calendar/mod.rs. */
const WAIT_MESSAGE =
  'The calendar provider asked TalkQTE to wait before trying again.';

/** Error::Storage in the same file. */
const STORAGE_MESSAGE =
  'Calendar settings could not be saved. Check local storage and retry.';

/** Error::Limit in the same file. */
const LIMIT_MESSAGE =
  "Calendar results exceeded this connection's limits. Narrow the calendar selection.";

const HOST_LIFETIME = 'host-run-fictional-1';

function makeInitialStatus(): DirectCalendarStatus {
  const params = new URLSearchParams(location.search);
  const mode = params.get('dcMode') ?? 'unconfigured';

  if (mode === 'unconfigured') {
    return {
      lifetime: HOST_LIFETIME,
      revision: 1,
      providers: [
        { provider: 'google', configured: false },
        { provider: 'microsoft', configured: false },
      ],
      accounts: [],
      events: [],
      connecting: false,
      connectingProvider: null,
      limits: { ...LIMITS },
    };
  }

  if (mode === 'readyEmpty') {
    return {
      lifetime: HOST_LIFETIME,
      revision: 1,
      providers: [
        { provider: 'google', configured: true },
        { provider: 'microsoft', configured: true },
      ],
      accounts: [],
      events: [],
      connecting: false,
      connectingProvider: null,
      limits: { ...LIMITS },
    };
  }

  // The owner's alpha state: Google sign-in configured, Outlook not.
  if (mode === 'googleOnly') {
    return {
      lifetime: HOST_LIFETIME,
      revision: 1,
      providers: [
        { provider: 'google', configured: true },
        { provider: 'microsoft', configured: false },
      ],
      accounts: [],
      events: [],
      connecting: false,
      connectingProvider: null,
      limits: { ...LIMITS },
    };
  }

  if (mode === 'cap10') {
    const cals = Array.from({ length: 12 }, (_, i) => ({
      id: `cap-cal-${i + 1}`,
      name: `Fictional Calendar ${i + 1}`,
      selected: i < 10,
    }));
    return {
      lifetime: HOST_LIFETIME,
      revision: 1,
      providers: [
        { provider: 'google', configured: true },
        { provider: 'microsoft', configured: true },
      ],
      accounts: [
        {
          id: 'acc-cap-google',
          provider: 'google',
          label: 'caps@northwind.example',
          calendars: cals,
          state: 'ready',
          lastSyncedAt: Date.now() - 2 * 60 * 1000,
          lastIssue: null,
          resultsLimited: false,
          autoSyncEnabled: false,
          nextSyncAt: null,
          waitUntil: null,
          calendarsNotLoaded: 0,
        },
      ],
      events: [],
      connecting: false,
      connectingProvider: null,
      limits: { ...LIMITS },
    };
  }

  if (mode === 'collision') {
    // Exercises collision-free directOccurrenceKey (opaque IDs with colons) and
    // fail-closed mergeAgendaEvents filtering (missing account, provider mismatch,
    // removed calendar, unselected calendar, and disconnectFailed account).
    return {
      lifetime: HOST_LIFETIME,
      revision: 1,
      providers: [
        { provider: 'google', configured: true },
        { provider: 'microsoft', configured: true },
      ],
      accounts: [
        {
          id: 'acc-colon',
          provider: 'google',
          label: 'colon@northwind.example',
          calendars: [
            { id: 'cal:a', name: 'Colon Cal A', selected: true },
            { id: 'cal', name: 'Colon Cal Base', selected: true },
            { id: 'cal-off', name: 'Unselected Cal', selected: false },
          ],
          state: 'ready',
          lastSyncedAt: Date.now() - 60_000,
          lastIssue: null,
          resultsLimited: false,
          autoSyncEnabled: false,
          nextSyncAt: null,
          waitUntil: null,
          calendarsNotLoaded: 0,
        },
        {
          id: 'acc-failed-disc',
          provider: 'microsoft',
          label: 'failed@solstice-ops.example',
          calendars: [
            { id: 'ms-c1', name: 'Failed Disconnect Cal', selected: true },
          ],
          state: 'disconnectFailed',
          lastSyncedAt: Date.now() - 60_000,
          lastIssue: 'Could not remove stored credentials.',
          resultsLimited: false,
          autoSyncEnabled: false,
          nextSyncAt: null,
          waitUntil: null,
          calendarsNotLoaded: 0,
        },
      ],
      events: [
        {
          accountId: 'acc-colon',
          provider: 'google',
          calendarId: 'cal:a',
          id: 'evt',
          title: 'Colon collision event A',
          start: { dateTime: isoDateTimeLocal(today, 9, 0) },
          end: { dateTime: isoDateTimeLocal(today, 9, 30) },
          meetingUrl: null,
        },
        {
          accountId: 'acc-colon',
          provider: 'google',
          calendarId: 'cal',
          id: 'a:evt',
          title: 'Colon collision event B',
          start: { dateTime: isoDateTimeLocal(today, 10, 0) },
          end: { dateTime: isoDateTimeLocal(today, 10, 30) },
          meetingUrl: null,
        },
        // Must be filtered out: absent account
        {
          accountId: 'acc-removed',
          provider: 'google',
          calendarId: 'cal:a',
          id: 'evt-orphan-account',
          title: 'Leaked absent-account event',
          start: { dateTime: isoDateTimeLocal(today, 11, 0) },
          end: { dateTime: isoDateTimeLocal(today, 11, 30) },
          meetingUrl: null,
        },
        // Must be filtered out: provider mismatch on existing account
        {
          accountId: 'acc-colon',
          provider: 'microsoft',
          calendarId: 'cal:a',
          id: 'evt-wrong-provider',
          title: 'Leaked mismatched-provider event',
          start: { dateTime: isoDateTimeLocal(today, 12, 0) },
          end: { dateTime: isoDateTimeLocal(today, 12, 30) },
          meetingUrl: null,
        },
        // Must be filtered out: removed calendar not in account.calendars
        {
          accountId: 'acc-colon',
          provider: 'google',
          calendarId: 'cal-deleted',
          id: 'evt-removed-cal',
          title: 'Leaked removed-calendar event',
          start: { dateTime: isoDateTimeLocal(today, 13, 0) },
          end: { dateTime: isoDateTimeLocal(today, 13, 30) },
          meetingUrl: null,
        },
        // Must be filtered out: unselected calendar
        {
          accountId: 'acc-colon',
          provider: 'google',
          calendarId: 'cal-off',
          id: 'evt-unselected-cal',
          title: 'Leaked unselected-calendar event',
          start: { dateTime: isoDateTimeLocal(today, 14, 0) },
          end: { dateTime: isoDateTimeLocal(today, 14, 30) },
          meetingUrl: null,
        },
        // Must be filtered out: disconnectFailed account
        {
          accountId: 'acc-failed-disc',
          provider: 'microsoft',
          calendarId: 'ms-c1',
          id: 'evt-disconnect-failed',
          title: 'Leaked disconnect-failed event',
          start: { dateTime: isoDateTimeLocal(today, 15, 0) },
          end: { dateTime: isoDateTimeLocal(today, 15, 30) },
          meetingUrl: null,
        },
      ],
      connecting: false,
      connectingProvider: null,
      limits: { ...LIMITS },
    };
  }

  if (mode === 'issues') {
    return {
      lifetime: HOST_LIFETIME,
      revision: 1,
      providers: [
        { provider: 'google', configured: true },
        { provider: 'microsoft', configured: true },
      ],
      accounts: [
        {
          ...structuredClone(FICTIONAL_GOOGLE_WORK_ACCOUNT),
          state: 'stale',
          resultsLimited: true,
          nextSyncAt: Date.now() + 12 * 60 * 1000,
          waitUntil: null,
          calendarsNotLoaded: 0,
          lastIssue:
            'Calendar "Product Launches" exceeded 5,000 events in the 31-day window; update refused and prior cached schedule retained.',
        },
        {
          ...structuredClone(FICTIONAL_MICROSOFT_ACCOUNT),
          state: 'reconnectRequired',
          lastIssue:
            'Microsoft refresh token expired. Reconnect alex@solstice-ops.example to resume syncing.',
        },
        {
          ...structuredClone(FICTIONAL_GOOGLE_PERSONAL_ACCOUNT),
          state: 'disconnectFailed',
          lastIssue:
            'Could not remove stored macOS Keychain token. Retry disconnect.',
        },
      ],
      events: FICTIONAL_EVENTS.filter((e) => e.accountId === 'acc-google-work'),
      connecting: false,
      connectingProvider: null,
      limits: { ...LIMITS },
    };
  }

  // Google asked TalkQTE to wait. `waiting`: refused after an earlier sync,
  // with a wait shorter than the five-minute schedule. `waitingRestart`: the
  // same wait after a restart, when the host has the saved deadline but no
  // events, sync time or issue. `dcWaitSeconds` sets the wait; `dcAlso` adds
  // a healthy Outlook account (`microsoft`) or a second Google account, which
  // shares Google's wait (`google`).
  if (mode === 'waiting' || mode === 'waitingRestart') {
    const restarted = mode === 'waitingRestart';
    const waitUntil =
      Date.now() + Number(params.get('dcWaitSeconds') ?? 90) * 1000;
    const accounts: DirectCalendarAccount[] = [
      {
        ...structuredClone(FICTIONAL_GOOGLE_WORK_ACCOUNT),
        state: 'stale',
        lastSyncedAt: restarted ? null : Date.now() - 6 * 60 * 1000,
        lastIssue: restarted ? null : WAIT_MESSAGE,
        autoSyncEnabled: true,
        nextSyncAt: restarted
          ? waitUntil
          : Math.max(waitUntil, Date.now() + 5 * 60 * 1000),
        waitUntil,
      },
    ];
    const also = params.get('dcAlso');
    if (also === 'microsoft')
      accounts.push(structuredClone(FICTIONAL_MICROSOFT_ACCOUNT));
    if (also === 'google')
      accounts.push({
        ...structuredClone(FICTIONAL_GOOGLE_PERSONAL_ACCOUNT),
        state: restarted ? 'stale' : 'ready',
        lastSyncedAt: restarted ? null : Date.now() - 60_000,
        waitUntil,
      });
    return {
      lifetime: HOST_LIFETIME,
      revision: 1,
      providers: [
        { provider: 'google', configured: true },
        { provider: 'microsoft', configured: also === 'microsoft' },
      ],
      accounts,
      events: restarted ? [] : filterEventsForAccounts(accounts),
      connecting: false,
      connectingProvider: null,
      limits: { ...LIMITS },
    };
  }

  // mode === 'connected' (multi-account Google + Microsoft)
  const accounts = [
    structuredClone(FICTIONAL_GOOGLE_WORK_ACCOUNT),
    structuredClone(FICTIONAL_MICROSOFT_ACCOUNT),
  ];
  return {
    lifetime: HOST_LIFETIME,
    revision: 1,
    providers: [
      { provider: 'google', configured: true },
      { provider: 'microsoft', configured: true },
    ],
    accounts,
    events: filterEventsForAccounts(accounts),
    connecting: false,
    connectingProvider: null,
    limits: { ...LIMITS },
  };
}

function filterEventsForAccounts(
  accounts: DirectCalendarAccount[],
): DirectCalendarEvent[] {
  const selectedPairs = new Set<string>();
  for (const account of accounts) {
    for (const cal of account.calendars) {
      if (cal.selected) selectedPairs.add(`${account.id}:${cal.id}`);
    }
  }
  return FICTIONAL_EVENTS.filter((event) =>
    selectedPairs.has(`${event.accountId}:${event.calendarId}`),
  );
}

/** `dcConfigured=google`, `none` or `google,microsoft` overrides which
 * providers the fictional build has a client ID for; `dcAccountState` sets
 * every stored account's state; `dcNoneTicked=true` unticks every calendar. */
function withOverrides(base: DirectCalendarStatus): DirectCalendarStatus {
  const params = new URLSearchParams(location.search);
  const configured = params.get('dcConfigured');
  const accountState = params.get('dcAccountState');
  let next = base;
  if (params.get('dcNoneTicked') === 'true') {
    for (const account of next.accounts)
      for (const calendar of account.calendars) calendar.selected = false;
    next.events = [];
  }
  // With `dcMode=issues`: the limit was reached before anything loaded.
  if (params.get('dcNoneLoaded') === 'true') {
    for (const account of next.accounts) {
      account.lastSyncedAt = null;
      if (account.resultsLimited) account.lastIssue = LIMIT_MESSAGE;
    }
    next.events = [];
  }
  if (configured !== null) {
    const on = new Set(configured.split(','));
    next = {
      ...next,
      providers: next.providers.map((entry) => ({
        ...entry,
        configured: on.has(entry.provider),
      })),
    };
  }
  if (accountState !== null) {
    next = {
      ...next,
      accounts: next.accounts.map((account) => ({
        ...account,
        state: accountState as DirectCalendarAccount['state'],
      })),
    };
  }
  return next;
}

/** Like the host's copies: the ticked calendars each account has loaded. */
const loaded = new Map<string, Set<string>>();
function markLoaded(account: DirectCalendarAccount) {
  loaded.set(
    account.id,
    new Set(account.calendars.filter((c) => c.selected).map((c) => c.id)),
  );
}
function withNotLoaded(next: DirectCalendarStatus): DirectCalendarStatus {
  for (const account of next.accounts) {
    if (!loaded.has(account.id)) markLoaded(account);
    account.calendarsNotLoaded = account.calendars.filter(
      (c) => c.selected && !loaded.get(account.id)!.has(c.id),
    ).length;
  }
  return next;
}

const initial = withOverrides(makeInitialStatus());
for (const account of initial.accounts)
  if (account.lastSyncedAt === null) loaded.set(account.id, new Set());
let status: DirectCalendarStatus = withNotLoaded(initial);
let refusedOnce = false;
let limitedOnce = false;
let disconnectShouldFail = false;
let holdNextSyncFlag = false;
let heldSyncRelease: (() => void) | null = null;
const heldSyncAccounts = new Set<string>();
const heldSyncResolvers = new Map<string, () => void>();
let pendingConnectResolve: ((value: DirectCalendarStatus) => void) | null =
  null;
const calls: { cmd: string; args: Record<string, unknown> }[] = [];

async function publishStatus(
  next: Omit<DirectCalendarStatus, 'revision' | 'lifetime'> & {
    revision?: number;
    lifetime?: string;
  },
): Promise<DirectCalendarStatus> {
  const nextRevision = status.revision + 1;
  status = withNotLoaded(
    structuredClone({
      ...next,
      lifetime: next.lifetime ?? status.lifetime,
      revision: nextRevision,
    }),
  );
  const copy = structuredClone(status);
  await emit('direct-calendar:changed', copy);
  return copy;
}

/** Like the host: no request during a wait. `dcSyncLimited=true` has the
 * provider ask for one on the first sync. */
async function refusedByWait(accountId: string): Promise<boolean> {
  const params = new URLSearchParams(location.search);
  if (!limitedOnce && params.get('dcSyncLimited') === 'true') {
    limitedOnce = true;
    const provider = status.accounts.find((a) => a.id === accountId)?.provider;
    await publishStatus({
      ...status,
      accounts: status.accounts.map((account) => ({
        ...account,
        ...(account.id === accountId
          ? { state: 'stale' as const, lastIssue: WAIT_MESSAGE }
          : {}),
        ...(account.provider === provider
          ? { waitUntil: Date.now() + 90_000 }
          : {}),
      })),
    });
  }
  const wait = status.accounts.find((a) => a.id === accountId)?.waitUntil;
  return wait != null && wait > Date.now();
}

const tauriInternals = (
  window as unknown as {
    __TAURI_INTERNALS__: {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
    };
  }
).__TAURI_INTERNALS__;

const previousInvoke = tauriInternals.invoke.bind(tauriInternals);

tauriInternals.invoke = async (
  cmd: string,
  args: Record<string, unknown> = {},
) => {
  // Join: like the native command, the link comes from the synced events
  // and must be on an allowed meeting host; nothing is opened in tests.
  if (cmd === 'open_meeting_link') {
    calls.push({ cmd, args: structuredClone(args) });
    const event = status.events.find(
      (e) =>
        e.provider === args.provider &&
        e.accountId === args.accountId &&
        e.calendarId === args.calendarId &&
        e.id === args.eventId,
    );
    const host = event?.meetingUrl ? new URL(event.meetingUrl).host : '';
    if (
      ![
        'meet.google.com',
        'teams.microsoft.com',
        'teams.live.com',
        'zoom.us',
      ].includes(host)
    )
      throw 'This meeting has no link TalkQTE can open.';
    return null;
  }
  if (
    cmd === 'select_prepared_meeting' ||
    cmd === 'unselect_prepared_meeting'
  ) {
    calls.push({ cmd, args: structuredClone(args) });
    return previousInvoke(cmd, args);
  }
  if (!cmd.startsWith('direct_calendar_')) {
    return previousInvoke(cmd, args);
  }
  calls.push({ cmd, args: structuredClone(args) });

  switch (cmd) {
    case 'direct_calendar_status':
      // `dcStatusFails=true`: no status can be read once a sync is refused.
      if (
        limitedOnce &&
        new URLSearchParams(location.search).get('dcStatusFails') === 'true'
      )
        throw new Error('Fictional status failure.');
      return structuredClone(status);

    case 'direct_calendar_connect': {
      const provider = args.provider as DirectCalendarProvider;
      const params = new URLSearchParams(location.search);
      const holdConnect = params.get('dcHoldConnect') === 'true';

      const providerInfo = status.providers.find(
        (p) => p.provider === provider,
      );
      if (!providerInfo?.configured) {
        throw new Error(
          "Signing in to this calendar isn't available in this version of TalkQTE yet.",
        );
      }

      // `dcConnectRefusal=once`: the first sign-in ends with the message the
      // host gives when Google's token endpoint answers 400
      // {"error":"invalid_request","error_description":"client_secret is missing."}.
      if (params.get('dcConnectRefusal') === 'once' && !refusedOnce) {
        refusedOnce = true;
        throw new Error(
          'Google refused the sign-in: this version of TalkQTE is missing the client secret Google needs (invalid_request). Nothing was connected; a TalkQTE update fixes this.',
        );
      }

      if (holdConnect) {
        await publishStatus({
          ...status,
          connecting: true,
          connectingProvider: provider,
        });
        return new Promise<DirectCalendarStatus>((resolve) => {
          pendingConnectResolve = resolve;
        });
      }

      // Reconnect existing reconnectRequired account for same provider if present,
      // preserving explicit calendar selection and leaving new calendars unselected.
      const existingReconnect = status.accounts.find(
        (a) => a.provider === provider && a.state === 'reconnectRequired',
      );
      let nextAccounts: DirectCalendarAccount[];
      if (existingReconnect) {
        nextAccounts = status.accounts.map((account) =>
          account.id === existingReconnect.id
            ? {
                ...account,
                state: 'ready',
                lastSyncedAt: Date.now(),
                lastIssue: null,
                resultsLimited: false,
                calendars: [
                  ...account.calendars,
                  ...(account.calendars.some((c) => c.id === 'ms-new-shared')
                    ? []
                    : [
                        {
                          id: 'ms-new-shared',
                          name: 'Shared Operations (new)',
                          selected: false,
                        },
                      ]),
                ],
              }
            : account,
        );
      } else if (provider === 'google') {
        const hasWork = status.accounts.some(
          (a) => a.id === FICTIONAL_GOOGLE_WORK_ACCOUNT.id,
        );
        const nextAcc = hasWork
          ? structuredClone(FICTIONAL_GOOGLE_PERSONAL_ACCOUNT)
          : structuredClone(FICTIONAL_GOOGLE_WORK_ACCOUNT);
        nextAccounts = [...status.accounts, nextAcc];
      } else {
        const nextAcc = structuredClone(FICTIONAL_MICROSOFT_ACCOUNT);
        nextAccounts = [...status.accounts, nextAcc];
      }

      return publishStatus({
        ...status,
        accounts: nextAccounts,
        events: filterEventsForAccounts(nextAccounts),
        connecting: false,
        connectingProvider: null,
      });
    }

    case 'direct_calendar_cancel_connect': {
      const next = await publishStatus({
        ...status,
        connecting: false,
        connectingProvider: null,
      });
      if (pendingConnectResolve) {
        const resolve = pendingConnectResolve;
        pendingConnectResolve = null;
        resolve(next);
      }
      return next;
    }

    case 'direct_calendar_select': {
      const accountId = String(args.accountId ?? '');
      const calendarIds = Array.isArray(args.calendarIds)
        ? args.calendarIds.map(String)
        : [];
      const selectedSet = new Set(
        calendarIds.slice(0, status.limits.maxSelectedCalendars),
      );
      const nextAccounts = status.accounts.map((account) =>
        account.id === accountId
          ? {
              ...account,
              state: 'stale' as const,
              lastIssue: null,
              calendars: account.calendars.map((cal) => ({
                ...cal,
                selected: selectedSet.has(cal.id),
              })),
            }
          : account,
      );
      // The host saves the selection, replies at once, then fetches the new
      // selection in the background and publishes the synced status.
      const nextEvents = status.events.filter((event) => {
        if (event.accountId !== accountId) return true;
        return selectedSet.has(event.calendarId);
      });
      const kept = loaded.get(accountId) ?? new Set<string>();
      loaded.set(
        accountId,
        new Set([...kept].filter((id) => selectedSet.has(id))),
      );
      const saved = await publishStatus({
        ...status,
        accounts: nextAccounts,
        events: nextEvents,
      });
      setTimeout(async () => {
        if (await refusedByWait(accountId)) return;
        // `dcOverLimit=true`: the new selection holds too many events, so the
        // host refuses the update and keeps only what had already loaded.
        if (
          new URLSearchParams(location.search).get('dcOverLimit') === 'true'
        ) {
          void publishStatus({
            ...status,
            accounts: status.accounts.map((account) =>
              account.id === accountId
                ? { ...account, resultsLimited: true, lastIssue: LIMIT_MESSAGE }
                : account,
            ),
          });
          return;
        }
        status.accounts.filter((a) => a.id === accountId).forEach(markLoaded);
        const synced = status.accounts.map((account) =>
          account.id === accountId
            ? { ...account, state: 'ready' as const, lastSyncedAt: Date.now() }
            : account,
        );
        void publishStatus({
          ...status,
          accounts: synced,
          events: filterEventsForAccounts(synced),
        });
      }, 30);
      return saved;
    }

    case 'direct_calendar_sync': {
      const accountId = String(args.accountId ?? '');
      // `dcSaveFails=true`: the host could not save the wait's deadline.
      if (await refusedByWait(accountId))
        throw new URLSearchParams(location.search).get('dcSaveFails') === 'true'
          ? STORAGE_MESSAGE
          : WAIT_MESSAGE;
      if (heldSyncAccounts.has(accountId)) {
        heldSyncAccounts.delete(accountId);
        return new Promise<DirectCalendarStatus>((resolve) => {
          heldSyncResolvers.set(accountId, () => {
            heldSyncResolvers.delete(accountId);
            status.accounts
              .filter((a) => a.id === accountId)
              .forEach(markLoaded);
            const nextAccounts = status.accounts.map((account) =>
              account.id === accountId
                ? {
                    ...account,
                    state: 'ready' as const,
                    lastSyncedAt: Date.now(),
                    lastIssue: null,
                    resultsLimited: false,
                    nextSyncAt: account.autoSyncEnabled
                      ? Date.now() + 5 * 60 * 1000
                      : null,
                  }
                : account,
            );
            void publishStatus({
              ...status,
              accounts: nextAccounts,
              events: filterEventsForAccounts(nextAccounts),
            }).then(resolve);
          });
        });
      }
      if (holdNextSyncFlag) {
        holdNextSyncFlag = false;
        const staleCaptured = structuredClone(status);
        return new Promise<DirectCalendarStatus>((resolve) => {
          heldSyncRelease = () => {
            heldSyncRelease = null;
            resolve(staleCaptured);
          };
        });
      }
      status.accounts.filter((a) => a.id === accountId).forEach(markLoaded);
      const nextAccounts = status.accounts.map((account) =>
        account.id === accountId
          ? {
              ...account,
              state: 'ready' as const,
              lastSyncedAt: Date.now(),
              lastIssue: null,
              resultsLimited: false,
              nextSyncAt: account.autoSyncEnabled
                ? Date.now() + 5 * 60 * 1000
                : null,
            }
          : account,
      );
      return publishStatus({
        ...status,
        accounts: nextAccounts,
        events: filterEventsForAccounts(nextAccounts),
      });
    }

    case 'direct_calendar_set_auto_sync': {
      const accountId = String(args.accountId ?? '');
      const enabled = Boolean(args.enabled);
      const nextAccounts = status.accounts.map((account) =>
        account.id === accountId
          ? {
              ...account,
              autoSyncEnabled: enabled,
              nextSyncAt: enabled ? Date.now() + 5 * 60 * 1000 : null,
            }
          : account,
      );
      return publishStatus({
        ...status,
        accounts: nextAccounts,
      });
    }

    case 'direct_calendar_disconnect': {
      const accountId = String(args.accountId ?? '');
      if (disconnectShouldFail) {
        const nextAccounts = status.accounts.map((account) =>
          account.id === accountId
            ? {
                ...account,
                state: 'disconnectFailed' as const,
                lastIssue:
                  'Could not remove stored credentials. Retry disconnect.',
              }
            : account,
        );
        return publishStatus({
          ...status,
          accounts: nextAccounts,
        });
      }
      const nextAccounts = status.accounts.filter((a) => a.id !== accountId);
      const nextEvents = status.events.filter((e) => e.accountId !== accountId);
      return publishStatus({
        ...status,
        accounts: nextAccounts,
        events: nextEvents,
      });
    }

    default:
      throw new Error(`Unsupported direct calendar command: ${cmd}`);
  }
};

window.directCalendarTest = {
  status: () => structuredClone(status),
  calls: () => structuredClone(calls),
  completePendingConnect: async (provider = 'google') => {
    const nextAcc =
      provider === 'google'
        ? structuredClone(FICTIONAL_GOOGLE_WORK_ACCOUNT)
        : structuredClone(FICTIONAL_MICROSOFT_ACCOUNT);
    const nextAccounts = [...status.accounts, nextAcc];
    const next = await publishStatus({
      ...status,
      accounts: nextAccounts,
      events: filterEventsForAccounts(nextAccounts),
      connecting: false,
      connectingProvider: null,
    });
    if (pendingConnectResolve) {
      const resolve = pendingConnectResolve;
      pendingConnectResolve = null;
      resolve(next);
    }
  },
  pushStatus: async (next) => {
    // Emit raw payload directly (preserving its exact revision) so tests can
    // exercise stale lower-revision event ordering after disconnect/retirement.
    await emit('direct-calendar:changed', structuredClone(next));
  },
  setNextDisconnectFails: (fail) => {
    disconnectShouldFail = fail;
  },
  holdNextSync: () => {
    holdNextSyncFlag = true;
  },
  releaseHeldSync: () => {
    heldSyncRelease?.();
  },
  holdSyncForAccount: (accountId) => {
    heldSyncAccounts.add(accountId);
  },
  releaseHeldSyncForAccount: (accountId) => {
    heldSyncResolvers.get(accountId)?.();
  },
};
