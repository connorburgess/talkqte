import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { desktop } from './bridge';
import {
  addDays,
  formatClockTime,
  formatWeekDayParts,
  localTodayIso,
  type CalendarAgendaEvent,
} from './calendarAgenda';

/**
 * Main-window-only Tauri IPC bridge and shared TypeScript contract for direct
 * Google Calendar and Microsoft Outlook accounts (docs/direct-calendars.md).
 *
 * Strictly wired commands only:
 * 1. direct_calendar_status
 * 2. direct_calendar_connect({ provider })
 * 3. direct_calendar_cancel_connect
 * 4. direct_calendar_select({ accountId, calendarIds })
 * 5. direct_calendar_sync({ accountId })
 * 6. direct_calendar_set_auto_sync({ accountId, enabled })
 * 7. direct_calendar_disconnect({ accountId })
 *
 * Main-window-only event:
 * - direct-calendar:changed (full DirectCalendarStatus)
 *
 * Tokens, PKCE codes, and callback URLs stay Rust-only and never cross IPC.
 * Calendar connections grant no audio capture or AI cue-model processing.
 */

export type DirectCalendarProvider = 'google' | 'microsoft';

export type DirectCalendarAccountState =
  'ready' | 'syncing' | 'stale' | 'reconnectRequired' | 'disconnectFailed';

export interface DirectCalendarProviderAvailability {
  provider: DirectCalendarProvider;
  configured: boolean;
}

export interface DirectCalendarSummary {
  id: string;
  name: string;
  selected: boolean;
}

export interface DirectCalendarAccount {
  id: string;
  provider: DirectCalendarProvider;
  label: string;
  calendars: DirectCalendarSummary[];
  state: DirectCalendarAccountState;
  lastSyncedAt: number | null;
  lastIssue: string | null;
  resultsLimited: boolean;
  autoSyncEnabled: boolean;
  /** The next automatic sync: the later of the five-minute schedule and any
   * wait the provider asked for. */
  nextSyncAt: number | null;
  /** When the provider's last requested wait ends; may have passed. */
  waitUntil: number | null;
  /** Ticked calendars with nothing loaded yet, not even an empty schedule. */
  calendarsNotLoaded: number;
}

export type DirectCalendarTime = { date: string } | { dateTime: string };

export interface DirectCalendarEvent {
  accountId: string;
  provider: DirectCalendarProvider;
  calendarId: string;
  id: string;
  title: string;
  start: DirectCalendarTime;
  end: DirectCalendarTime;
  meetingUrl: string | null;
}

export interface DirectCalendarLimits {
  maxAccounts: number;
  maxCalendars: number;
  maxSelectedCalendars: number;
  maxEvents: number;
  windowDays: number;
}

export interface DirectCalendarStatus {
  lifetime: string;
  revision: number;
  providers: DirectCalendarProviderAvailability[];
  accounts: DirectCalendarAccount[];
  events: DirectCalendarEvent[];
  connecting: boolean;
  connectingProvider: DirectCalendarProvider | null;
  limits: DirectCalendarLimits;
}

export interface DirectCalendarCursor {
  lifetime: string | null;
  revision: number;
}

export interface MergedAgendaEvent extends CalendarAgendaEvent {
  sourceProvider: 'apple' | DirectCalendarProvider;
  accountId?: string;
  accountLabel?: string;
  meetingUrl?: string | null;
}

export const DEFAULT_DIRECT_CALENDAR_LIMITS: DirectCalendarLimits = {
  maxAccounts: 8,
  maxCalendars: 100,
  maxSelectedCalendars: 10,
  maxEvents: 5000,
  windowDays: 31,
};

export const UNAVAILABLE_DIRECT_CALENDAR_STATUS: DirectCalendarStatus = {
  lifetime: '',
  revision: 0,
  providers: [
    { provider: 'google', configured: false },
    { provider: 'microsoft', configured: false },
  ],
  accounts: [],
  events: [],
  connecting: false,
  connectingProvider: null,
  limits: DEFAULT_DIRECT_CALENDAR_LIMITS,
};

const VALID_PROVIDERS: readonly DirectCalendarProvider[] = [
  'google',
  'microsoft',
];

const VALID_ACCOUNT_STATES: readonly DirectCalendarAccountState[] = [
  'ready',
  'syncing',
  'stale',
  'reconnectRequired',
  'disconnectFailed',
];

function isDirectCalendarProvider(
  value: unknown,
): value is DirectCalendarProvider {
  return VALID_PROVIDERS.includes(value as DirectCalendarProvider);
}

function isDirectCalendarTime(value: unknown): value is DirectCalendarTime {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  const hasDate = typeof v.date === 'string';
  const hasDateTime = typeof v.dateTime === 'string';
  return (hasDate && !hasDateTime) || (hasDateTime && !hasDate);
}

function isDirectCalendarSummary(
  value: unknown,
): value is DirectCalendarSummary {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.id === 'string' &&
    typeof v.name === 'string' &&
    typeof v.selected === 'boolean'
  );
}

function isDirectCalendarAccount(
  value: unknown,
): value is DirectCalendarAccount {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.id === 'string' &&
    isDirectCalendarProvider(v.provider) &&
    typeof v.label === 'string' &&
    Array.isArray(v.calendars) &&
    v.calendars.every(isDirectCalendarSummary) &&
    VALID_ACCOUNT_STATES.includes(v.state as DirectCalendarAccountState) &&
    (v.lastSyncedAt === null || typeof v.lastSyncedAt === 'number') &&
    (v.lastIssue === null || typeof v.lastIssue === 'string') &&
    typeof v.resultsLimited === 'boolean' &&
    typeof v.autoSyncEnabled === 'boolean' &&
    (v.nextSyncAt === null || typeof v.nextSyncAt === 'number') &&
    (v.waitUntil === null || typeof v.waitUntil === 'number') &&
    typeof v.calendarsNotLoaded === 'number'
  );
}

function isDirectCalendarEvent(value: unknown): value is DirectCalendarEvent {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.accountId === 'string' &&
    isDirectCalendarProvider(v.provider) &&
    typeof v.calendarId === 'string' &&
    typeof v.id === 'string' &&
    typeof v.title === 'string' &&
    isDirectCalendarTime(v.start) &&
    isDirectCalendarTime(v.end) &&
    (v.meetingUrl === null || typeof v.meetingUrl === 'string')
  );
}

function isDirectCalendarLimits(value: unknown): value is DirectCalendarLimits {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.maxAccounts === 'number' &&
    typeof v.maxCalendars === 'number' &&
    typeof v.maxSelectedCalendars === 'number' &&
    typeof v.maxEvents === 'number' &&
    typeof v.windowDays === 'number'
  );
}

export function isDirectCalendarStatus(
  value: unknown,
): value is DirectCalendarStatus {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  return (
    typeof v.lifetime === 'string' &&
    v.lifetime.length > 0 &&
    typeof v.revision === 'number' &&
    Number.isSafeInteger(v.revision) &&
    v.revision >= 0 &&
    Array.isArray(v.providers) &&
    v.providers.every((entry) => {
      if (!entry || typeof entry !== 'object') return false;
      const e = entry as Record<string, unknown>;
      return (
        isDirectCalendarProvider(e.provider) &&
        typeof e.configured === 'boolean'
      );
    }) &&
    Array.isArray(v.accounts) &&
    v.accounts.every(isDirectCalendarAccount) &&
    Array.isArray(v.events) &&
    v.events.every(isDirectCalendarEvent) &&
    typeof v.connecting === 'boolean' &&
    (v.connectingProvider === null ||
      isDirectCalendarProvider(v.connectingProvider)) &&
    isDirectCalendarLimits(v.limits)
  );
}

// --- Display helpers ---

export function formatDirectProviderName(
  provider: DirectCalendarProvider,
): string {
  return provider === 'google' ? 'Google Calendar' : 'Microsoft Outlook';
}

/** The providers this build can sign in to, in display order. A provider
 * without a client ID is hidden rather than shown as unavailable. */
export function configuredDirectProviders(
  status: DirectCalendarStatus | null | undefined,
  backendRegistered = true,
): DirectCalendarProvider[] {
  if (!status || !backendRegistered) return [];
  return VALID_PROVIDERS.filter((provider) =>
    isProviderConfigured(status, provider),
  );
}

/** "Google Calendar", "Microsoft Outlook", "Google Calendar or Microsoft
 * Outlook", or "" when none can be connected. */
export function connectableProvidersPhrase(
  providers: readonly DirectCalendarProvider[],
): string {
  return providers.map(formatDirectProviderName).join(' or ');
}

export function formatDirectProviderShort(
  provider: DirectCalendarProvider,
): string {
  return provider === 'google' ? 'Google' : 'Outlook';
}

export function directProviderScopeSummary(
  provider: DirectCalendarProvider,
): string {
  return provider === 'google'
    ? 'Read-only calendars and verified account email (openid, email). Never reads descriptions or writes to your calendar; reads attendees only for a meeting you prepare, and which repeating event an event belongs to.'
    : 'Read-only calendars and verified account profile (User.Read). Never reads attendees, descriptions, or writes to your calendar.';
}

export function describeDirectAccountState(account: DirectCalendarAccount): {
  label: string;
  tone: 'neutral' | 'amber' | 'danger';
} {
  switch (account.state) {
    case 'ready':
      return { label: 'Connected', tone: 'neutral' };
    case 'syncing':
      return { label: 'Syncing…', tone: 'amber' };
    case 'stale':
      return {
        label: account.resultsLimited ? 'Stale · results limited' : 'Stale',
        tone: 'amber',
      };
    case 'reconnectRequired':
      return { label: 'Reconnect required', tone: 'danger' };
    case 'disconnectFailed':
      return { label: 'Disconnect failed', tone: 'danger' };
  }
}

/** When this account's provider lets TalkQTE sync again, while that is still
 * ahead; null when the account is not waiting or needs something else first. */
export function directAccountWait(
  account: DirectCalendarAccount,
  nowMs: number,
): number | null {
  if (
    account.state === 'reconnectRequired' ||
    account.state === 'disconnectFailed'
  )
    return null;
  return account.waitUntil !== null && account.waitUntil > nowMs
    ? account.waitUntil
    : null;
}

/** "Sync can resume after 14:31.", with the date when that is another day.
 * Rounded up to the minute so the time shown is never too early, and "can"
 * because the next automatic sync may come a few minutes later. */
export function syncResumeText(waitUntil: number, nowMs: number): string {
  const at = Math.ceil(waitUntil / 60_000) * 60_000;
  const day = localTodayIso(new Date(at));
  const on =
    day === localTodayIso(new Date(nowMs))
      ? ''
      : ` on ${formatWeekDayParts(day).fullLabel}`;
  return `Sync can resume after ${formatClockTime(at)}${on}.`;
}

/** Whether a ticked calendar has nothing loaded, so an empty day may not be
 * a free one. */
export function hasCalendarsNotLoaded(
  status: DirectCalendarStatus | null,
): boolean {
  return (status?.accounts ?? []).some(
    (a) => a.state !== 'disconnectFailed' && a.calendarsNotLoaded > 0,
  );
}

/** The account to name for calendars that have not loaded. A sync under way
 * and an account to reconnect have their own messages. */
export function directAccountNotLoaded(
  status: DirectCalendarStatus | null,
  nowMs: number,
): DirectCalendarAccount | undefined {
  return status?.accounts.find(
    (a) =>
      a.calendarsNotLoaded > 0 &&
      (a.state === 'stale' ||
        (a.state === 'ready' && directAccountWait(a, nowMs) !== null)),
  );
}

export function notLoadedText(account: DirectCalendarAccount): string {
  return `${
    hasLoadedCalendar(account) ? 'Some calendars' : 'Meetings'
  } from ${account.label} haven’t loaded yet.`;
}

/** The accounts a refresh can sync now: connected, with a calendar ticked,
 * and not waiting. */
export function refreshableDirectAccounts(
  status: DirectCalendarStatus | null,
  nowMs: number,
): DirectCalendarAccount[] {
  return (status?.accounts ?? []).filter(
    (a) =>
      (a.state === 'ready' || a.state === 'stale') &&
      selectedCalendarCount(a) > 0 &&
      directAccountWait(a, nowMs) === null,
  );
}

export function isProviderConfigured(
  status: DirectCalendarStatus,
  provider: DirectCalendarProvider,
): boolean {
  return (
    status.providers.find((entry) => entry.provider === provider)?.configured ??
    false
  );
}

export function selectedCalendarCount(account: DirectCalendarAccount): number {
  return account.calendars.filter((calendar) => calendar.selected).length;
}

/** Whether a ticked calendar has loaded, so there is a schedule to keep when
 * an update is refused. */
export function hasLoadedCalendar(account: DirectCalendarAccount): boolean {
  return account.calendarsNotLoaded < selectedCalendarCount(account);
}

export function directAccountHasVisibleEvents(
  status: DirectCalendarStatus | null,
): boolean {
  return !!status && status.accounts.length > 0;
}

/** Binds one host controller lifetime and enforces strictly non-decreasing
 * revisions so late replies or events captured before disconnect cannot restore
 * retired accounts or events. */
export function shouldAcceptDirectCalendarStatus(
  current: DirectCalendarCursor,
  next: DirectCalendarStatus,
): boolean {
  if (!next.lifetime) return false;
  if (current.lifetime === null) return true;
  if (next.lifetime !== current.lifetime) return false;
  return next.revision >= current.revision;
}

export function isDirectOccurrenceKey(occurrenceKey: string): boolean {
  return occurrenceKey.startsWith('direct:');
}

/** Collision-free JSON-tuple calendar identity scoped to an account. */
export function directCalendarIdentity(
  accountId: string,
  calendarId: string,
): string {
  return JSON.stringify([accountId, calendarId]);
}

/** Collision-free JSON-tuple occurrence key for opaque provider/account/calendar/event IDs. */
/** Meeting hosts Join opens; the native sync and `open_meeting_link` apply
 * the same list (direct_calendar::sync::meeting_url). */
const JOINABLE_HOSTS = new Set([
  'meet.google.com',
  'teams.microsoft.com',
  'teams.live.com',
  'zoom.us',
]);

/** Whether Join can open this link: https, an allowed host, no port or
 * credentials. Shown only then; the native side checks again. */
export function isJoinableMeetingUrl(url: string | null | undefined): boolean {
  if (!url || url.length > 4096) return false;
  try {
    const parsed = new URL(url);
    return (
      parsed.protocol === 'https:' &&
      !parsed.port &&
      !parsed.username &&
      !parsed.password &&
      JOINABLE_HOSTS.has(parsed.hostname)
    );
  } catch {
    return false;
  }
}

/** Opens a synced meeting's link by naming the event; the native side
 * looks the link up and checks its host again. */
export function openMeetingLink(ref: DirectEventRef): Promise<void> {
  return invoke<void>('open_meeting_link', { ...ref });
}

export interface DirectEventRef {
  provider: DirectCalendarProvider;
  accountId: string;
  calendarId: string;
  eventId: string;
}

/** The provider, account, calendar and event ids inside a direct
 * occurrence key, or null for an Apple Calendar or malformed key. */
export function directEventRef(occurrenceKey: string): DirectEventRef | null {
  if (!occurrenceKey.startsWith('direct:')) return null;
  try {
    const parts: unknown = JSON.parse(occurrenceKey.slice('direct:'.length));
    if (
      Array.isArray(parts) &&
      parts.length === 4 &&
      (parts[0] === 'google' || parts[0] === 'microsoft') &&
      parts.slice(1).every((part) => typeof part === 'string' && part)
    )
      return {
        provider: parts[0],
        accountId: parts[1] as string,
        calendarId: parts[2] as string,
        eventId: parts[3] as string,
      };
  } catch {
    // Not a key this build wrote.
  }
  return null;
}

export function directOccurrenceKey(
  event: Pick<
    DirectCalendarEvent,
    'provider' | 'accountId' | 'calendarId' | 'id'
  >,
): string {
  return `direct:${JSON.stringify([event.provider, event.accountId, event.calendarId, event.id])}`;
}

function localMidnightEpochS(isoDate: string): number {
  const [y, m, d] = isoDate.split('-').map(Number);
  return Math.floor(
    new Date(y || 2026, (m || 1) - 1, d || 1, 0, 0, 0).getTime() / 1000,
  );
}

function isAllDayTime(time: DirectCalendarTime): time is { date: string } {
  return 'date' in time && typeof time.date === 'string';
}

/** Converts a direct Google/Microsoft event into the shared agenda event shape.
 * All-day `end.date` is exclusive per Google/Graph contract and normalized to an
 * inclusive `endLocalDate` for the shared 7-day agenda strip. */
export function directEventToAgendaEvent(
  event: DirectCalendarEvent,
  accountsById: Map<string, DirectCalendarAccount>,
): MergedAgendaEvent | null {
  const account = accountsById.get(event.accountId);
  const calendarName =
    account?.calendars.find((c) => c.id === event.calendarId)?.name ??
    formatDirectProviderName(event.provider);

  if (isAllDayTime(event.start)) {
    const startDate = event.start.date;
    const rawEndDate = isAllDayTime(event.end)
      ? event.end.date
      : addDays(startDate, 1);
    const inclusiveEnd =
      rawEndDate > startDate ? addDays(rawEndDate, -1) : startDate;
    const startEpochS = localMidnightEpochS(startDate);
    const endEpochS = localMidnightEpochS(addDays(inclusiveEnd, 1));
    return {
      occurrenceKey: directOccurrenceKey(event),
      title: event.title,
      calendarId: directCalendarIdentity(event.accountId, event.calendarId),
      calendarTitle: calendarName,
      isAllDay: true,
      localDate: startDate,
      endLocalDate: inclusiveEnd,
      startEpochS,
      endEpochS,
      hasMeetingLink: !!event.meetingUrl,
      sourceProvider: event.provider,
      accountId: event.accountId,
      accountLabel: account?.label,
      meetingUrl: event.meetingUrl,
    };
  }

  const startMs = Date.parse(event.start.dateTime);
  const endMs =
    'dateTime' in event.end ? Date.parse(event.end.dateTime) : startMs;
  if (!Number.isFinite(startMs) || !Number.isFinite(endMs)) return null;

  const startDateObj = new Date(startMs);
  const endDateObj = new Date(Math.max(startMs, endMs));
  const localDate = localTodayIso(startDateObj);
  let endLocalDate = localTodayIso(endDateObj);
  // An event ending exactly at 00:00:00 local midnight belongs to the prior day.
  if (
    endMs > startMs &&
    endLocalDate > localDate &&
    endDateObj.getHours() === 0 &&
    endDateObj.getMinutes() === 0 &&
    endDateObj.getSeconds() === 0
  ) {
    endLocalDate = addDays(endLocalDate, -1);
  }

  return {
    occurrenceKey: directOccurrenceKey(event),
    title: event.title,
    calendarId: directCalendarIdentity(event.accountId, event.calendarId),
    calendarTitle: calendarName,
    isAllDay: false,
    localDate,
    endLocalDate,
    startEpochS: Math.floor(startMs / 1000),
    endEpochS: Math.floor(Math.max(startMs, endMs) / 1000),
    hasMeetingLink: !!event.meetingUrl,
    sourceProvider: event.provider,
    accountId: event.accountId,
    accountLabel: account?.label,
    meetingUrl: event.meetingUrl,
  };
}

/** Merges optional Apple Calendar local events with direct Google/Microsoft
 * events, keeping composite occurrence keys collision-free across accounts. */
export function mergeAgendaEvents(
  appleEvents: readonly CalendarAgendaEvent[],
  directStatus: DirectCalendarStatus | null,
): MergedAgendaEvent[] {
  const merged: MergedAgendaEvent[] = appleEvents.map((event) => ({
    ...event,
    sourceProvider: 'apple',
  }));

  if (!directStatus || directStatus.events.length === 0) return merged;

  const accountsById = new Map(
    directStatus.accounts.map((account) => [account.id, account]),
  );

  for (const event of directStatus.events) {
    // Fail-closed: require a matching active account (never disconnectFailed)
    // and an existing explicitly selected calendar.
    const account = accountsById.get(event.accountId);
    if (!account) continue;
    if (account.provider !== event.provider) continue;
    if (account.state === 'disconnectFailed') continue;
    const cal = account.calendars.find((c) => c.id === event.calendarId);
    if (!cal || !cal.selected) continue;
    const normalized = directEventToAgendaEvent(event, accountsById);
    if (normalized) merged.push(normalized);
  }

  return merged;
}

// --- Narrow Tauri IPC wrappers ---

export interface DirectCalendarHostRead {
  status: DirectCalendarStatus;
  backendRegistered: boolean;
}

/** Whether a prepared Google Calendar meeting's attendee names and email
 * domains suggest speaker sides, on this Mac only. On unless turned off;
 * null in the browser preview, which has no such setting. Rejects when it
 * could not be read: every desktop build has it. */
export async function readSpeakerSidesFromAttendees(): Promise<boolean | null> {
  if (!desktop) return null;
  const value = await invoke<unknown>('speaker_sides_from_attendees');
  if (typeof value !== 'boolean') throw new Error('not read');
  return value;
}

/** Turning it off also drops every attendee already read. */
export async function setSpeakerSidesFromAttendees(
  enabled: boolean,
): Promise<boolean> {
  return invoke<boolean>('set_speaker_sides_from_attendees', { enabled });
}

export async function readDirectCalendarStatus(): Promise<DirectCalendarHostRead> {
  if (!desktop) {
    return {
      status: UNAVAILABLE_DIRECT_CALENDAR_STATUS,
      backendRegistered: false,
    };
  }
  try {
    const raw = await invoke<unknown>('direct_calendar_status');
    if (isDirectCalendarStatus(raw)) {
      return { status: raw, backendRegistered: true };
    }
  } catch {
    // Native direct-calendar commands not registered in this build yet.
  }
  return {
    status: UNAVAILABLE_DIRECT_CALENDAR_STATUS,
    backendRegistered: false,
  };
}

export async function connectDirectCalendar(
  provider: DirectCalendarProvider,
): Promise<DirectCalendarStatus> {
  const raw = await invoke<unknown>('direct_calendar_connect', { provider });
  if (!isDirectCalendarStatus(raw)) {
    throw new Error('Unexpected direct calendar status response.');
  }
  return raw;
}

export async function cancelDirectCalendarConnect(): Promise<DirectCalendarStatus> {
  const raw = await invoke<unknown>('direct_calendar_cancel_connect');
  if (!isDirectCalendarStatus(raw)) {
    throw new Error('Unexpected direct calendar status response.');
  }
  return raw;
}

export async function selectDirectCalendars(
  accountId: string,
  calendarIds: string[],
): Promise<DirectCalendarStatus> {
  const raw = await invoke<unknown>('direct_calendar_select', {
    accountId,
    calendarIds,
  });
  if (!isDirectCalendarStatus(raw)) {
    throw new Error('Unexpected direct calendar status response.');
  }
  return raw;
}

export async function syncDirectCalendarAccount(
  accountId: string,
): Promise<DirectCalendarStatus> {
  const raw = await invoke<unknown>('direct_calendar_sync', { accountId });
  if (!isDirectCalendarStatus(raw)) {
    throw new Error('Unexpected direct calendar status response.');
  }
  return raw;
}

export async function setDirectCalendarAutoSync(
  accountId: string,
  enabled: boolean,
): Promise<DirectCalendarStatus> {
  const raw = await invoke<unknown>('direct_calendar_set_auto_sync', {
    accountId,
    enabled,
  });
  if (!isDirectCalendarStatus(raw)) {
    throw new Error('Unexpected direct calendar status response.');
  }
  return raw;
}

export async function disconnectDirectCalendarAccount(
  accountId: string,
): Promise<DirectCalendarStatus> {
  const raw = await invoke<unknown>('direct_calendar_disconnect', {
    accountId,
  });
  if (!isDirectCalendarStatus(raw)) {
    throw new Error('Unexpected direct calendar status response.');
  }
  return raw;
}

export function watchDirectCalendar(
  onStatus: (status: DirectCalendarStatus) => void,
): Promise<() => void> {
  if (!desktop) return Promise.resolve(() => {});
  return listen<unknown>('direct-calendar:changed', ({ payload }) => {
    if (isDirectCalendarStatus(payload)) onStatus(payload);
  }).catch(() => () => {});
}
