import { useState } from 'react';
import { RefreshCw } from 'lucide-react';
import { formatClockTime } from '../lib/calendarAgenda';
import { notMacos, usePlatform } from '../lib/platform';
import {
  configuredDirectProviders,
  connectableProvidersPhrase,
  describeDirectAccountState,
  directProviderScopeSummary,
  formatDirectProviderName,
  selectedCalendarCount,
  type DirectCalendarAccount,
  type DirectCalendarProvider,
  type DirectCalendarStatus,
} from '../lib/directCalendar';
import './direct-calendar.css';

function formatSyncTime(epochMs: number | null): string {
  if (epochMs == null) return 'Not synced yet';
  return `Last synced ${formatClockTime(epochMs)}`;
}

/** Moves to the Apple Calendar option in the "Calendar & call prompts"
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

/** The Google sign-in client is in Google's Testing stage (see
 * docs/calendar-signin-setup.md, "What Testing means for you"): Google shows
 * its unverified-app page first, and access lasts seven days after consent.
 * Set to false once Google has verified the app. */
const GOOGLE_SIGNIN_IN_TESTING = true;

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
  connectFailure = null,
  selectionSavedAccountId,
  onConnect,
  onCancelConnect,
  onSelectCalendars,
  onSyncAccount,
  onSetAutoSync,
  onDisconnectAccount,
}: {
  status: DirectCalendarStatus;
  backendRegistered: boolean;
  busyAccountIds: Readonly<Record<string, boolean>>;
  actionError: string;
  /** The last sign-in that failed, shown on that provider's card. */
  connectFailure?: { provider: DirectCalendarProvider; message: string } | null;
  selectionSavedAccountId: string | null;
  onConnect: (provider: DirectCalendarProvider) => void;
  onCancelConnect: () => void;
  onSelectCalendars: (accountId: string, calendarIds: string[]) => void;
  onSyncAccount: (accountId: string) => void;
  onSetAutoSync: (accountId: string, enabled: boolean) => void;
  onDisconnectAccount: (accountId: string) => void;
}) {
  const [confirmDisconnectId, setConfirmDisconnectId] = useState<string | null>(
    null,
  );
  const platform = usePlatform();

  const atAccountCap = status.accounts.length >= status.limits.maxAccounts;
  // Only providers this build can sign in to are offered; one without a
  // client ID is hidden. Accounts already stored stay listed below.
  const providers = configuredDirectProviders(status, backendRegistered);
  const anyConfigured = providers.length > 0;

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
      className="setting dc-root"
      aria-labelledby="direct-calendars-heading"
    >
      <div className="dc-header">
        <h2 id="direct-calendars-heading" tabIndex={-1}>
          Connected calendars
        </h2>
        {anyConfigured ? (
          <p className="dc-copy">
            Sign in to {connectableProvidersPhrase(providers)} in your browser
            with read-only access. Add up to {status.limits.maxAccounts} work or
            personal accounts and choose which calendars appear on Notebook
            Home.
          </p>
        ) : notMacos(platform) ? (
          <p className="dc-copy dc-unavailable-line" role="note">
            Calendar sign-in isn’t available in this version of TalkQTE yet.
          </p>
        ) : (
          <div className="dc-alternative" role="note">
            <p>
              Calendar sign-in isn’t available in this version of TalkQTE yet.
              To see upcoming meetings, turn on “Use macOS Calendar for upcoming
              meetings” below. It reads Apple Calendar on this Mac, which can
              include Google and Outlook calendars you have added there, and
              nothing is uploaded.
            </p>
            <button
              type="button"
              className="secondary-button"
              onClick={showMacCalendarOption}
            >
              Go to the macOS Calendar option
            </button>
          </div>
        )}
        {(anyConfigured || status.accounts.length > 0) && (
          <p className="dc-boundary-note">
            <strong>Read-only schedule metadata only.</strong> TalkQTE reads
            upcoming titles, times, and recognized meeting links across a{' '}
            {status.limits.windowDays}-day window—never attendees or
            descriptions. Connecting a calendar never starts audio capture or
            shares calendar data with AI cue models.
          </p>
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
                any time. Sign-in tokens stay in this Mac’s keychain.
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
                      <h3>{name}</h3>
                    </div>
                    <span className={chip.cls}>{chip.label}</span>
                  </div>
                  <p className="dc-provider-scope">
                    Read-only. Never reads attendees or descriptions, and never
                    changes your calendar.
                  </p>
                  <details className="settings-more dc-provider-permissions">
                    <summary>Permissions requested</summary>
                    <p>{directProviderScopeSummary(provider)}</p>
                  </details>
                </div>

                {provider === 'google' && GOOGLE_SIGNIN_IN_TESTING && (
                  <p id="dc-google-signin-note" className="dc-provider-note">
                    Google first shows a page saying it hasn’t verified TalkQTE
                    yet; choose Advanced, then continue. While sign-in is in
                    Google’s testing stage, Google asks you to sign in again
                    every seven days, and TalkQTE shows Reconnect when it does.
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
                      provider === 'google' && GOOGLE_SIGNIN_IN_TESTING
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
            <h3>Connected accounts</h3>
            <span className="dc-accounts-meta">
              {status.accounts.length} of {status.limits.maxAccounts} accounts ·
              up to {status.limits.maxSelectedCalendars} calendars per account
            </span>
          </div>

          <div className="dc-account-list">
            {status.accounts.map((account) => {
              const providerName = formatDirectProviderName(account.provider);
              const stateMeta = describeDirectAccountState(account);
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
                        <h4 className="dc-account-label">{account.label}</h4>
                        <span className={chipClass}>{stateMeta.label}</span>
                      </div>
                      <p className="dc-account-sub">
                        {formatSyncTime(account.lastSyncedAt)} · {selectedCount}{' '}
                        of {account.calendars.length} calendars selected (max{' '}
                        {status.limits.maxSelectedCalendars})
                        {account.nextSyncAt != null &&
                          ` · ${account.autoSyncEnabled ? 'Next sync' : 'Next allowed sync'} ${formatClockTime(account.nextSyncAt)}`}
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
                      ) : (
                        <button
                          type="button"
                          className="secondary-button"
                          disabled={accountBusy || selectedCount === 0}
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
                          {account.state === 'syncing'
                            ? 'Syncing…'
                            : 'Sync now'}
                        </button>
                      )}

                      {account.state !== 'disconnectFailed' &&
                        !confirmingDisconnect && (
                          <button
                            type="button"
                            className="text-button"
                            disabled={status.connecting}
                            onClick={() => setConfirmDisconnectId(account.id)}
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
                        Update refused — calendar limit reached (prior cache
                        retained)
                      </p>
                      <p>
                        {account.lastIssue ||
                          `This account exceeded TalkQTE’s bounded sync caps (up to ${status.limits.maxCalendars} calendars or ${status.limits.maxEvents.toLocaleString()} events across this account). The partial update was rejected and your previous cached schedule is retained without claiming completeness.`}
                      </p>
                    </div>
                  )}

                  {!account.resultsLimited &&
                    account.state === 'stale' &&
                    account.lastIssue && (
                      <div className="dc-banner is-amber" role="status">
                        <p className="dc-banner-title">
                          Showing prior cached schedule
                        </p>
                        <p>{account.lastIssue}</p>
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
                          ? 'Removes TalkQTE’s stored OAuth credentials and cached agenda events for this account and attempts to revoke TalkQTE’s Google grant. Your remote Google Calendar data is not modified.'
                          : 'Removes TalkQTE’s stored OAuth credentials and cached agenda events from this device. Your remote Microsoft Outlook data is not modified; remove app consent separately in your Microsoft account settings.'}
                      </p>
                      <div className="dc-account-actions">
                        <button
                          type="button"
                          className="secondary-button dc-danger-btn"
                          disabled={status.connecting}
                          onClick={() => {
                            setConfirmDisconnectId(null);
                            onDisconnectAccount(account.id);
                          }}
                        >
                          Disconnect account
                        </button>
                        <button
                          type="button"
                          className="secondary-button"
                          onClick={() => setConfirmDisconnectId(null)}
                        >
                          Keep connected
                        </button>
                      </div>
                    </div>
                  )}

                  <div className="dc-autosync-row">
                    <label className="dc-autosync-label">
                      <input
                        type="checkbox"
                        checked={account.autoSyncEnabled}
                        disabled={
                          accountBusy ||
                          account.state === 'reconnectRequired' ||
                          account.state === 'disconnectFailed' ||
                          selectedCount === 0
                        }
                        onChange={(event) =>
                          onSetAutoSync(account.id, event.target.checked)
                        }
                      />
                      <span>
                        Keep calendar synced automatically (every 5 min while
                        open)
                      </span>
                    </label>
                    <p className="dc-cal-hint">
                      {account.autoSyncEnabled
                        ? account.nextSyncAt != null
                          ? `Auto-sync on · next check at ${formatClockTime(account.nextSyncAt)}. Resets to off on app restart; never starts capture or AI processing.`
                          : 'Auto-sync on (every 5 minutes while TalkQTE is open). Resets to off on app restart; never starts capture or AI processing.'
                        : 'Off by default, and turns off again when TalkQTE restarts. Your selected calendars are kept.'}
                    </p>
                  </div>

                  {account.calendars.length > 0 && (
                    <fieldset className="dc-cal-fieldset">
                      <div className="dc-cal-legend-row">
                        <legend>Selected calendars</legend>
                        <span className="dc-cal-cap">
                          {selectedCount} of{' '}
                          {status.limits.maxSelectedCalendars} selected
                        </span>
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
                          No calendars selected. Choose up to{' '}
                          {status.limits.maxSelectedCalendars} calendars, then
                          press Sync now.
                        </p>
                      ) : atSelectedCap ? (
                        <p className="dc-cal-hint" role="status">
                          Maximum of {status.limits.maxSelectedCalendars}{' '}
                          selected calendars reached for this account. Uncheck
                          one to select another.
                        </p>
                      ) : selectionSavedAccountId === account.id ? (
                        <p className="dc-cal-hint" role="status">
                          Calendar selection saved locally without a network
                          call. Press Sync now to fetch newly selected
                          calendars.
                        </p>
                      ) : (
                        <p className="dc-cal-hint">
                          Selections save on this Mac. Press Sync now to refresh
                          events.
                        </p>
                      )}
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
