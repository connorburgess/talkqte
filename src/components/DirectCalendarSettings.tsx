import { useEffect, useId, useRef, useState } from 'react';
import { RefreshCw } from 'lucide-react';
import { formatClockTime } from '../lib/calendarAgenda';
import { notMacos, thisDevice, usePlatform } from '../lib/platform';
import {
  configuredDirectProviders,
  connectableProvidersPhrase,
  describeDirectAccountState,
  directAccountWait,
  directProviderScopeSummary,
  formatDirectProviderName,
  hasLoadedCalendar,
  readSpeakerSidesFromAttendees,
  selectedCalendarCount,
  setSpeakerSidesFromAttendees,
  syncResumeText,
  type DirectCalendarAccount,
  type DirectCalendarProvider,
  type DirectCalendarStatus,
} from '../lib/directCalendar';
import { SETTING_NOT_READ, settingsStatus } from '../lib/savedSettings';
import { dropSecondPress } from '../lib/secondPress';
import {
  readSuggestCalendarSeries,
  setSuggestCalendarSeries,
} from '../lib/calendarSeries';
import './direct-calendar.css';

function formatSyncTime(epochMs: number | null): string {
  if (epochMs == null) return 'Not synced yet';
  return `Synced ${formatClockTime(epochMs)}`;
}

/** Moves to the Apple Calendar option in the "Meeting prompts"
 * section further down the same Settings page, focusing its checkbox. */
function showMacCalendarOption() {
  const section = document
    .getElementById('calendar-prompts-setting')
    ?.closest('section');
  if (!section) return;
  section.scrollIntoView({ block: 'start' });
  section.querySelector<HTMLInputElement>('input[type="checkbox"]')?.focus();
}

function ProviderMark({ provider }: { provider: DirectCalendarProvider }) {
  return (
    <span className="dc-provider-mark" aria-hidden="true">
      {provider === 'google' ? 'G' : 'M'}
    </span>
  );
}

/** A switch that could not be read: its name and why, with no box that could
 * be taken for what is saved. */
function UnreadSwitch({ name }: { name: string }) {
  return (
    <div className="dc-speaker-sides">
      <p className="dc-unread-name">{name}</p>
      <p className="dc-boundary-note">{SETTING_NOT_READ}</p>
    </div>
  );
}

const SPEAKER_SIDES = 'Suggest speaker sides from attendees';
const SERIES = 'Suggest a series for repeating meetings';

/** The off switch for speaker side suggestions from a prepared meeting's
 * attendees. */
function SpeakerSidesSetting() {
  const platform = usePlatform();
  const id = useId();
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [unread, setUnread] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => {
    let live = true;
    readSpeakerSidesFromAttendees().then(
      (value) => live && setEnabled(value),
      () => live && setUnread(true),
    );
    return () => {
      live = false;
    };
  }, []);
  if (unread) return <UnreadSwitch name={SPEAKER_SIDES} />;
  if (enabled === null) return null;
  return (
    <div className="dc-speaker-sides">
      <label className="processing-option">
        <input
          type="checkbox"
          checked={enabled}
          disabled={busy}
          aria-describedby={`${id}-help`}
          onChange={(event) => {
            const next = event.target.checked;
            setBusy(true);
            setError('');
            setSpeakerSidesFromAttendees(next)
              .then(setEnabled)
              .catch(() => setError('The setting was not changed.'))
              .finally(() => setBusy(false));
          }}
        />
        <span>{SPEAKER_SIDES}</span>
      </label>
      <p className="dc-boundary-note" id={`${id}-help`}>
        For a Google Calendar meeting you prepare. Attendee names and email
        domains stay on {thisDevice(platform)}; turning this off clears them.
      </p>
      {error && (
        <p role="alert" className="call-prompt-setting-error">
          {error}
        </p>
      )}
    </div>
  );
}

/** The switch for offering a series when saved meetings came from the same
 * repeating Google Calendar event. Off until the person turns it on, which is
 * their agreement to what the words beside it say; nothing else in the app
 * asks for it. Off also removes every fingerprint. */
function SeriesSuggestionSetting() {
  const platform = usePlatform();
  const id = useId();
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [unread, setUnread] = useState(false);
  const [answerUnread, setAnswerUnread] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => {
    let live = true;
    Promise.all([readSuggestCalendarSeries(), settingsStatus()]).then(
      ([value, status]) => {
        if (!live) return;
        setEnabled(value);
        setAnswerUnread(status?.seriesAnswerUnread === true);
      },
      () => live && setUnread(true),
    );
    return () => {
      live = false;
    };
  }, []);
  if (unread) return <UnreadSwitch name={SERIES} />;
  if (enabled === null) return null;
  return (
    <div className="dc-speaker-sides">
      <label className="processing-option">
        <input
          type="checkbox"
          checked={enabled}
          disabled={busy}
          aria-describedby={
            answerUnread ? `${id}-unread ${id}-help` : `${id}-help`
          }
          onChange={(event) => {
            const next = event.target.checked;
            setBusy(true);
            setError('');
            setSuggestCalendarSeries(next)
              .then((value) => {
                setEnabled(value);
                setAnswerUnread(false);
              })
              .catch(() => setError('The setting was not changed.'))
              .finally(() => setBusy(false));
          }}
        />
        <span>{SERIES}</span>
      </label>
      {answerUnread && (
        <p className="dc-boundary-note" id={`${id}-unread`}>
          TalkQTE could not read whether this was on, so it is off for now. Any
          earlier answers about repeating meetings are removed if you turn it
          on, or the next time TalkQTE opens after saving a changed setting.
          Series you linked stay.
        </p>
      )}
      <p className="dc-boundary-note" id={`${id}-help`}>
        If you turn this on, TalkQTE reads which repeating Google Calendar event
        a meeting belongs to and keeps a fingerprint of that event, not its ID
        or title, on {thisDevice(platform)}. Turning it off removes the
        fingerprints; series you linked stay.
      </p>
      {error && (
        <p role="alert" className="call-prompt-setting-error">
          {error}
        </p>
      )}
    </div>
  );
}

/** Google has not verified the sign-in client's calendar access (see
 * docs/calendar-signin-setup.md), so it can show its unverified-app page
 * first. Set to false once Google has verified it. */
const GOOGLE_SIGNIN_UNVERIFIED = true;

/** Settings panel for direct Google Calendar and Microsoft Outlook accounts.
 * Prominent connect choices across platforms; supports multiple accounts,
 * explicit per-account calendar selection (no hidden network fetches), honest
 * unavailable/connecting/syncing/stale/reconnect/disconnect-failed states, and
 * strict separation from capture and AI cue processing. */
export function DirectCalendarSettings({
  status,
  backendRegistered,
  busyAccountIds,
  actionError,
  nowEpochS,
  connectFailure = null,
  onConnect,
  onCancelConnect,
  onSelectCalendars,
  onSyncAccount,
  onDisconnectAccount,
}: {
  status: DirectCalendarStatus;
  backendRegistered: boolean;
  busyAccountIds: Readonly<Record<string, boolean>>;
  actionError: string;
  nowEpochS: number;
  /** The last sign-in that failed, shown on that provider's card. */
  connectFailure?: { provider: DirectCalendarProvider; message: string } | null;
  onConnect: (provider: DirectCalendarProvider) => void;
  onCancelConnect: () => void;
  onSelectCalendars: (accountId: string, calendarIds: string[]) => void;
  onSyncAccount: (accountId: string) => void;
  onDisconnectAccount: (accountId: string) => void;
}) {
  const [confirmDisconnectId, setConfirmDisconnectId] = useState<string | null>(
    null,
  );
  // Keyboard focus follows the question: the safe choice when it opens, back
  // to Disconnect… when it is kept, and to the heading once the account goes.
  const root = useRef<HTMLElement>(null);
  const focusAfter = useRef('');
  useEffect(() => {
    if (focusAfter.current)
      root.current?.querySelector<HTMLElement>(focusAfter.current)?.focus();
    focusAfter.current = '';
  }, [confirmDisconnectId]);
  const platform = usePlatform();
  const nowMs = nowEpochS * 1000;

  const atAccountCap = status.accounts.length >= status.limits.maxAccounts;
  // Only providers this build can sign in to are offered; one without a
  // client ID is hidden. Accounts already stored stay listed below.
  const providers = configuredDirectProviders(status, backendRegistered);
  const anyConfigured = providers.length > 0;
  const hasGoogleAccount = status.accounts.some(
    (account) => account.provider === 'google',
  );

  const toggleCalendar = (
    account: DirectCalendarAccount,
    calendarId: string,
    selected: boolean,
  ) => {
    const currentSelected = account.calendars
      .filter((c) => c.selected)
      .map((c) => c.id);
    if (selected) {
      if (
        !currentSelected.includes(calendarId) &&
        currentSelected.length >= status.limits.maxSelectedCalendars
      ) {
        return;
      }
      const next = account.calendars
        .filter((c) => c.id === calendarId || c.selected)
        .map((c) => c.id);
      onSelectCalendars(account.id, next);
    } else {
      const next = currentSelected.filter((id) => id !== calendarId);
      onSelectCalendars(account.id, next);
    }
  };

  return (
    <section
      ref={root}
      className="setting dc-root"
      aria-labelledby="direct-calendars-heading"
    >
      <div className="dc-header">
        <h4
          className="setting-heading"
          id="direct-calendars-heading"
          tabIndex={-1}
        >
          Connected calendars
        </h4>
        {anyConfigured ? (
          <p className="dc-copy">
            Sign in to {connectableProvidersPhrase(providers)} in your browser
            with read-only access. TalkQTE reads titles, times and meeting
            links, and attendees only for a meeting you prepare; never
            descriptions.
          </p>
        ) : notMacos(platform) ? (
          <p className="dc-copy dc-unavailable-line" role="note">
            Calendar sign-in isn’t available in this version of TalkQTE yet.
          </p>
        ) : (
          <div className="dc-alternative" role="note">
            <p>
              Calendar sign-in isn’t available in this version of TalkQTE yet.
              Apple Calendar can include your Google and Outlook calendars;
              nothing is uploaded.
            </p>
            <button
              type="button"
              className="secondary-button"
              onClick={showMacCalendarOption}
            >
              Go to the Apple Calendar option
            </button>
          </div>
        )}
        {(anyConfigured || status.accounts.length > 0) && (
          <details className="settings-more">
            <summary>Details</summary>
            {anyConfigured && (
              <p>
                Add up to {status.limits.maxAccounts} work or personal accounts
                and choose which calendars appear on Notebook Home. TalkQTE
                keeps them up to date by itself.
              </p>
            )}
            <p>
              TalkQTE reads upcoming titles, times and recognized meeting links
              across a {status.limits.windowDays}-day window, never
              descriptions. Attendee names and email domains are read only for a
              Google Calendar meeting you prepare, to suggest speaker sides.
              Which repeating event a Google Calendar meeting belongs to is read
              only if you turn on Suggest a series for repeating meetings.
            </p>
            {hasGoogleAccount && (
              <p>
                A speaker whose name matches an attendee can be suggested as
                Teammate or External. With Suggest a series for repeating
                meetings on, TalkQTE can offer to link a saved meeting with
                earlier ones from the same event. Nothing is applied or linked
                until you choose it.
              </p>
            )}
            <p>
              Connecting a calendar never starts audio capture or shares
              calendar data with AI cue models.
            </p>
          </details>
        )}
        {hasGoogleAccount && (
          <>
            <SpeakerSidesSetting />
            <SeriesSuggestionSetting />
          </>
        )}
      </div>

      {status.connecting && (
        <div className="dc-banner is-amber" role="status">
          <div className="dc-banner-row">
            <div>
              <p className="dc-banner-title">
                Waiting for{' '}
                {status.connectingProvider
                  ? formatDirectProviderName(status.connectingProvider)
                  : 'calendar'}{' '}
                sign-in in your browser…
              </p>
              <p>
                Finish the read-only approval in your browser, or cancel here at
                any time. Sign-in tokens stay in{' '}
                {platform?.os === 'windows'
                  ? 'Windows Credential Manager'
                  : platform?.os === 'linux'
                    ? 'your desktop keyring'
                    : 'this Mac’s Keychain'}
                .
              </p>
            </div>
            <button
              type="button"
              className="secondary-button"
              onClick={onCancelConnect}
            >
              Cancel sign-in
            </button>
          </div>
        </div>
      )}

      {actionError && (
        <div className="dc-banner is-danger" role="alert">
          <p>{actionError}</p>
        </div>
      )}

      {anyConfigured && (
        <div
          className="dc-provider-grid"
          aria-label="Direct calendar providers"
        >
          {providers.map((provider) => {
            const name = formatDirectProviderName(provider);
            const providerAccounts = status.accounts.filter(
              (account) => account.provider === provider,
            );
            const isThisConnecting =
              status.connecting && status.connectingProvider === provider;
            const connectDisabled = status.connecting || atAccountCap;
            const failed =
              !isThisConnecting && connectFailure?.provider === provider
                ? connectFailure.message
                : null;

            const chip = isThisConnecting
              ? { label: 'Waiting for browser', cls: 'dc-chip dc-chip-amber' }
              : failed
                ? { label: 'Sign-in failed', cls: 'dc-chip dc-chip-danger' }
                : providerAccounts.length > 0
                  ? {
                      label: `${providerAccounts.length} ${providerAccounts.length === 1 ? 'account' : 'accounts'}`,
                      cls: 'dc-chip',
                    }
                  : { label: 'Ready to connect', cls: 'dc-chip dc-chip-band' };

            return (
              <article
                key={provider}
                className="dc-provider-card"
                data-direct-provider={provider}
                aria-label={name}
              >
                <div className="dc-provider-top">
                  <div className="dc-provider-title-row">
                    <div className="dc-provider-brand">
                      <ProviderMark provider={provider} />
                      <h5 className="dc-provider-name">{name}</h5>
                    </div>
                    <span className={chip.cls}>{chip.label}</span>
                  </div>
                  <details className="settings-more dc-provider-permissions">
                    <summary>Permissions requested</summary>
                    <p>{directProviderScopeSummary(provider)}</p>
                  </details>
                </div>

                {provider === 'google' && GOOGLE_SIGNIN_UNVERIFIED && (
                  <p id="dc-google-signin-note" className="dc-provider-note">
                    Google may first show a page saying it hasn’t verified
                    TalkQTE yet; choose Advanced, then continue. If access ends
                    later, TalkQTE shows Reconnect.
                  </p>
                )}

                <div className="dc-provider-actions">
                  <button
                    type="button"
                    className={
                      providerAccounts.length === 0
                        ? 'primary-button'
                        : 'secondary-button'
                    }
                    aria-describedby={
                      provider === 'google' && GOOGLE_SIGNIN_UNVERIFIED
                        ? 'dc-google-signin-note'
                        : undefined
                    }
                    disabled={connectDisabled}
                    onClick={() => onConnect(provider)}
                  >
                    {failed
                      ? `Retry ${name} sign-in`
                      : providerAccounts.length > 0
                        ? `Add another ${provider === 'google' ? 'Google' : 'Microsoft'} account`
                        : `Connect ${name}`}
                  </button>
                  {failed && (
                    <p
                      className="dc-connect-failure"
                      role="alert"
                      id={`dc-failure-${provider}`}
                    >
                      {failed}
                    </p>
                  )}
                  {atAccountCap && (
                    <p className="dc-unconfigured-hint">
                      Account limit reached ({status.accounts.length} of{' '}
                      {status.limits.maxAccounts}). Disconnect an account to add
                      another.
                    </p>
                  )}
                </div>
              </article>
            );
          })}
        </div>
      )}

      {status.accounts.length > 0 && (
        <div
          className="dc-accounts-section"
          aria-label="Connected calendar accounts"
        >
          <div className="dc-accounts-head">
            <h5 className="dc-accounts-title">Connected accounts</h5>
          </div>

          <div className="dc-account-list">
            {status.accounts.map((account) => {
              const providerName = formatDirectProviderName(account.provider);
              const stateMeta = describeDirectAccountState(account);
              const waitUntil = directAccountWait(account, nowMs);
              const selectedCount = selectedCalendarCount(account);
              const atSelectedCap =
                selectedCount >= status.limits.maxSelectedCalendars;
              const accountBusy =
                !!busyAccountIds[account.id] ||
                account.state === 'syncing' ||
                status.connecting;
              const confirmingDisconnect = confirmDisconnectId === account.id;
              const chipClass =
                stateMeta.tone === 'danger'
                  ? 'dc-chip dc-chip-danger'
                  : stateMeta.tone === 'amber'
                    ? 'dc-chip dc-chip-amber'
                    : 'dc-chip';

              return (
                <article
                  key={account.id}
                  className="dc-account-card"
                  data-account-id={account.id}
                  data-account-provider={account.provider}
                  data-account-state={account.state}
                  aria-label={`${account.label} (${providerName})`}
                >
                  <div className="dc-account-head">
                    <div className="dc-account-identity">
                      <div className="dc-account-title-row">
                        <span className="dc-chip dc-chip-band">
                          {providerName}
                        </span>
                        <h6 className="dc-account-label">{account.label}</h6>
                        <span className={chipClass}>{stateMeta.label}</span>
                      </div>
                      <p className="dc-account-sub">
                        <span>
                          {account.state === 'syncing'
                            ? 'Syncing…'
                            : formatSyncTime(account.lastSyncedAt)}
                        </span>
                        {account.state !== 'reconnectRequired' &&
                          account.state !== 'disconnectFailed' && (
                            <button
                              type="button"
                              className="icon-button dc-sync-icon"
                              aria-label={`Sync ${account.label} now`}
                              title="Sync now"
                              disabled={accountBusy || waitUntil !== null}
                              onClick={() => onSyncAccount(account.id)}
                            >
                              <RefreshCw
                                size={13}
                                aria-hidden="true"
                                className={
                                  account.state === 'syncing'
                                    ? 'is-spinning'
                                    : undefined
                                }
                              />
                            </button>
                          )}
                      </p>
                    </div>

                    <div className="dc-account-actions">
                      {account.state === 'reconnectRequired' ? (
                        providers.includes(account.provider) && (
                          <button
                            type="button"
                            className="primary-button"
                            disabled={status.connecting}
                            onClick={() => onConnect(account.provider)}
                          >
                            Reconnect {providerName}
                          </button>
                        )
                      ) : account.state === 'disconnectFailed' ? (
                        <button
                          type="button"
                          className="secondary-button dc-danger-btn"
                          disabled={accountBusy}
                          onClick={() => onDisconnectAccount(account.id)}
                        >
                          Retry disconnect
                        </button>
                      ) : null}

                      {account.state !== 'disconnectFailed' &&
                        !confirmingDisconnect && (
                          <button
                            type="button"
                            className="text-button"
                            data-disconnect={account.id}
                            disabled={status.connecting}
                            onClick={(event) => {
                              dropSecondPress(event.nativeEvent);
                              focusAfter.current = '[data-keep-connected]';
                              setConfirmDisconnectId(account.id);
                            }}
                          >
                            Disconnect…
                          </button>
                        )}
                    </div>
                  </div>

                  {account.state === 'reconnectRequired' && (
                    <div className="dc-banner is-danger" role="alert">
                      <p className="dc-banner-title">
                        {providerName} needs reconnection
                      </p>
                      <p>
                        {providers.includes(account.provider)
                          ? account.lastIssue ||
                            'Access expired or was revoked. Reconnecting with the same verified account keeps your selected calendars and leaves any new calendars unselected.'
                          : `Signing in to ${providerName} again isn’t available in this version of TalkQTE. Disconnect removes this account and its saved calendars from this computer.`}
                      </p>
                    </div>
                  )}

                  {account.state === 'disconnectFailed' && (
                    <div className="dc-banner is-danger" role="alert">
                      <p className="dc-banner-title">
                        Could not finish disconnecting this account
                      </p>
                      <p>
                        {account.lastIssue ||
                          'TalkQTE could not clear credentials or finish disconnecting. Retry disconnect so no stale access remains.'}
                      </p>
                    </div>
                  )}

                  {account.resultsLimited && (
                    <div className="dc-banner is-amber" role="status">
                      <p className="dc-banner-title">
                        Update refused — calendar limit reached
                        {hasLoadedCalendar(account) &&
                          (account.calendarsNotLoaded > 0
                            ? ' (some calendars haven’t loaded)'
                            : ' (prior cache retained)')}
                      </p>
                      <p>
                        {account.lastIssue ||
                          `This account exceeded TalkQTE’s bounded sync caps (up to ${status.limits.maxCalendars} calendars or ${status.limits.maxEvents.toLocaleString()} events across this account). The partial update was rejected.`}
                      </p>
                    </div>
                  )}

                  {(waitUntil !== null ||
                    (!account.resultsLimited &&
                      account.state === 'stale' &&
                      account.lastIssue)) && (
                    <div className="dc-banner is-amber" role="status">
                      <p className="dc-banner-title">
                        {account.calendarsNotLoaded > 0
                          ? hasLoadedCalendar(account)
                            ? 'Some calendars haven’t loaded yet'
                            : 'Meetings haven’t loaded yet'
                          : waitUntil !== null || selectedCount === 0
                            ? 'Waiting to sync'
                            : 'Showing prior cached schedule'}
                      </p>
                      <p>
                        {waitUntil !== null
                          ? `${providerName} asked TalkQTE to wait. ${syncResumeText(waitUntil, nowMs)}`
                          : account.lastIssue}
                      </p>
                    </div>
                  )}

                  {confirmingDisconnect && (
                    <div
                      className="dc-banner is-danger"
                      role="group"
                      aria-label={`Confirm disconnecting ${account.label}`}
                    >
                      <p className="dc-banner-title">
                        Disconnect {account.label} from TalkQTE?
                      </p>
                      <p>
                        {account.provider === 'google'
                          ? 'Removes TalkQTE’s stored OAuth credentials and cached agenda events for this account and attempts to revoke TalkQTE’s Google grant. Your remote Google Calendar data is not modified. It also removes the fingerprints used to suggest a series; meetings you already linked stay linked.'
                          : 'Removes TalkQTE’s stored OAuth credentials and cached agenda events from this device. Your remote Microsoft Outlook data is not modified; remove app consent separately in your Microsoft account settings.'}
                      </p>
                      <div className="dc-account-actions">
                        <button
                          type="button"
                          className="secondary-button dc-danger-btn"
                          disabled={status.connecting}
                          onClick={(event) => {
                            dropSecondPress(event.nativeEvent);
                            focusAfter.current = '#direct-calendars-heading';
                            setConfirmDisconnectId(null);
                            onDisconnectAccount(account.id);
                          }}
                        >
                          Disconnect account
                        </button>
                        <button
                          type="button"
                          className="secondary-button"
                          data-keep-connected
                          onClick={(event) => {
                            dropSecondPress(event.nativeEvent);
                            focusAfter.current = `[data-disconnect="${CSS.escape(account.id)}"]`;
                            setConfirmDisconnectId(null);
                          }}
                        >
                          Keep connected
                        </button>
                      </div>
                    </div>
                  )}

                  {account.calendars.length > 0 && (
                    <fieldset className="dc-cal-fieldset">
                      <div className="dc-cal-legend-row">
                        <legend>Calendars</legend>
                      </div>

                      <div className="dc-cal-list">
                        {account.calendars.map((calendar) => {
                          const capBlocked =
                            !calendar.selected && atSelectedCap;
                          const checkboxDisabled =
                            accountBusy ||
                            account.state === 'disconnectFailed' ||
                            capBlocked;
                          return (
                            <label
                              key={calendar.id}
                              className={`dc-cal-option${checkboxDisabled ? ' is-disabled' : ''}`}
                            >
                              <span className="dc-cal-option-left">
                                <input
                                  type="checkbox"
                                  checked={calendar.selected}
                                  disabled={checkboxDisabled}
                                  onChange={(event) =>
                                    toggleCalendar(
                                      account,
                                      calendar.id,
                                      event.target.checked,
                                    )
                                  }
                                />
                                <span>{calendar.name}</span>
                              </span>
                            </label>
                          );
                        })}
                      </div>

                      {selectedCount === 0 ? (
                        <p className="dc-cal-hint" role="status">
                          Tick the calendars to show on Notebook Home.
                        </p>
                      ) : atSelectedCap ? (
                        <p className="dc-cal-hint" role="status">
                          That’s the most for one account (
                          {status.limits.maxSelectedCalendars}). Untick one to
                          choose another.
                        </p>
                      ) : null}
                    </fieldset>
                  )}
                </article>
              );
            })}
          </div>
        </div>
      )}
    </section>
  );
}
