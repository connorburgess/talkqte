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

function makeInitialStatus(): DirectCalendarStatus {
  const params = new URLSearchParams(location.search);
  const mode = params.get('dcMode') ?? 'unconfigured';

  if (mode === 'unconfigured') {
    return {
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

  if (mode === 'cap10') {
    const cals = Array.from({ length: 12 }, (_, i) => ({
      id: `cap-cal-${i + 1}`,
      name: `Fictional Calendar ${i + 1}`,
      selected: i < 10,
    }));
    return {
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
        },
      ],
      events: [],
      connecting: false,
      connectingProvider: null,
      limits: { ...LIMITS },
    };
  }

  if (mode === 'issues') {
    return {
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

  // mode === 'connected' (multi-account Google + Microsoft)
  const accounts = [
    structuredClone(FICTIONAL_GOOGLE_WORK_ACCOUNT),
    structuredClone(FICTIONAL_MICROSOFT_ACCOUNT),
  ];
  return {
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

let status: DirectCalendarStatus = makeInitialStatus();
let disconnectShouldFail = false;
let pendingConnectResolve: ((value: DirectCalendarStatus) => void) | null =
  null;
const calls: { cmd: string; args: Record<string, unknown> }[] = [];

async function publishStatus(
  next: Omit<DirectCalendarStatus, 'revision'> & { revision?: number },
): Promise<DirectCalendarStatus> {
  const nextRevision = status.revision + 1;
  status = structuredClone({
    ...next,
    revision: nextRevision,
  });
  const copy = structuredClone(status);
  await emit('direct-calendar:changed', copy);
  return copy;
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
  if (!cmd.startsWith('direct_calendar_')) {
    return previousInvoke(cmd, args);
  }
  calls.push({ cmd, args: structuredClone(args) });

  switch (cmd) {
    case 'direct_calendar_status':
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
          `${provider === 'google' ? 'Google Calendar' : 'Microsoft Outlook'} sign-in is not configured in this build.`,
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
              calendars: account.calendars.map((cal) => ({
                ...cal,
                selected: selectedSet.has(cal.id),
              })),
            }
          : account,
      );
      // Selection is explicit with NO automatic network fetch; keep existing events
      // filtered to still-selected calendars without changing lastSyncedAt.
      const nextEvents = status.events.filter((event) => {
        if (event.accountId !== accountId) return true;
        return selectedSet.has(event.calendarId);
      });
      return publishStatus({
        ...status,
        accounts: nextAccounts,
        events: nextEvents,
      });
    }

    case 'direct_calendar_sync': {
      const accountId = String(args.accountId ?? '');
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
};
