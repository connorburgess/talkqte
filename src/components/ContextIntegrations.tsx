import { useId, useState } from 'react';
import {
  describeCoverageCode,
  describeSyncState,
  formatUtcTimestamp,
  type FirefliesDateWindow,
  type FirefliesSelection,
  type IntegrationProviderSnapshot,
  type ProviderId,
} from '../lib/integrationCatalog';
import './context-integrations.css';

export interface ContextIntegrationsProps {
  providers: IntegrationProviderSnapshot[];
  /** False until native coordinator commands & verified provider bindings ship. */
  backendActivated: boolean;
  /** Optional busy/error state for live wired host commands. */
  busyProvider?: ProviderId | null;
  actionError?: string;
  onConnectFireflies?: (
    apiKey: string | null,
    selection: FirefliesSelection,
    dateWindow: FirefliesDateWindow,
  ) => void | Promise<void>;
  onToggleAutoSync?: (provider: ProviderId, enabled: boolean) => void;
  onSyncNow?: (provider: ProviderId) => void;
  onPauseSync?: (provider: ProviderId) => void;
  onStopScan?: (provider: ProviderId) => void;
  onRetry?: (provider: ProviderId) => void;
  onDisconnect?: (provider: ProviderId) => void;
  onDeleteLocalArchive?: (provider: ProviderId) => void;
  onChangeAccessScope?: (provider: ProviderId, accessScope: string) => void;
  onOpenImportedContext?: () => void;
}

/**
 * Isolated Direction C panel for Granola & Fireflies continual context
 * importing, partial coverage disclosures, strictly separate disconnect vs
 * delete-local archive controls, and unbuilt outbound/embedded disclosures.
 */
export function ContextIntegrations({
  providers,
  backendActivated,
  busyProvider = null,
  actionError = '',
  onConnectFireflies,
  onToggleAutoSync,
  onSyncNow,
  onPauseSync,
  onStopScan,
  onRetry,
  onDisconnect,
  onDeleteLocalArchive,
  onChangeAccessScope,
  onOpenImportedContext,
}: ContextIntegrationsProps) {
  const headingId = useId();
  const [confirmDisconnect, setConfirmDisconnect] = useState<ProviderId | null>(
    null,
  );
  const [confirmDelete, setConfirmDelete] = useState<ProviderId | null>(null);
  const [statusNotice, setStatusNotice] = useState('');
  const [ffSelection, setFfSelection] =
    useState<FirefliesSelection>('OwnedMeetings');
  const [ffDateWindow, setFfDateWindow] =
    useState<FirefliesDateWindow>('Last30CreationDays');
  const [ffApiKeyDraft, setFfApiKeyDraft] = useState('');

  const anyActivated =
    backendActivated || providers.some((p) => p.providerActivated === true);

  return (
    <section
      className="ci-root"
      aria-labelledby={headingId}
      data-backend-activated={anyActivated ? 'true' : 'false'}
    >
      <div className="ci-section">
        <div className="ci-section-head">
          <div className="ci-heading-row">
            <h2 id={headingId}>Granola &amp; Fireflies Context Integrations</h2>
            {!anyActivated && (
              <span className="ci-chip ci-chip-amber">
                <span className="ci-dot" aria-hidden="true" />
                Designed, not built · Activation pending
              </span>
            )}
          </div>
          <p className="ci-copy">
            Continual syncing builds a local, dated, deduplicated archive on
            this computer. Syncing never implies complete provider history,
            never sends your archive to a cloud cue model without separate{' '}
            <strong>Cue processing → Review processing</strong> approval, and
            never writes back to Granola or Fireflies automatically.
          </p>
        </div>

        {!anyActivated && (
          <div className="ci-banner is-amber" role="status">
            <p className="ci-banner-title">
              Continual sync backend is not activated yet
            </p>
            <p>
              No production sync command, background timer, credential store, or
              automatic archive ingestion is active in this build. Live
              activation controls stay disabled until verified provider bindings
              and native coordinator commands ship.
            </p>
          </div>
        )}

        {actionError && (
          <div className="ci-banner is-danger" role="alert">
            <p>{actionError}</p>
          </div>
        )}

        {statusNotice && (
          <div className="ci-banner" role="status">
            <p>{statusNotice}</p>
          </div>
        )}

        <div className="ci-provider-list">
          {providers.map((item) => {
            const stateMeta = describeSyncState(item.status.state);
            const providerActive = item.providerActivated ?? backendActivated;
            const isBusy = busyProvider === item.provider;
            const isConnected = item.status.state !== 'disconnected';
            const isVerifiedSession =
              item.credentialVerified ?? (isConnected && item.bindingVerified);
            const isFetching = item.status.state === 'fetching';
            const isBackoff = item.status.state === 'backoff';
            const isPaused = item.status.state === 'paused';
            const isFailed = item.status.state === 'failed';
            const needsReconnect = item.status.state === 'reconnectRequired';
            const scopeSelectId = `${headingId}-${item.provider}-scope`;
            const switchId = `${headingId}-${item.provider}-autosync`;
            const controlsDisabled = !providerActive || isBusy;
            const syncControlsDisabled =
              controlsDisabled ||
              (item.credentialVerified === false && !!onConnectFireflies);
            const supportsSeparateStopScan =
              item.capabilities?.supportsSeparateStopScan ?? true;
            const supportsLocalDelete =
              item.capabilities?.supportsLocalDelete ?? true;
            const supportsDetailAndEdit =
              item.capabilities?.supportsDetailAndEdit ?? true;
            const savedUnverifiedRestart =
              item.keyState === 'saved' && item.credentialVerified === false;
            const platformKeystoreUnsupported =
              item.keyStoreKind != null &&
              item.keyStoreKind !== 'keychain' &&
              item.authKind === 'api_key';
            const showFirefliesConnectForm =
              item.provider === 'fireflies' &&
              providerActive &&
              !!onConnectFireflies &&
              !isVerifiedSession &&
              !platformKeystoreUnsupported;

            return (
              <article
                key={item.provider}
                className="ci-provider"
                aria-label={`${item.displayName} integration`}
                data-provider={item.provider}
                data-sync-state={item.status.state}
              >
                <div className="ci-provider-head">
                  <div className="ci-provider-title">
                    <h3>{item.displayName}</h3>
                    <span
                      className={
                        stateMeta.tone === 'amber'
                          ? 'ci-chip ci-chip-amber'
                          : stateMeta.tone === 'danger'
                            ? 'ci-chip ci-chip-danger'
                            : 'ci-chip'
                      }
                    >
                      {stateMeta.tone !== 'neutral' && (
                        <span className="ci-dot" aria-hidden="true" />
                      )}
                      {stateMeta.label}
                    </span>
                    <span className="ci-chip ci-chip-band">
                      {item.authLabel}
                    </span>
                    <span
                      className={
                        item.transcriptEntitlement === 'planLimited'
                          ? 'ci-chip ci-chip-danger'
                          : 'ci-chip ci-chip-band'
                      }
                    >
                      {item.transcriptEntitlement === 'available'
                        ? 'Transcripts: Available'
                        : item.transcriptEntitlement === 'planLimited'
                          ? 'Transcripts: Plan-limited'
                          : 'Transcripts: Unverified'}
                    </span>
                  </div>

                  <div className="ci-actions">
                    {isFetching && (
                      <>
                        <button
                          type="button"
                          className="secondary-button"
                          disabled={controlsDisabled}
                          onClick={() => {
                            onPauseSync?.(item.provider);
                            setStatusNotice(
                              `Paused ${item.displayName} sync. Local copies remain available.`,
                            );
                          }}
                        >
                          Pause sync
                        </button>
                        {supportsSeparateStopScan && (
                          <button
                            type="button"
                            className="secondary-button"
                            disabled={controlsDisabled}
                            onClick={() => {
                              onStopScan?.(item.provider);
                              setStatusNotice(
                                `Stopped ${item.displayName} scan. Committed pages stay retained locally.`,
                              );
                            }}
                          >
                            Stop scan
                          </button>
                        )}
                      </>
                    )}

                    {!isFetching && isConnected && !needsReconnect && (
                      <>
                        <button
                          type="button"
                          className="secondary-button"
                          disabled={syncControlsDisabled || isBackoff}
                          onClick={() => {
                            if (isFailed) onRetry?.(item.provider);
                            else onSyncNow?.(item.provider);
                            setStatusNotice(
                              `Requested ${item.displayName} scan.`,
                            );
                          }}
                        >
                          {isFailed ? 'Retry scan' : 'Check now'}
                        </button>
                        <button
                          type="button"
                          className="secondary-button"
                          disabled={syncControlsDisabled}
                          onClick={() => {
                            if (isPaused)
                              onToggleAutoSync?.(item.provider, true);
                            else onPauseSync?.(item.provider);
                            setStatusNotice(
                              isPaused
                                ? `Resumed ${item.displayName} sync.`
                                : `Paused ${item.displayName} sync.`,
                            );
                          }}
                        >
                          {isPaused ? 'Resume sync' : 'Pause sync'}
                        </button>
                      </>
                    )}

                    {needsReconnect && (
                      <button
                        type="button"
                        className="primary-button"
                        disabled={controlsDisabled}
                        onClick={() => {
                          onRetry?.(item.provider);
                          setStatusNotice(
                            `Reconnect requested for ${item.displayName}.`,
                          );
                        }}
                      >
                        {item.authKind === 'api_key'
                          ? 'Replace API key'
                          : `Reconnect ${item.displayName}`}
                      </button>
                    )}

                    {isConnected && (
                      <button
                        type="button"
                        className="text-button"
                        disabled={controlsDisabled}
                        onClick={() => {
                          setConfirmDelete(null);
                          setConfirmDisconnect(item.provider);
                        }}
                      >
                        Disconnect…
                      </button>
                    )}

                    {onOpenImportedContext && item.status.retainedCount > 0 && (
                      <button
                        type="button"
                        className="text-button"
                        onClick={onOpenImportedContext}
                      >
                        View in Meetings
                      </button>
                    )}
                  </div>
                </div>

                {!providerActive && anyActivated && (
                  <div className="ci-banner is-amber" role="status">
                    <p className="ci-banner-title">
                      {item.displayName} continual sync is not activated yet
                    </p>
                    <p>
                      Continual {item.displayName} archive syncing awaits a
                      verified workspace binding and native coordinator
                      commands. Manual per-session {item.displayName} import
                      remains available in Notebook → Prior context.
                    </p>
                  </div>
                )}

                {showFirefliesConnectForm && (
                  <form
                    className="ci-provider"
                    aria-label="Connect Fireflies account"
                    onSubmit={(event) => {
                      event.preventDefault();
                      const keyToSend = ffApiKeyDraft.trim();
                      if (!keyToSend) return;
                      setFfApiKeyDraft('');
                      void onConnectFireflies?.(
                        keyToSend,
                        ffSelection,
                        ffDateWindow,
                      );
                    }}
                  >
                    <div className="ci-provider-title">
                      <h4>
                        {savedUnverifiedRestart
                          ? 'Reconnect Fireflies (saved Keychain key available)'
                          : 'Connect Fireflies (API key)'}
                      </h4>
                      <span className="ci-chip ci-chip-band">
                        Starts paused after verify
                      </span>
                    </div>
                    <p className="ci-copy">
                      Verifies your Fireflies account identity (
                      <code>user_id</code>) only; connecting stays paused and
                      starts no archive scan until you press Check now or opt in
                      to continual sync.
                    </p>
                    <div className="ci-field-grid">
                      <div className="ci-field">
                        <label htmlFor={`${headingId}-ff-selection`}>
                          Account API view scope
                        </label>
                        <select
                          id={`${headingId}-ff-selection`}
                          value={ffSelection}
                          disabled={isBusy}
                          onChange={(event) =>
                            setFfSelection(
                              event.target.value as FirefliesSelection,
                            )
                          }
                        >
                          <option value="OwnedMeetings">
                            Owned meetings (OwnedMeetings)
                          </option>
                          <option value="AllAccessibleMeetings">
                            All accessible meetings (AllAccessibleMeetings)
                          </option>
                        </select>
                        <span className="ci-help">
                          Explicitly scoped to your account API view—never
                          implicitly team-wide.
                        </span>
                      </div>

                      <div className="ci-field">
                        <label htmlFor={`${headingId}-ff-window`}>
                          Acquisition window (by transcript creation date)
                        </label>
                        <select
                          id={`${headingId}-ff-window`}
                          value={ffDateWindow}
                          disabled={isBusy}
                          onChange={(event) =>
                            setFfDateWindow(
                              event.target.value as FirefliesDateWindow,
                            )
                          }
                        >
                          <option value="Last30CreationDays">
                            Records created in last 30 days
                          </option>
                          <option value="AllAvailableCreationDates">
                            All available creation dates
                          </option>
                        </select>
                        <span className="ci-help">
                          Filters by Fireflies transcript creation date, never
                          actual meeting date; older retained entries stay
                          intact as the window moves.
                        </span>
                      </div>
                    </div>

                    {savedUnverifiedRestart && (
                      <div className="ci-actions">
                        <button
                          type="button"
                          className="primary-button"
                          disabled={isBusy}
                          onClick={() => {
                            setFfApiKeyDraft('');
                            void onConnectFireflies?.(
                              null,
                              ffSelection,
                              ffDateWindow,
                            );
                          }}
                        >
                          Reconnect using saved Keychain key
                        </button>
                      </div>
                    )}

                    <div className="ci-field">
                      <label htmlFor={`${headingId}-ff-apikey`}>
                        {savedUnverifiedRestart
                          ? 'Or enter a replacement Fireflies API key'
                          : 'Fireflies API key'}
                      </label>
                      <input
                        id={`${headingId}-ff-apikey`}
                        type="password"
                        autoComplete="off"
                        spellCheck={false}
                        placeholder="Paste your Fireflies API key"
                        disabled={isBusy}
                        value={ffApiKeyDraft}
                        onChange={(event) =>
                          setFfApiKeyDraft(event.target.value)
                        }
                      />
                      <span className="ci-help">
                        Stored in macOS login Keychain on verify; cleared from
                        the interface immediately after submission.
                      </span>
                    </div>

                    <div className="ci-actions">
                      <button
                        type="submit"
                        className={
                          savedUnverifiedRestart
                            ? 'secondary-button'
                            : 'primary-button'
                        }
                        disabled={isBusy || !ffApiKeyDraft.trim()}
                      >
                        {isBusy
                          ? 'Verifying…'
                          : savedUnverifiedRestart
                            ? 'Verify & save replacement key'
                            : 'Verify & connect Fireflies'}
                      </button>
                    </div>
                  </form>
                )}

                <div className="ci-meta-line">
                  <span>
                    Binding:{' '}
                    <strong>
                      {item.bindingLabel ?? 'Not bound to an account'}
                    </strong>
                  </span>
                  <span>
                    Retained locally:{' '}
                    <strong>
                      {item.status.retainedCount}{' '}
                      {item.status.retainedCount === 1
                        ? 'canonical meeting'
                        : 'canonical meetings'}
                    </strong>
                  </span>
                  {item.status.unavailableCount > 0 && (
                    <span>
                      Unavailable at provider:{' '}
                      <strong>{item.status.unavailableCount}</strong>
                    </span>
                  )}
                  <span>
                    Last scan:{' '}
                    <strong>
                      {formatUtcTimestamp(item.status.lastScanAtMs)}
                    </strong>
                  </span>
                  {item.scanCounts && (
                    <span>
                      Latest scan:{' '}
                      <strong>
                        +{item.scanCounts.newlyImported} new ·{' '}
                        {item.scanCounts.updated} updated ·{' '}
                        {item.scanCounts.unchanged} unchanged
                      </strong>
                    </span>
                  )}
                </div>

                {isFetching && (
                  <div className="ci-banner is-amber" role="status">
                    <p className="ci-banner-title">
                      Scanning page {Math.max(1, item.status.pagesInScan)}…
                    </p>
                    <div
                      className="ci-progress-track"
                      role="progressbar"
                      aria-label={`${item.displayName} scan progress`}
                      aria-valuetext={`Page ${Math.max(1, item.status.pagesInScan)} in scan, ${item.status.retainedCount} canonical meetings retained locally`}
                    >
                      <div
                        className="ci-progress-fill"
                        style={{ width: '50%' }}
                      />
                    </div>
                    <p>
                      Repeated or overlapping pages deduplicate by provider
                      source ID. Stopping keeps committed entries locally and
                      discards any in-flight page.
                    </p>
                  </div>
                )}

                {isBackoff && (
                  <div className="ci-banner is-amber" role="status">
                    <p className="ci-banner-title">
                      Rate limit active — honoring provider Retry-After
                    </p>
                    <p>
                      Next allowed attempt:{' '}
                      <strong>
                        {formatUtcTimestamp(item.status.nextAttemptAtMs)}
                      </strong>
                      . Retry deadlines persist across Stop, Disconnect,
                      re-enable, and app restart—TalkQTE never shortens provider
                      rate-limit waits (including multi-hour daily waits). Your{' '}
                      {item.status.retainedCount} local meetings stay
                      searchable, and live sessions remain unaffected.
                    </p>
                  </div>
                )}

                {!isBackoff &&
                  (isPaused || !isConnected || isFailed) &&
                  item.status.nextAttemptAtMs != null && (
                    <div className="ci-banner" role="status">
                      <p className="ci-banner-title">
                        Persisted provider retry deadline retained
                      </p>
                      <p>
                        Next allowed attempt:{' '}
                        <strong>
                          {formatUtcTimestamp(item.status.nextAttemptAtMs)}
                        </strong>
                        . Deadlines from earlier requests (including cancelled
                        in-flight calls) persist across Stop, Disconnect, and
                        restart so provider quotas are honored.
                      </p>
                    </div>
                  )}

                {isFailed && (
                  <div className="ci-banner is-danger" role="alert">
                    <p className="ci-banner-title">
                      Could not reach {item.displayName}
                    </p>
                    <p>
                      The network may be offline or the provider timed out. No
                      local copies were modified or deleted, and live sessions
                      continue normally.
                    </p>
                  </div>
                )}

                {needsReconnect && (
                  <div className="ci-banner is-danger" role="alert">
                    <p className="ci-banner-title">
                      {item.displayName} requires reconnection
                    </p>
                    <p>
                      Credentials expired, access was revoked, or the verified
                      workspace binding changed. Sync halted safely without
                      mixing archives; your {item.status.retainedCount} local
                      copies remain untouched until you delete them.
                    </p>
                  </div>
                )}

                <div className="ci-toggle-row">
                  <div className="ci-toggle-copy">
                    <label htmlFor={switchId}>
                      <strong>
                        Opt-in continual local archive sync ({item.displayName})
                      </strong>
                    </label>
                    <span>
                      Off by default. Periodically updates your local archive
                      only; never sends notes or transcripts to a cue model.
                    </span>
                  </div>
                  <input
                    id={switchId}
                    type="checkbox"
                    role="switch"
                    className="ci-switch"
                    checked={item.autoSyncOptIn}
                    disabled={syncControlsDisabled || !isConnected}
                    onChange={(event) => {
                      onToggleAutoSync?.(item.provider, event.target.checked);
                      setStatusNotice(
                        event.target.checked
                          ? `Enabled continual sync for ${item.displayName}.`
                          : `Turned off continual sync for ${item.displayName}.`,
                      );
                    }}
                  />
                </div>

                {item.accessScopeOptions &&
                  item.accessScopeOptions.length > 0 &&
                  !showFirefliesConnectForm && (
                    <div className="ci-field">
                      <label htmlFor={scopeSelectId}>
                        {item.displayName} access scope &amp; window
                      </label>
                      <select
                        id={scopeSelectId}
                        value={item.accessScope}
                        disabled={controlsDisabled || !onChangeAccessScope}
                        onChange={(event) => {
                          onChangeAccessScope?.(
                            item.provider,
                            event.target.value,
                          );
                        }}
                      >
                        {item.accessScopeOptions.map((option) => (
                          <option key={option.value} value={option.value}>
                            {option.label}
                          </option>
                        ))}
                      </select>
                      <span className="ci-help">
                        Access scope is part of catalog identity so owned and
                        all-accessible scopes never widen silently.
                      </span>
                    </div>
                  )}

                <div className="ci-banner">
                  <p className="ci-banner-title">
                    Window, transcript entitlement &amp; partial coverage
                  </p>
                  <ul className="ci-list-bullets">
                    <li>
                      <strong>Window:</strong> {item.timeWindowLabel}.
                    </li>
                    <li>
                      <strong>Transcripts:</strong>{' '}
                      {item.transcriptEntitlementDetail}
                    </li>
                    <li>
                      <strong>Rate limits:</strong> {item.rateLimitNote}
                    </li>
                    {item.status.coverage.map((code) => (
                      <li key={code}>
                        <code>{code}</code> — {describeCoverageCode(code)}
                      </li>
                    ))}
                  </ul>
                </div>

                {item.manualExportNote && (
                  <p className="ci-copy">{item.manualExportNote}</p>
                )}

                {/* Inline Disconnect Confirmation (keeps local archive intact!) */}
                {confirmDisconnect === item.provider && (
                  <div
                    className="ci-banner is-amber"
                    role="group"
                    aria-label={`Confirm disconnecting ${item.displayName}`}
                  >
                    <p className="ci-banner-title">
                      Disconnect {item.displayName}? (Keeps local archive)
                    </p>
                    <p>
                      Stops future sync and clears credentials. Your{' '}
                      <strong>
                        {item.status.retainedCount} locally archived{' '}
                        {item.displayName}{' '}
                        {item.status.retainedCount === 1
                          ? 'meeting'
                          : 'meetings'}
                      </strong>{' '}
                      (and any local summary edits) stay on this computer until
                      you separately delete them.
                    </p>
                    <div className="ci-actions">
                      <button
                        type="button"
                        className="primary-button"
                        onClick={() => {
                          onDisconnect?.(item.provider);
                          setConfirmDisconnect(null);
                          setStatusNotice(
                            `${item.displayName} disconnected. Local archive (${item.status.retainedCount}) kept intact.`,
                          );
                        }}
                      >
                        Disconnect {item.displayName}
                      </button>
                      <button
                        type="button"
                        className="secondary-button"
                        onClick={() => setConfirmDisconnect(null)}
                      >
                        Cancel
                      </button>
                    </div>
                  </div>
                )}

                {savedUnverifiedRestart && (
                  <div className="ci-banner is-amber" role="status">
                    <p className="ci-banner-title">
                      Saved key present — paused after restart (zero credential
                      reads)
                    </p>
                    <p>
                      Restart restores local metadata paused without reading
                      your saved key or making network calls. Reconnect
                      explicitly (reusing the saved key or entering a new one)
                      and re-enable sync when ready.
                    </p>
                  </div>
                )}

                {platformKeystoreUnsupported && (
                  <div className="ci-banner is-danger" role="status">
                    <p className="ci-banner-title">
                      Credential storage unavailable on this platform
                    </p>
                    <p>
                      First native host slice supports macOS login Keychain
                      only; Windows Credential Manager and Linux Secret Service
                      support remain unbuilt, so no network request is sent.
                    </p>
                  </div>
                )}

                {providerActive && !supportsDetailAndEdit && (
                  <div className="ci-banner" role="note">
                    <p className="ci-banner-title">
                      Bounded host slice — metadata listing, summaries read on
                      request
                    </p>
                    <p>
                      Pause stops scans and discards pending pages (no separate
                      Stop scan command). In Meetings → Imported context you can
                      read one selected meeting's stored summary; transcript
                      reads, local summary edit/revert IPC, and local archive
                      deletion remain visibly unavailable.
                    </p>
                  </div>
                )}

                {/* Strictly separate Delete Local Archive action + inline confirm */}
                {item.status.retainedCount > 0 && !supportsLocalDelete && (
                  <div className="ci-actions">
                    <button
                      type="button"
                      className="secondary-button ci-danger-button"
                      disabled
                    >
                      Delete local {item.displayName} archive (not wired yet)
                    </button>
                    <span className="ci-help">
                      Local archive deletion IPC is not included in the bounded
                      host slice yet. Disconnecting still leaves retained
                      metadata and summaries readable locally.
                    </span>
                  </div>
                )}

                {item.status.retainedCount > 0 &&
                  supportsLocalDelete &&
                  confirmDelete !== item.provider && (
                    <div className="ci-actions">
                      <button
                        type="button"
                        className="secondary-button ci-danger-button"
                        disabled={controlsDisabled}
                        onClick={() => {
                          setConfirmDisconnect(null);
                          setConfirmDelete(item.provider);
                        }}
                      >
                        Delete local {item.displayName} archive…
                      </button>
                      <span className="ci-help">
                        Separate from disconnecting; removes local copies only
                        and does not modify {item.displayName}.
                      </span>
                    </div>
                  )}

                {confirmDelete === item.provider && (
                  <div
                    className="ci-banner is-danger"
                    role="group"
                    aria-label={`Confirm deleting local ${item.displayName} archive`}
                  >
                    <p className="ci-banner-title">
                      Delete all {item.status.retainedCount} local{' '}
                      {item.displayName} meetings from this computer?
                    </p>
                    <p>
                      Removes every locally archived transcript, summary, note,
                      and local summary edit for {item.displayName}. This cannot
                      be undone. Your records inside {item.displayName} are
                      unaffected.
                    </p>
                    <div className="ci-actions">
                      <button
                        type="button"
                        className="secondary-button ci-danger-button"
                        onClick={() => {
                          onDeleteLocalArchive?.(item.provider);
                          setConfirmDelete(null);
                          setStatusNotice(
                            `Deleted local ${item.displayName} archive from this computer.`,
                          );
                        }}
                      >
                        Delete {item.status.retainedCount} local{' '}
                        {item.status.retainedCount === 1
                          ? 'meeting'
                          : 'meetings'}
                      </button>
                      <button
                        type="button"
                        className="secondary-button"
                        onClick={() => setConfirmDelete(null)}
                      >
                        Keep local meetings
                      </button>
                    </div>
                  </div>
                )}
              </article>
            );
          })}
        </div>
      </div>

      <hr className="ci-rule" />

      {/* Distinct Outbound & Embedded Disclosures (Designed, not built) */}
      <div
        className="ci-section"
        aria-label="Outbound cues and embedded display status"
      >
        <div className="ci-section-head">
          <div className="ci-heading-row">
            <h3>Outbound Cues &amp; Embedded Vendor Display</h3>
            <span className="ci-chip ci-chip-danger">
              <span className="ci-dot" aria-hidden="true" />
              Designed, not built · Unverified
            </span>
          </div>
          <p className="ci-copy">
            Inbound context importing does not enable two-way writeback or
            in-app rendering. Outbound cue sharing and embedded display are
            tracked separately with their own verification gates.
          </p>
        </div>

        <div className="ci-two-col">
          <article className="ci-provider">
            <div className="ci-provider-title">
              <h4>Outbound selected cues to vendor knowledge base</h4>
              <span className="ci-chip ci-chip-amber">Designed, not built</span>
            </div>
            <p className="ci-copy">
              Planned explicit review for sending selected TalkQTE cues into
              Granola private notes (paid append tool; schema and idempotency
              unverified) or exposing selected suggestions on demand through
              Fireflies’ official AskFred Custom MCP Connector (explicit OAuth
              2.0/API key toggle and disconnect). Outbound cues stay labeled as{' '}
              <strong>TalkQTE suggestions</strong> with provenance and status,
              never silently becoming meeting facts or decisions.
            </p>
          </article>

          <article className="ci-provider">
            <div className="ci-provider-title">
              <h4>Embedded live cues inside Granola &amp; Fireflies</h4>
              <span className="ci-chip ci-chip-danger">Unverified surface</span>
            </div>
            <p className="ci-copy">
              Distinct from TalkQTE’s standalone floating dock and from
              knowledge-base writeback. Neither Granola nor Fireflies currently
              establishes a third-party live cue renderer. If built later,
              embedded cues must stay ephemeral and never write unused
              suggestions into the host meeting record.
            </p>
          </article>
        </div>
      </div>
    </section>
  );
}
