import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import {
  Calendar,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Play,
  RefreshCw,
  Video,
  X,
} from 'lucide-react';
import {
  addDays,
  buildWeekWindow,
  CALENDAR_RESULTS_LIMITED_DETAIL,
  CALENDAR_RESULTS_LIMITED_SHORT,
  clampDate,
  eventsForDate,
  formatClockTime,
  formatDayHeading,
  formatEventTimeRange,
  formatWeekDayParts,
  hasEventsOnDate,
  isOngoingEvent,
  localTodayIso,
  remainingMinutes,
  type CalendarAgendaEvent,
  type CalendarAgendaSnapshot,
} from '../lib/calendarAgenda';
import {
  configuredDirectProviders,
  connectableProvidersPhrase,
  directAccountNotLoaded,
  directAccountWait,
  directEventRef,
  formatDirectProviderName,
  hasCalendarsNotLoaded,
  hasLoadedCalendar,
  isJoinableMeetingUrl,
  formatDirectProviderShort,
  mergeAgendaEvents,
  notLoadedText,
  refreshableDirectAccounts,
  selectedCalendarCount,
  syncResumeText,
  type DirectCalendarStatus,
  type MergedAgendaEvent,
} from '../lib/directCalendar';
import { CalendarAccessHelp } from './CalendarAccessHelp';
import type { PreparedMarker } from '../lib/preparedMeetings';
import { dropSecondPress } from '../lib/secondPress';
import './calendar-agenda.css';

/** The selected meeting, opened in place under its row: when and where it
 * is, Join when the app holds a link it can open, and Start live session
 * for it. Titles, times, calendars and links only; never descriptions or
 * attendees. (Preparing a Google Calendar meeting reads that one event's
 * attendees natively, for speaker side suggestions; none reach this view.) */
function PreparedMeeting({
  event,
  dayLabel,
  timeLabel,
  start,
  onJoin,
  onUnselect,
  prior,
  inMemory,
}: {
  prior?: PriorContextOffer;
  /** Nothing prepared is written to disk in this launch. */
  inMemory: boolean;
  event: CalendarAgendaEvent | MergedAgendaEvent;
  dayLabel: string;
  /** Only where the row does not show it (all-day meetings). */
  timeLabel: string | null;
  start?: PreparedStart;
  onJoin?: (event: MergedAgendaEvent) => void;
  onUnselect: () => void;
}) {
  const merged = event as Partial<MergedAgendaEvent>;
  const direct =
    merged.sourceProvider === 'google' || merged.sourceProvider === 'microsoft'
      ? merged.sourceProvider
      : null;
  // Join only for a synced event whose link the native side can look up.
  const joinable =
    !!onJoin &&
    !!direct &&
    isJoinableMeetingUrl(merged.meetingUrl) &&
    !!directEventRef(event.occurrenceKey);
  const source = direct ? formatDirectProviderName(direct) : 'Apple Calendar';
  return (
    <div
      className="calendar-prepared"
      role="group"
      aria-label={`Preparing ${event.title}`}
    >
      {/* The row already shows the time and calendar; this says the day
          and where the meeting comes from. */}
      <p className="calendar-prepared-when">
        {dayLabel} · {timeLabel === null ? '' : `${timeLabel} · `}
        {source}
      </p>
      {event.hasMeetingLink && !joinable && (
        <p className="calendar-prepared-note">
          {direct
            ? 'This meeting’s link isn’t one TalkQTE can open. Join from your calendar.'
            : 'Join from Apple Calendar; TalkQTE doesn’t open Apple Calendar links yet.'}
        </p>
      )}
      <p className="calendar-prepared-note">
        Notes, focus, and session type you set now are kept for this meeting{' '}
        {inMemory ? 'until you quit' : 'on this Mac'}.
      </p>
      {prior && prior.count > 0 && (
        <p className="calendar-prepared-note calendar-prepared-prior">
          {prior.count === 1
            ? 'An earlier meeting like this is in Prior context.'
            : `${prior.count} earlier meetings like this are in Prior context.`}{' '}
          <button
            type="button"
            className="text-button calendar-settings-link"
            onClick={prior.onReview}
          >
            Review
          </button>
        </p>
      )}
      <div className="calendar-prepared-actions">
        {joinable && (
          <button
            type="button"
            className="secondary-button calendar-compact-btn"
            onClick={() => onJoin!(event as MergedAgendaEvent)}
          >
            <ExternalLink size={14} aria-hidden="true" />
            Join
          </button>
        )}
        {start && (
          <button
            type="button"
            className="primary-button calendar-prepared-start"
            disabled={start.disabled}
            title={start.disabledReason}
            data-starts
            onClick={(event) => {
              dropSecondPress(event.nativeEvent);
              start.onStart();
            }}
          >
            <Play size={15} aria-hidden="true" />
            Start live session
          </button>
        )}
        <button
          type="button"
          className="text-button calendar-settings-link"
          onClick={({ currentTarget }) => {
            // This leaves with the preparation; the meeting's own row stays.
            if (document.activeElement === currentTarget)
              currentTarget
                .closest('li, .calendar-allday-strip')
                ?.querySelector<HTMLElement>('[aria-pressed="true"]')
                ?.focus();
            onUnselect();
          }}
        >
          Unselect
        </button>
      </div>
    </div>
  );
}

/** Saved meetings that Prior context already holds for the selected
 * meeting; reviewed in the existing prior-note flow. */
export interface PriorContextOffer {
  count: number;
  onReview: () => void;
}

function hasPreparedMarker(marker?: PreparedMarker): boolean {
  return !!(marker && (marker.notes || marker.focus || marker.sessionMode));
}

/** Quiet marker for a meeting with something saved for it. */
function PreparedTag({ marker }: { marker?: PreparedMarker }) {
  if (!hasPreparedMarker(marker)) {
    return null;
  }
  const { notes, focus, sessionMode } = marker!;
  const parts = [
    notes && 'notes',
    focus && 'focus',
    sessionMode && 'session type',
  ].filter(Boolean) as string[];
  const list =
    parts.length === 1
      ? parts[0]
      : parts.length === 2
        ? `${parts[0]} and ${parts[1]}`
        : `${parts[0]}, ${parts[1]}, and ${parts[2]}`;
  const what = list[0].toUpperCase() + list.slice(1);
  return (
    <span
      className="calendar-prepared-tag"
      title={`${what} saved for this meeting`}
    >
      Prepared
      <span className="visually-hidden">: {list} saved</span>
    </span>
  );
}

/** Start live session for the selected meeting; absent when the notebook
 * cannot start one (keys or capture unavailable). */
export interface PreparedStart {
  onStart: () => void;
  disabled: boolean;
  disabledReason?: string;
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
}

function directSourceSummary(
  directStatus: DirectCalendarStatus,
  appleActive: boolean,
): string {
  const hasGoogle = directStatus.accounts.some((a) => a.provider === 'google');
  const hasMs = directStatus.accounts.some((a) => a.provider === 'microsoft');
  const parts: string[] = [];
  if (hasGoogle) parts.push('Google Calendar');
  if (hasMs) parts.push('Microsoft Outlook');
  if (appleActive) parts.push('Apple Calendar');
  const sourceLabel = parts.join(' & ') || 'Connected calendars';

  if (directStatus.accounts.some((a) => a.state === 'syncing')) {
    return `Syncing ${sourceLabel}…`;
  }
  const latestSync = directStatus.accounts.reduce<number | null>(
    (latest, acc) => {
      if (acc.lastSyncedAt == null) return latest;
      return latest == null
        ? acc.lastSyncedAt
        : Math.max(latest, acc.lastSyncedAt);
    },
    null,
  );
  if (latestSync != null) {
    return `${sourceLabel} · Updated ${formatClockTime(latestSync)}`;
  }
  return sourceLabel;
}

function freshnessLabel(snapshot: CalendarAgendaSnapshot): string {
  if (snapshot.permission === 'denied') return 'Calendar permission off';
  if (snapshot.syncState === 'loading') return 'Loading Apple Calendar…';
  if (snapshot.syncState === 'refreshing') return 'Refreshing…';
  if (snapshot.agendaEnabled && snapshot.permission === 'off') {
    return 'Waiting for Calendar permission';
  }
  if (snapshot.pausedWhileLive) {
    const time = snapshot.lastUpdatedEpochMs
      ? formatClockTime(snapshot.lastUpdatedEpochMs)
      : 'earlier';
    return snapshot.stale
      ? `Stale · cached ${time} (paused while live)`
      : `Paused while live · cached ${time}`;
  }
  if (snapshot.stale) {
    return snapshot.lastUpdatedEpochMs
      ? `Stale · last updated ${formatClockTime(snapshot.lastUpdatedEpochMs)}`
      : 'Stale · Apple Calendar · on this Mac';
  }
  if (snapshot.lastUpdatedEpochMs) {
    return `Apple Calendar · on this Mac · Updated ${formatClockTime(snapshot.lastUpdatedEpochMs)}`;
  }
  return 'Apple Calendar · on this Mac';
}

/** Compact Ready-state Calendar Home band. Adapts to TalkQTE's simplified
 * desktop scale: quiet one-line opt-in when off; calm 7-day strip + chronological
 * agenda when enabled. Selecting an event prepares the local session title only
 * and never starts capture or contacts a provider. */
export function CalendarAgenda({
  snapshot,
  directStatus = null,
  directBackendRegistered = false,
  busy,
  error,
  preparedKey,
  nowEpochS,
  onEnable,
  onRefresh,
  onSyncDirectAccounts,
  onOpenSettings,
  onOpenDirectCalendars,
  onOpenSystemSettings,
  onPrepare,
  onClearPrepared,
  preparedStart,
  onJoin,
  loadMarkers,
  markersRevision = 0,
  priorContext,
  preparedInMemory = false,
}: {
  snapshot: CalendarAgendaSnapshot | null;
  directStatus?: DirectCalendarStatus | null;
  directBackendRegistered?: boolean;
  busy: boolean;
  error: string;
  preparedKey: string | null;
  nowEpochS: number;
  onEnable: () => void;
  onRefresh: () => void;
  onSyncDirectAccounts?: () => void;
  onOpenSettings: () => void;
  onOpenDirectCalendars?: () => void;
  onOpenSystemSettings: () => void;
  /** A click on a meeting: selects it, or unselects the one selected. */
  onPrepare: (event: CalendarAgendaEvent | MergedAgendaEvent) => void;
  onClearPrepared: () => void;
  preparedStart?: PreparedStart;
  onJoin?: (event: MergedAgendaEvent) => void;
  /** Reads which meetings have notes or focus saved for them. */
  loadMarkers?: (
    meetings: { occurrenceKey: string; startEpochS: number }[],
  ) => Promise<PreparedMarker[]>;
  markersRevision?: number;
  /** Earlier saved meetings like the selected one, already in Prior
   * context, and the way to review them. */
  priorContext?: PriorContextOffer;
  /** Nothing prepared is written to disk in this launch. */
  preparedInMemory?: boolean;
}) {
  const fallbackToday = localTodayIso();
  const hasDirectAccounts = (directStatus?.accounts.length ?? 0) > 0;
  const connectable = connectableProvidersPhrase(
    configuredDirectProviders(directStatus, directBackendRegistered),
  );
  const hasConfiguredDirect = connectable !== '';
  // Names what Connect opens: one provider by name, otherwise "a calendar".
  const connectLabel = connectable.includes(' or ')
    ? 'Connect a calendar'
    : `Connect ${connectable}`;
  const appleAvailable = !!snapshot && snapshot.permission !== 'unavailable';
  const appleEnabled = appleAvailable && snapshot.agendaEnabled;

  const todayLocalDate =
    appleEnabled && snapshot ? snapshot.todayLocalDate : fallbackToday;
  const horizonStartDate =
    appleEnabled && snapshot
      ? snapshot.horizonStartDate
      : addDays(fallbackToday, -1);
  const directWindowEnd = addDays(
    fallbackToday,
    Math.max(14, (directStatus?.limits.windowDays ?? 31) - 1),
  );
  const horizonEndDate =
    appleEnabled && snapshot
      ? hasDirectAccounts && directWindowEnd > snapshot.horizonEndDate
        ? directWindowEnd
        : snapshot.horizonEndDate
      : directWindowEnd;

  const [selectedDate, setSelectedDate] = useState<string>(todayLocalDate);
  const prevTodayRef = useRef<string>(todayLocalDate);
  const dayButtonRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  const pendingFocusDateRef = useRef<string | null>(null);

  const activeDate = selectedDate || todayLocalDate;
  const weekDates = buildWeekWindow(
    activeDate,
    todayLocalDate,
    horizonStartDate,
    horizonEndDate,
  );
  const weekWindowKey = weekDates.join(',');

  // Keep selectedDate valid within the horizon and follow midnight rollover
  // automatically if the user was viewing Today.
  useEffect(() => {
    const prevToday = prevTodayRef.current;
    prevTodayRef.current = todayLocalDate;
    setSelectedDate((current) => {
      if (!current || current === prevToday) return todayLocalDate;
      return clampDate(current, horizonStartDate, horizonEndDate);
    });
  }, [todayLocalDate, horizonStartDate, horizonEndDate]);

  // Restore focus to the selected day pill after React commits date or
  // week-window shifts triggered by keyboard navigation or boundary disable.
  useEffect(() => {
    const target = pendingFocusDateRef.current;
    if (!target) return;
    const node = dayButtonRefs.current[target];
    if (node) {
      pendingFocusDateRef.current = null;
      node.focus();
    }
  }, [activeDate, weekWindowKey]);

  // Which of the day's meetings have notes or focus saved for them: read
  // for the meetings shown, again whenever the notebook saves for one.
  const [markers, setMarkers] = useState<Record<string, PreparedMarker>>({});
  const dayEventKey = JSON.stringify(
    (() => {
      const apple =
        appleEnabled && snapshot && snapshot.permission === 'connected'
          ? snapshot.events
          : [];
      const day = eventsForDate(
        mergeAgendaEvents(apple, directStatus),
        activeDate,
      );
      return [...day.allDay, ...day.timed].map((event) => ({
        occurrenceKey: event.occurrenceKey,
        startEpochS: event.startEpochS,
      }));
    })(),
  );
  useEffect(() => {
    if (!loadMarkers) return;
    let cancelled = false;
    const refs = JSON.parse(dayEventKey) as {
      occurrenceKey: string;
      startEpochS: number;
    }[];
    loadMarkers(refs)
      .then((list) => {
        if (cancelled) return;
        const next: Record<string, PreparedMarker> = {};
        refs.forEach((ref, index) => {
          if (list[index]) next[ref.occurrenceKey] = list[index];
        });
        setMarkers(next);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [dayEventKey, markersRevision, loadMarkers]);

  if (!appleAvailable && !hasDirectAccounts && !hasConfiguredDirect) {
    return null;
  }

  // Default-off state when neither Apple Calendar nor any direct account is active.
  if (!appleEnabled && !hasDirectAccounts) {
    if (!appleAvailable) {
      return (
        <section className="calendar-optin-bar" aria-label="Calendar agenda">
          <div className="calendar-optin-copy">
            <Calendar
              size={15}
              aria-hidden="true"
              className="calendar-optin-icon"
            />
            <span>
              <strong>Calendar agenda is off.</strong> Connect {connectable}{' '}
              directly to see upcoming meetings before you start.
            </span>
          </div>
          <div className="calendar-optin-actions">
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              onClick={onOpenDirectCalendars ?? onOpenSettings}
            >
              {connectLabel}
            </button>
          </div>
        </section>
      );
    }

    return (
      <section
        className="calendar-optin-bar"
        aria-label="Apple Calendar agenda"
      >
        <div className="calendar-optin-copy">
          <Calendar
            size={15}
            aria-hidden="true"
            className="calendar-optin-icon"
          />
          <span>
            <strong>Calendar agenda is off.</strong>{' '}
            {hasConfiguredDirect
              ? `Connect ${connectable} directly, or see upcoming Apple Calendar meetings on this Mac before you start.`
              : 'See upcoming Apple Calendar meetings on this Mac before you start.'}
          </span>
        </div>
        {/* One bordered action at a time: Connect when a direct calendar can
            be connected, with Apple Calendar as the quieter alternative;
            otherwise Apple Calendar is the action. */}
        <div className="calendar-optin-actions">
          {hasConfiguredDirect && (
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              onClick={onOpenDirectCalendars ?? onOpenSettings}
            >
              {connectLabel}
            </button>
          )}
          <button
            type="button"
            className={
              hasConfiguredDirect
                ? 'text-button calendar-settings-link'
                : 'secondary-button calendar-compact-btn'
            }
            disabled={busy}
            onClick={onEnable}
          >
            Use Apple Calendar
          </button>
          <button
            type="button"
            className="text-button calendar-settings-link"
            onClick={onOpenSettings}
          >
            Calendar settings
          </button>
        </div>
      </section>
    );
  }

  const appleEvents =
    appleEnabled && snapshot && snapshot.permission === 'connected'
      ? snapshot.events
      : [];
  const mergedEvents = mergeAgendaEvents(appleEvents, directStatus);
  const { allDay, timed, overlappingKeys } = eventsForDate(
    mergedEvents,
    activeDate,
  );
  const canPrev = activeDate > horizonStartDate;
  const canNext = activeDate < horizonEndDate;
  const isToday = activeDate === todayLocalDate;
  const directAllUnselected =
    hasDirectAccounts &&
    !!directStatus &&
    directStatus.accounts.every((a) => a.calendars.every((c) => !c.selected));
  const appleAllHidden =
    appleEnabled &&
    !!snapshot &&
    snapshot.permission === 'connected' &&
    snapshot.calendars.length > 0 &&
    snapshot.calendars.every((c) => !c.included);
  const allHidden = hasDirectAccounts
    ? directAllUnselected && (!appleEnabled || appleAllHidden)
    : appleAllHidden;
  const directReconnectAccounts =
    directStatus?.accounts.filter((a) => a.state === 'reconnectRequired') ?? [];
  const directDisconnectFailedAccounts =
    directStatus?.accounts.filter((a) => a.state === 'disconnectFailed') ?? [];
  const directLimitedAccounts =
    directStatus?.accounts.filter((a) => a.resultsLimited) ?? [];
  const directStaleAccounts =
    directStatus?.accounts.filter(
      (a) =>
        a.state === 'stale' &&
        !a.resultsLimited &&
        selectedCalendarCount(a) > 0,
    ) ?? [];
  const nowMs = nowEpochS * 1000;
  // Name an account with calendars not loaded first: it can leave the day empty.
  const notLoadedAccount = directAccountNotLoaded(directStatus, nowMs);
  const staleAccount = notLoadedAccount ?? directStaleAccounts[0];
  const staleWait = staleAccount
    ? directAccountWait(staleAccount, nowMs)
    : null;
  const canRefresh =
    appleEnabled || refreshableDirectAccounts(directStatus, nowMs).length > 0;
  const directSyncing =
    directStatus?.accounts.some((a) => a.state === 'syncing') ?? false;
  const alertMessage = error || (appleEnabled ? snapshot?.error : '') || '';
  const showLoadingSkeleton =
    !hasDirectAccounts &&
    appleEnabled &&
    !!snapshot &&
    snapshot.syncState === 'loading' &&
    snapshot.events.length === 0 &&
    snapshot.permission !== 'denied';
  const waitingForPermission =
    !hasDirectAccounts &&
    appleEnabled &&
    !!snapshot &&
    snapshot.permission === 'off' &&
    !showLoadingSkeleton &&
    snapshot.syncState !== 'refreshing';
  const showAppleDenied =
    !hasDirectAccounts &&
    appleEnabled &&
    !!snapshot &&
    snapshot.permission === 'denied';
  const showStaleNotice =
    appleEnabled &&
    !!snapshot &&
    snapshot.stale &&
    !alertMessage &&
    snapshot.permission === 'connected' &&
    !showLoadingSkeleton;
  const headerFreshness =
    hasDirectAccounts && directStatus
      ? directSourceSummary(
          directStatus,
          appleEnabled && snapshot?.permission === 'connected',
        )
      : snapshot
        ? freshnessLabel(snapshot)
        : '';
  const headerWarn =
    (appleEnabled &&
      !!snapshot &&
      (snapshot.stale ||
        snapshot.permission === 'denied' ||
        waitingForPermission)) ||
    directReconnectAccounts.length > 0 ||
    directDisconnectFailedAccounts.length > 0 ||
    directLimitedAccounts.length > 0 ||
    !!staleAccount;
  const handleRefreshAll = () => {
    if (appleEnabled) onRefresh();
    if (hasDirectAccounts) onSyncDirectAccounts?.();
  };

  const moveSelectedDay = (nextDate: string, focusPill = false) => {
    const clamped = clampDate(nextDate, horizonStartDate, horizonEndDate);
    if (focusPill) {
      if (clamped === activeDate) {
        pendingFocusDateRef.current = null;
        dayButtonRefs.current[clamped]?.focus();
      } else {
        pendingFocusDateRef.current = clamped;
      }
    }
    setSelectedDate(clamped);
  };

  const handleDayNavKeyDown = (event: ReactKeyboardEvent<HTMLElement>) => {
    if (
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      isEditableTarget(event.target)
    ) {
      return;
    }
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      moveSelectedDay(addDays(activeDate, -1), true);
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      moveSelectedDay(addDays(activeDate, 1), true);
    } else if (event.key === 'Home' && weekDates.length > 0) {
      event.preventDefault();
      moveSelectedDay(weekDates[0], true);
    } else if (event.key === 'End' && weekDates.length > 0) {
      event.preventDefault();
      moveSelectedDay(weekDates[weekDates.length - 1], true);
    }
  };

  const rovingDate = weekDates.includes(activeDate)
    ? activeDate
    : (weekDates[0] ?? activeDate);

  return (
    <section className="calendar-agenda-panel" aria-label="Calendar agenda">
      <div className="calendar-agenda-head">
        <div className="calendar-agenda-nav">
          <h2 className="calendar-agenda-day">
            {showAppleDenied || showLoadingSkeleton || waitingForPermission
              ? 'Apple Calendar'
              : formatDayHeading(activeDate, todayLocalDate)}
          </h2>
          {!showAppleDenied &&
            !showLoadingSkeleton &&
            !waitingForPermission && (
              <div
                className="calendar-date-controls"
                role="group"
                aria-label="Change day"
                onKeyDown={handleDayNavKeyDown}
              >
                <button
                  type="button"
                  className="icon-button calendar-nav-btn"
                  aria-label="Previous day"
                  aria-keyshortcuts="ArrowLeft"
                  title="Previous day (←)"
                  disabled={!canPrev}
                  onClick={(event) => {
                    const prev = addDays(activeDate, -1);
                    const atEdge = prev <= horizonStartDate;
                    // macOS WebKit does not focus a clicked button, so the
                    // arrow keys would not reach this group after a click.
                    if (!atEdge) event.currentTarget.focus();
                    moveSelectedDay(prev, atEdge);
                  }}
                >
                  <ChevronLeft size={15} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  className="secondary-button calendar-today-btn"
                  disabled={isToday}
                  onClick={() => moveSelectedDay(todayLocalDate, true)}
                >
                  Today
                </button>
                <button
                  type="button"
                  className="icon-button calendar-nav-btn"
                  aria-label="Next day"
                  aria-keyshortcuts="ArrowRight"
                  title="Next day (→)"
                  disabled={!canNext}
                  onClick={(event) => {
                    const next = addDays(activeDate, 1);
                    const atEdge = next >= horizonEndDate;
                    // macOS WebKit does not focus a clicked button, so the
                    // arrow keys would not reach this group after a click.
                    if (!atEdge) event.currentTarget.focus();
                    moveSelectedDay(next, atEdge);
                  }}
                >
                  <ChevronRight size={15} aria-hidden="true" />
                </button>
              </div>
            )}
        </div>

        <div className="calendar-agenda-meta">
          <span
            className={`calendar-freshness${headerWarn ? ' is-warn' : ''}`}
            role="status"
          >
            {headerFreshness}
          </span>
          <div className="calendar-agenda-meta-actions">
            <button
              type="button"
              className="icon-button calendar-nav-btn"
              aria-label="Refresh calendar agenda"
              title="Refresh calendars"
              disabled={
                busy ||
                !canRefresh ||
                snapshot?.syncState === 'refreshing' ||
                directSyncing
              }
              onClick={handleRefreshAll}
            >
              <RefreshCw
                size={14}
                aria-hidden="true"
                className={
                  snapshot?.syncState === 'refreshing' || directSyncing
                    ? 'is-spinning'
                    : undefined
                }
              />
            </button>
            <button
              type="button"
              className="text-button calendar-settings-link"
              onClick={
                hasDirectAccounts && !appleEnabled
                  ? (onOpenDirectCalendars ?? onOpenSettings)
                  : onOpenSettings
              }
            >
              Calendar settings
            </button>
          </div>
        </div>
      </div>

      {alertMessage && (
        <div className="calendar-agenda-alert" role="alert">
          <span>{alertMessage}</span>
          {!waitingForPermission && (
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy || !canRefresh}
              onClick={handleRefreshAll}
            >
              Retry
            </button>
          )}
        </div>
      )}

      {directReconnectAccounts.length > 0 && (
        <div className="calendar-agenda-alert" role="alert">
          <span>
            {directReconnectAccounts.length === 1
              ? `${formatDirectProviderName(directReconnectAccounts[0].provider)} (${directReconnectAccounts[0].label}) needs reconnection.`
              : `${directReconnectAccounts.length} connected calendar accounts need reconnection.`}
          </span>
          <button
            type="button"
            className="secondary-button calendar-compact-btn"
            onClick={onOpenDirectCalendars ?? onOpenSettings}
          >
            Reconnect in Settings
          </button>
        </div>
      )}

      {directDisconnectFailedAccounts.length > 0 && (
        <div className="calendar-agenda-alert" role="alert">
          <span>
            Could not finish disconnecting{' '}
            {directDisconnectFailedAccounts[0].label}. Retry disconnect in
            Calendar settings.
          </span>
          <button
            type="button"
            className="secondary-button calendar-compact-btn"
            onClick={onOpenDirectCalendars ?? onOpenSettings}
          >
            Manage accounts
          </button>
        </div>
      )}

      {directLimitedAccounts.length > 0 && (
        <div className="calendar-stale-bar" role="status">
          <span>
            Results limited on {directLimitedAccounts[0].label}: calendar cap
            exceeded, so the update was refused and{' '}
            {!hasLoadedCalendar(directLimitedAccounts[0])
              ? 'no meetings have loaded.'
              : directLimitedAccounts[0].calendarsNotLoaded > 0
                ? 'some calendars have not loaded.'
                : 'the prior cached schedule is retained.'}
          </span>
          <button
            type="button"
            className="secondary-button calendar-compact-btn"
            onClick={onOpenDirectCalendars ?? onOpenSettings}
          >
            Manage calendars
          </button>
        </div>
      )}

      {staleAccount && directLimitedAccounts.length === 0 && (
        <div className="calendar-stale-bar" role="status">
          <span>
            {staleAccount === notLoadedAccount
              ? notLoadedText(staleAccount)
              : `Showing a cached schedule for ${staleAccount.label}.`}{' '}
            {staleWait !== null
              ? syncResumeText(staleWait, nowMs)
              : staleAccount.lastIssue ||
                (staleAccount === notLoadedAccount
                  ? null
                  : 'Sync to check for recent changes.')}
          </span>
          {staleWait === null && (
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy || directSyncing}
              onClick={handleRefreshAll}
            >
              Sync now
            </button>
          )}
        </div>
      )}

      {showStaleNotice && snapshot && (
        <div className="calendar-stale-bar" role="status">
          <span>
            Showing a cached schedule
            {snapshot.lastUpdatedEpochMs
              ? ` from ${formatClockTime(snapshot.lastUpdatedEpochMs)}`
              : ''}
            . Refresh to check Apple Calendar for recent changes.
          </span>
          <button
            type="button"
            className="secondary-button calendar-compact-btn"
            disabled={busy || snapshot.syncState === 'refreshing'}
            onClick={onRefresh}
          >
            Refresh now
          </button>
        </div>
      )}

      {showAppleDenied ? (
        <div className="calendar-agenda-empty">
          <p>
            macOS is not letting TalkQTE read Apple Calendar, so the meetings
            shown here are cleared. In System Settings → Privacy &amp; Security
            → Calendars, set TalkQTE to Full Access, then come back to TalkQTE;
            it checks again on its own. You can still start a session above.
          </p>
          <CalendarAccessHelp />
          <div className="calendar-empty-actions">
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy}
              onClick={onOpenSystemSettings}
            >
              Open Calendar privacy settings
            </button>
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy}
              onClick={onRefresh}
            >
              Check again
            </button>
          </div>
        </div>
      ) : waitingForPermission ? (
        <div className="calendar-agenda-empty">
          <p>
            TalkQTE can’t read Apple Calendar yet. Allow access to see upcoming
            meetings, or start a session above.
          </p>
          <div className="calendar-empty-actions">
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy}
              onClick={onEnable}
            >
              Allow Calendar access
            </button>
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy}
              onClick={onOpenSystemSettings}
            >
              Open Calendar privacy settings
            </button>
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy}
              onClick={onRefresh}
            >
              Check again
            </button>
          </div>
        </div>
      ) : showLoadingSkeleton ? (
        <div
          className="calendar-agenda-skeleton"
          aria-busy="true"
          aria-label="Loading upcoming meetings"
        >
          <div className="calendar-skeleton-row" />
          <div className="calendar-skeleton-row" />
          <div className="calendar-skeleton-row is-short" />
        </div>
      ) : (
        <>
          <div
            className="calendar-week-strip"
            role="group"
            aria-label="Week schedule"
            aria-keyshortcuts="ArrowLeft ArrowRight Home End"
            onKeyDown={handleDayNavKeyDown}
          >
            {weekDates.map((date) => {
              const { weekday, dayNum, fullLabel } = formatWeekDayParts(date);
              const selected = date === activeDate;
              const today = date === todayLocalDate;
              const hasItems = hasEventsOnDate(mergedEvents, date);
              return (
                <button
                  key={date}
                  ref={(node) => {
                    if (node) {
                      dayButtonRefs.current[date] = node;
                    } else {
                      delete dayButtonRefs.current[date];
                    }
                  }}
                  type="button"
                  tabIndex={date === rovingDate ? 0 : -1}
                  className={`calendar-day-pill${selected ? ' is-selected' : ''}${today ? ' is-today' : ''}`}
                  aria-pressed={selected}
                  aria-label={`${fullLabel}${today ? ', today' : ''}${hasItems ? ', has meetings' : ''}`}
                  onClick={() => moveSelectedDay(date)}
                >
                  <span className="calendar-day-weekday">{weekday}</span>
                  <span className="calendar-day-num">{dayNum}</span>
                  <span
                    className={`calendar-day-dot${hasItems ? ' has-events' : ''}`}
                    aria-hidden="true"
                  />
                </button>
              );
            })}
          </div>

          {allHidden ? (
            <div className="calendar-agenda-empty">
              <p>
                All calendars are hidden. Choose calendars in Settings, or start
                an ad-hoc session above.
              </p>
              <button
                type="button"
                className="secondary-button calendar-compact-btn"
                onClick={onOpenSettings}
              >
                Choose calendars
              </button>
            </div>
          ) : (
            <>
              {allDay.length > 0 && (
                <div
                  className="calendar-allday-strip"
                  role="group"
                  aria-label="All-day events"
                >
                  <span className="calendar-allday-label">All day</span>
                  <div className="calendar-allday-items">
                    {allDay.map((event) => {
                      const prepared = preparedKey === event.occurrenceKey;
                      return (
                        <button
                          key={event.occurrenceKey}
                          type="button"
                          className={`calendar-allday-chip${prepared ? ' is-prepared' : ''}`}
                          aria-pressed={prepared}
                          onClick={() => onPrepare(event)}
                        >
                          <span>{event.title}</span>
                          <PreparedTag marker={markers[event.occurrenceKey]} />
                        </button>
                      );
                    })}
                  </div>
                  {(() => {
                    const selected = allDay.find(
                      (event) => event.occurrenceKey === preparedKey,
                    );
                    return selected ? (
                      <PreparedMeeting
                        event={selected}
                        dayLabel={formatDayHeading(activeDate, todayLocalDate)}
                        timeLabel="All day"
                        start={preparedStart}
                        onJoin={onJoin}
                        onUnselect={onClearPrepared}
                        prior={priorContext}
                        inMemory={preparedInMemory}
                      />
                    ) : null;
                  })()}
                </div>
              )}

              {timed.length === 0 && allDay.length === 0 ? (
                <p className="calendar-agenda-none">
                  {snapshot?.truncated ||
                  directLimitedAccounts.length > 0 ||
                  hasCalendarsNotLoaded(directStatus)
                    ? 'No meetings shown.'
                    : 'No meetings scheduled.'}
                </p>
              ) : (
                timed.length > 0 && (
                  <ul className="calendar-event-list">
                    {timed.map((event) => {
                      const mergedEvent = event as MergedAgendaEvent;
                      const ongoing = isOngoingEvent(event, nowEpochS);
                      const prepared = preparedKey === event.occurrenceKey;
                      const overlaps = overlappingKeys.has(event.occurrenceKey);
                      return (
                        <li key={event.occurrenceKey}>
                          <button
                            type="button"
                            className={`calendar-event-row${ongoing ? ' is-now' : ''}${prepared ? ' is-prepared' : ''}`}
                            aria-pressed={prepared}
                            onClick={() => onPrepare(mergedEvent)}
                          >
                            <span className="calendar-event-time">
                              {ongoing ? (
                                <>
                                  <span className="calendar-now-label">
                                    NOW
                                  </span>
                                  <span>
                                    {remainingMinutes(event, nowEpochS)}m left
                                  </span>
                                </>
                              ) : (
                                formatEventTimeRange(
                                  event.startEpochS,
                                  event.endEpochS,
                                  {
                                    isoDate: activeDate,
                                    localDate: event.localDate,
                                    endLocalDate: event.endLocalDate,
                                  },
                                )
                              )}
                            </span>
                            <span className="calendar-event-main">
                              <span className="calendar-event-title">
                                {event.title}
                              </span>
                              <span className="calendar-event-meta">
                                <span>{event.calendarTitle}</span>
                                {(mergedEvent.sourceProvider === 'google' ||
                                  mergedEvent.sourceProvider ===
                                    'microsoft') && (
                                  <span className="calendar-source-badge">
                                    {formatDirectProviderShort(
                                      mergedEvent.sourceProvider,
                                    )}
                                  </span>
                                )}
                                {event.hasMeetingLink && (
                                  <span className="calendar-event-tag">
                                    <Video size={11} aria-hidden="true" />
                                    Video link
                                  </span>
                                )}
                                {overlaps && (
                                  <span className="calendar-event-tag is-warn">
                                    Overlaps
                                  </span>
                                )}
                              </span>
                            </span>
                            <span className="calendar-event-action">
                              {hasPreparedMarker(
                                markers[event.occurrenceKey],
                              ) ? (
                                <PreparedTag
                                  marker={markers[event.occurrenceKey]}
                                />
                              ) : prepared ? null : (
                                <span className="calendar-prepare-hint">
                                  Prepare
                                </span>
                              )}
                            </span>
                          </button>
                          {prepared && (
                            <PreparedMeeting
                              event={mergedEvent}
                              dayLabel={formatDayHeading(
                                activeDate,
                                todayLocalDate,
                              )}
                              timeLabel={null}
                              start={preparedStart}
                              onJoin={onJoin}
                              onUnselect={onClearPrepared}
                              prior={priorContext}
                              inMemory={preparedInMemory}
                            />
                          )}
                        </li>
                      );
                    })}
                  </ul>
                )
              )}

              {appleEnabled && snapshot?.truncated && (
                <div className="calendar-truncated-note" role="status">
                  <span>{CALENDAR_RESULTS_LIMITED_DETAIL}</span>
                  <button
                    type="button"
                    className="text-button calendar-settings-link"
                    onClick={onOpenSettings}
                  >
                    Filter calendars
                  </button>
                </div>
              )}
            </>
          )}
        </>
      )}
    </section>
  );
}

/** Compact, non-blocking live-session schedule drawer. Keeps Stop, Pause,
 * Turn off, and consent primary while showing cached local-schedule context
 * with explicit paused-while-live, stale, loading, unknown, and revocation
 * honesty. Strictly read-only: never alters live capture or session title. */
export function LiveScheduleGlance({
  id,
  snapshot,
  directStatus = null,
  open,
  busy,
  error,
  nowEpochS,
  onClose,
  onRefresh,
  onSyncDirectAccounts,
  onOpenSettings,
  onOpenSystemSettings,
}: {
  id?: string;
  snapshot: CalendarAgendaSnapshot | null;
  directStatus?: DirectCalendarStatus | null;
  open: boolean;
  busy: boolean;
  error: string;
  nowEpochS: number;
  onClose: () => void;
  onRefresh: () => void;
  onSyncDirectAccounts?: () => void;
  onOpenSettings?: () => void;
  onOpenSystemSettings: () => void;
}) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onClose]);

  const appleEnabled =
    !!snapshot &&
    snapshot.permission !== 'unavailable' &&
    snapshot.agendaEnabled;
  const hasDirectAccounts = (directStatus?.accounts.length ?? 0) > 0;
  if (!open || (!appleEnabled && !hasDirectAccounts)) return null;

  const todayLocalDate =
    appleEnabled && snapshot ? snapshot.todayLocalDate : localTodayIso();
  const appleEvents =
    appleEnabled && snapshot && snapshot.permission === 'connected'
      ? snapshot.events
      : [];
  const mergedEvents = mergeAgendaEvents(appleEvents, directStatus);
  const { allDay, timed } = eventsForDate(mergedEvents, todayLocalDate);
  const upcomingTimed = timed.filter((e) => e.endEpochS > nowEpochS);
  const displayTimed = upcomingTimed.length > 0 ? upcomingTimed : timed;
  const alertMessage = error || (appleEnabled ? snapshot?.error : '') || '';
  const showLoadingSkeleton =
    !hasDirectAccounts &&
    appleEnabled &&
    !!snapshot &&
    snapshot.syncState === 'loading' &&
    snapshot.events.length === 0 &&
    snapshot.permission !== 'denied';
  const waitingForPermission =
    !hasDirectAccounts &&
    appleEnabled &&
    !!snapshot &&
    snapshot.permission === 'off' &&
    !showLoadingSkeleton &&
    snapshot.syncState !== 'refreshing';
  const showAppleDenied =
    !hasDirectAccounts &&
    appleEnabled &&
    !!snapshot &&
    snapshot.permission === 'denied';
  const appleAllHidden =
    appleEnabled &&
    !!snapshot &&
    snapshot.permission === 'connected' &&
    snapshot.calendars.length > 0 &&
    snapshot.calendars.every((c) => !c.included);
  const directAllUnselected =
    hasDirectAccounts &&
    !!directStatus &&
    directStatus.accounts.every((a) => a.calendars.every((c) => !c.selected));
  const allHidden = hasDirectAccounts
    ? directAllUnselected && (!appleEnabled || appleAllHidden)
    : appleAllHidden;
  const directSyncing =
    directStatus?.accounts.some((a) => a.state === 'syncing') ?? false;
  const nowMs = nowEpochS * 1000;
  const notLoadedAccount = directAccountNotLoaded(directStatus, nowMs);
  const notLoadedWait = notLoadedAccount
    ? directAccountWait(notLoadedAccount, nowMs)
    : null;
  const canRefresh =
    appleEnabled || refreshableDirectAccounts(directStatus, nowMs).length > 0;
  const glanceFreshness =
    hasDirectAccounts && directStatus
      ? directSourceSummary(
          directStatus,
          appleEnabled && snapshot?.permission === 'connected',
        )
      : snapshot
        ? freshnessLabel(snapshot)
        : '';
  const handleGlanceRefresh = () => {
    if (appleEnabled) onRefresh();
    if (hasDirectAccounts) onSyncDirectAccounts?.();
  };

  return (
    <section
      id={id}
      className="calendar-live-glance"
      aria-label="Schedule glance"
    >
      <div className="calendar-live-glance-head">
        <div className="calendar-live-glance-title">
          <h2>Schedule glance</h2>
          <span
            className={`calendar-freshness${(appleEnabled && snapshot && (snapshot.stale || snapshot.permission === 'denied')) || waitingForPermission ? ' is-warn' : ''}`}
            role="status"
          >
            {glanceFreshness}
          </span>
        </div>
        <div className="calendar-live-glance-actions">
          <button
            type="button"
            className="secondary-button calendar-compact-btn"
            disabled={
              busy ||
              !canRefresh ||
              snapshot?.syncState === 'refreshing' ||
              directSyncing
            }
            onClick={handleGlanceRefresh}
          >
            <RefreshCw
              size={13}
              aria-hidden="true"
              className={
                snapshot?.syncState === 'refreshing' || directSyncing
                  ? 'is-spinning'
                  : undefined
              }
            />
            Refresh
          </button>
          <button
            type="button"
            className="icon-button calendar-nav-btn"
            aria-label="Close schedule glance"
            onClick={onClose}
          >
            <X size={15} aria-hidden="true" />
          </button>
        </div>
      </div>

      {alertMessage && (
        <div className="calendar-agenda-alert" role="alert">
          <span>{alertMessage}</span>
          {!waitingForPermission && (
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy || !canRefresh}
              onClick={handleGlanceRefresh}
            >
              Retry
            </button>
          )}
        </div>
      )}

      {notLoadedAccount && (
        <div className="calendar-stale-bar" role="status">
          <span>
            {notLoadedText(notLoadedAccount)}{' '}
            {notLoadedWait !== null
              ? syncResumeText(notLoadedWait, nowMs)
              : notLoadedAccount.lastIssue}
          </span>
        </div>
      )}

      {showAppleDenied ? (
        <div className="calendar-agenda-empty">
          <p>
            macOS is not letting TalkQTE read Apple Calendar, so cached events
            are cleared. Your live session continues unaffected.
          </p>
          <div className="calendar-empty-actions">
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy}
              onClick={onOpenSystemSettings}
            >
              Open Calendar privacy settings
            </button>
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy}
              onClick={onRefresh}
            >
              Check again
            </button>
          </div>
        </div>
      ) : showLoadingSkeleton ? (
        <div
          className="calendar-agenda-skeleton"
          aria-busy="true"
          aria-label="Loading upcoming meetings"
        >
          <div className="calendar-skeleton-row" />
          <div className="calendar-skeleton-row is-short" />
        </div>
      ) : waitingForPermission ? (
        <div className="calendar-agenda-empty">
          <p>
            TalkQTE can’t read Apple Calendar yet. Your live session continues
            unaffected.
          </p>
          <div className="calendar-empty-actions">
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy}
              onClick={onOpenSystemSettings}
            >
              Open Calendar privacy settings
            </button>
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              disabled={busy}
              onClick={onRefresh}
            >
              Check again
            </button>
          </div>
        </div>
      ) : allHidden ? (
        <div className="calendar-agenda-empty">
          <p>
            All calendars are hidden in Settings. Your live session continues
            unaffected.
          </p>
          {onOpenSettings && (
            <button
              type="button"
              className="secondary-button calendar-compact-btn"
              onClick={onOpenSettings}
            >
              Choose calendars
            </button>
          )}
        </div>
      ) : displayTimed.length === 0 && allDay.length === 0 ? (
        <p className="calendar-agenda-none">
          {hasCalendarsNotLoaded(directStatus)
            ? 'No meetings shown.'
            : appleEnabled && snapshot?.truncated
              ? `No more meetings shown on today’s cached schedule. ${CALENDAR_RESULTS_LIMITED_SHORT}`
              : 'No more meetings on today’s cached schedule.'}
        </p>
      ) : (
        <>
          <ul className="calendar-glance-list">
            {allDay.map((event) => (
              <li key={event.occurrenceKey} className="calendar-glance-item">
                <span className="calendar-glance-time">All day</span>
                <span className="calendar-glance-name">{event.title}</span>
                <span className="calendar-glance-cal">
                  {event.calendarTitle}
                </span>
              </li>
            ))}
            {displayTimed.slice(0, 6).map((event) => {
              const ongoing = isOngoingEvent(event, nowEpochS);
              return (
                <li
                  key={event.occurrenceKey}
                  className={`calendar-glance-item${ongoing ? ' is-now' : ''}`}
                >
                  <span className="calendar-glance-time">
                    {ongoing
                      ? `NOW · ${remainingMinutes(event, nowEpochS)}m left`
                      : formatEventTimeRange(
                          event.startEpochS,
                          event.endEpochS,
                          {
                            isoDate: todayLocalDate,
                            localDate: event.localDate,
                            endLocalDate: event.endLocalDate,
                          },
                        )}
                  </span>
                  <span className="calendar-glance-name">{event.title}</span>
                  <span className="calendar-glance-cal">
                    {event.calendarTitle}
                  </span>
                </li>
              );
            })}
          </ul>
          {appleEnabled && snapshot?.truncated && (
            <p className="calendar-agenda-footnote" role="status">
              {CALENDAR_RESULTS_LIMITED_SHORT}
            </p>
          )}
        </>
      )}
    </section>
  );
}
