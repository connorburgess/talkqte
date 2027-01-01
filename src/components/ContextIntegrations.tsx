import { useEffect, useId, useRef, useState } from 'react';
import {
  describeCoverageCode,
  describeSyncState,
  formatUtcTimestamp,
  type FirefliesDateWindow,
  type FirefliesSelection,
  type IntegrationProviderSnapshot,
  type ProviderId,
} from '../lib/integrationCatalog';
import { dropSecondPress } from '../lib/secondPress';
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
  /** Resolves false when the host refused or left files behind. */
  onDeleteLocalArchive?: (
    provider: ProviderId,
  ) => void | boolean | Promise<void | boolean>;
  onChangeAccessScope?: (provider: ProviderId, accessScope: string) => void;
  onOpenImportedContext?: () => void;
}

const DELETE_FAILURE_LABELS: Record<string, string> = {
  meetingContent:
    'meeting transcripts and summaries are still on this computer',
  unfinishedWrite:
    'an unfinished save holding meeting text is still on this computer',
  lockFile: 'an archive lock file is still there',
  otherFile: 'another archive file is still there',
  archiveFolder: 'an archive folder could not be removed',
  durability: 'the removal may not survive a sudden power loss',
  catalogReopen: 'the emptied archive could not be reopened',
};

function describeDeleteFailure(kind: string): string {
  return DELETE_FAILURE_LABELS[kind] ?? 'other archive files are still there';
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
  const [deleting, setDeleting] = useState<ProviderId | null>(null);
  // The outcome of the last delete, shown inside the provider's card where
  // the person pressed the button, not at the top of the page.
  const [deleteOutcome, setDeleteOutcome] = useState<{
    provider: ProviderId;
    kind: 'done' | 'refused';
    text: string;
    /** The failure list when the delete was pressed: unchanged afterwards
     * means the host refused; changed means files were left behind, which
     * the failure banner explains. */
    failuresBefore: string;
  } | null>(null);
  // Keyboard focus follows the Disconnect question: the safe answer when it
  // opens, back to Disconnect… when kept, the provider's name once it is gone.
  const root = useRef<HTMLElement>(null);
  const focusAfterDisconnect = useRef('');
  useEffect(() => {
    if (focusAfterDisconnect.current)
      root.current
        ?.querySelector<HTMLElement>(focusAfterDisconnect.current)
        ?.focus();
    focusAfterDisconnect.current = '';
  }, [confirmDisconnect]);
  const deleteTriggerRef = useRef<HTMLButtonElement | null>(null);
  const keepRef = useRef<HTMLButtonElement | null>(null);
  const outcomeRef = useRef<HTMLDivElement | null>(null);
  const failureRef = useRef<HTMLDivElement | null>(null);
  const focusAfter = useRef<'keep' | 'trigger' | 'outcome' | 'failure' | null>(
    null,
  );
  useEffect(() => {
    const target = focusAfter.current;
    if (!target) return;
    const el =
      target === 'keep'
        ? keepRef.current
        : target === 'trigger'
          ? deleteTriggerRef.current
          : target === 'outcome'
            ? (outcomeRef.current ?? failureRef.current)
            : failureRef.current;
    // The host's status can arrive a render after the reply; keep the
    // request until the element it names is on screen.
    if (!el) return;
    focusAfter.current = null;
    el.focus();
  });

  async function deleteLocalArchive(
    provider: ProviderId,
    label: string,
    failuresBefore: string[] | undefined,
  ) {
    const before = (failuresBefore ?? []).join('|');
    setDeleting(provider);
    setStatusNotice('');
    setDeleteOutcome(null);
    try {
      const ok = await onDeleteLocalArchive?.(provider);
      setConfirmDelete(null);
      if (ok !== false) {
        setDeleteOutcome({
          provider,
          kind: 'done',
          text: label,
          failuresBefore: before,
        });
        focusAfter.current = 'outcome';
      } else {
        // Files left behind show the failure banner; a refusal (a scan
        // still finishing) shows the host's reason in the card.
        setDeleteOutcome({
          provider,
          kind: 'refused',
          text: '',
          failuresBefore: before,
        });
        focusAfter.current = 'failure';
      }
    } finally {
      setDeleting(null);
    }
  }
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
      ref={root}
      className="ci-root"
      aria-labelledby={headingId}
      data-backend-activated={anyActivated ? 'true' : 'false'}
    >
      <div className="ci-section">
        <div className="ci-section-head">
          <div className="ci-heading-row">
            <h3 className="ci-section-heading" id={headingId}>
              Granola &amp; Fireflies Context Integrations
            </h3>
          </div>
          <p className="ci-copy">
            Sync keeps a dated copy of your Granola or Fireflies meetings on
            this computer. It may not include every meeting. Imported meetings
            are never sent to a cloud cue model without separate{' '}
            <strong>Cue processing → Review processing</strong> approval, and
            TalkQTE never writes back to Granola or Fireflies.
          </p>
        </div>

        {!anyActivated && (
          <div className="ci-banner is-amber" role="status">
            <p className="ci-banner-title">
              Automatic sync is not available yet
            </p>
            <p>
              These services cannot sync automatically in this version of
              TalkQTE, so their controls are off. You can still import notes for
              a session in Notebook → Prior context.
            </p>
          </div>
        )}

        {/* After a delete that did not finish, the card says why: the
            refusal note or the left-behind-files banner. */}
        {actionError && deleteOutcome?.kind !== 'refused' && (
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
            // A build without the connector reports an `unavailable` store too;
            // the not-available banner covers that case, so only an active
            // connector that cannot reach a supported key store says this.
            const platformKeystoreUnsupported =
              providerActive &&
              item.keyStoreKind != null &&
              item.keyStoreKind !== 'keychain' &&
              item.authKind === 'api_key';
            // Why the continual-sync switch cannot be used, said at the switch.
            const syncToggleReason = !providerActive
              ? `Not available for ${item.displayName} in this version of TalkQTE.`
              : !isConnected
                ? `Connect ${item.displayName} first.`
                : item.credentialVerified === false && !!onConnectFireflies
                  ? `Reconnect ${item.displayName} first.`
                  : '';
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
                    <h4
                      className="ci-part-heading"
                      data-provider-name={item.provider}
                      tabIndex={-1}
                    >
                      {item.displayName}
                    </h4>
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
                      {item.transcriptEntitlement === 'available'
                        ? 'Transcripts available'
                        : item.transcriptEntitlement === 'planLimited'
                          ? 'Transcripts depend on plan'
                          : 'Transcripts unverified'}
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

                    {isConnected && confirmDisconnect !== item.provider && (
                      <button
                        type="button"
                        className="text-button"
                        data-disconnect={item.provider}
                        disabled={controlsDisabled}
                        onClick={(event) => {
                          dropSecondPress(event.nativeEvent);
                          focusAfterDisconnect.current =
                            '[data-keep-connected]';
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

                {/* Asked right under the button; the local archive stays. */}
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
                      {item.provider === 'fireflies'
                        ? 'Stops sync and removes the saved API key from this Mac’s Keychain. The key is not revoked at Fireflies; revoke it there if you want. Your '
                        : 'Stops future sync and clears credentials. Your '}
                      <strong>
                        {item.status.retainedCount} locally archived{' '}
                        {item.displayName}{' '}
                        {item.status.retainedCount === 1
                          ? 'meeting'
                          : 'meetings'}
                      </strong>{' '}
                      (and any local summary edits) stay on this computer until
                      you delete them with Delete local {item.displayName}{' '}
                      archive.
                    </p>
                    <div className="ci-actions">
                      <button
                        type="button"
                        className="primary-button"
                        onClick={(event) => {
                          dropSecondPress(event.nativeEvent);
                          focusAfterDisconnect.current = `[data-provider-name="${item.provider}"]`;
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
                        data-keep-connected
                        onClick={(event) => {
                          dropSecondPress(event.nativeEvent);
                          focusAfterDisconnect.current = `[data-disconnect="${item.provider}"]`;
                          setConfirmDisconnect(null);
                        }}
                      >
                        Cancel
                      </button>
                    </div>
                  </div>
                )}

                {!providerActive && anyActivated && (
                  <div className="ci-banner is-amber" role="status">
                    <p className="ci-banner-title">
                      {item.displayName} sync is not available yet
                    </p>
                    <p>
                      Automatic {item.displayName} syncing is not in this
                      version of TalkQTE. You can import {item.displayName}{' '}
                      notes for a session in Notebook → Prior context.
                    </p>
                  </div>
                )}

                {savedUnverifiedRestart && (
                  <div className="ci-banner is-amber" role="status">
                    <p className="ci-banner-title">
                      Paused after restart. Reconnect to resume.
                    </p>
                    <p>
                      Your imported meetings are still here. TalkQTE has not
                      read your saved key or contacted {item.displayName} since
                      the restart; reconnect with the saved key or a new one,
                      then turn sync back on when you want it.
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
                      <h5 className="ci-item-heading">
                        {savedUnverifiedRestart
                          ? 'Reconnect Fireflies'
                          : 'Connect Fireflies'}
                      </h5>
                      <span className="ci-chip ci-chip-band">
                        Starts paused
                      </span>
                    </div>
                    <p className="ci-copy">
                      Connecting only checks which Fireflies account the key
                      belongs to. Nothing is imported until you press Check now
                      or turn on continual sync.
                    </p>
                    <div className="ci-field-grid">
                      <div className="ci-field">
                        <label htmlFor={`${headingId}-ff-selection`}>
                          Which meetings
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
                            Meetings you own
                          </option>
                          <option value="AllAccessibleMeetings">
                            All meetings you can access
                          </option>
                        </select>
                        <span className="ci-help">
                          Only what your own account can see, never your whole
                          team.
                        </span>
                      </div>

                      <div className="ci-field">
                        <label htmlFor={`${headingId}-ff-window`}>
                          How far back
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
                          Counted from when Fireflies created the transcript,
                          not the meeting date. Meetings already stored stay
                          when the window moves.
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

                    {(() => {
                      const keyEntry = (
                        <>
                          <div className="ci-field">
                            <label htmlFor={`${headingId}-ff-apikey`}>
                              {savedUnverifiedRestart
                                ? 'Replacement Fireflies API key'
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
                              Saved in your macOS login Keychain once verified,
                              and cleared from this field right away.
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
                        </>
                      );
                      // With a saved key, reconnecting with it is the main
                      // path; a different key is one step away.
                      return savedUnverifiedRestart ? (
                        <details className="settings-more ci-key-replace">
                          <summary>Use a different key</summary>
                          {keyEntry}
                        </details>
                      ) : (
                        keyEntry
                      );
                    })()}
                  </form>
                )}

                <div className="ci-meta-line">
                  <span>
                    Account:{' '}
                    <strong>{item.bindingLabel ?? 'Not connected'}</strong>
                  </span>
                  <span>
                    Stored on this computer:{' '}
                    <strong>
                      {item.status.retainedCount}{' '}
                      {item.status.retainedCount === 1 ? 'meeting' : 'meetings'}
                    </strong>
                  </span>
                  {item.status.unavailableCount > 0 && (
                    <span>
                      Unavailable at provider:{' '}
                      <strong>{item.status.unavailableCount}</strong>
                    </span>
                  )}
                  <span>
                    Last checked:{' '}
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
                      aria-valuetext={`Page ${Math.max(1, item.status.pagesInScan)} in scan, ${item.status.retainedCount} meetings stored on this computer`}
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
                    {syncToggleReason && (
                      <span id={`${switchId}-reason`} className="ci-help">
                        {syncToggleReason}
                      </span>
                    )}
                  </div>
                  <label className="switch-target">
                    <input
                      id={switchId}
                      aria-describedby={
                        syncToggleReason ? `${switchId}-reason` : undefined
                      }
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
                  </label>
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
                        Each scope keeps its own archive, so changing it never
                        adds meetings from a wider scope without asking.
                      </span>
                    </div>
                  )}

                <div className="ci-banner">
                  <p className="ci-banner-title">What sync covers</p>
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
                  </ul>
                  <details className="settings-more">
                    <summary>Technical details</summary>
                    <ul className="ci-list-bullets">
                      <li>
                        <strong>Connection:</strong> {item.authLabel}
                      </li>
                      {item.accountId && (
                        <li>
                          <strong>{item.displayName} account ID:</strong>{' '}
                          <code>{item.accountId}</code>. Support can need it to
                          tell two accounts apart.
                        </li>
                      )}
                      {item.status.coverage.map((code) => (
                        <li key={code}>{describeCoverageCode(code)}</li>
                      ))}
                    </ul>
                  </details>
                </div>

                {item.manualExportNote && (
                  <p className="ci-copy">{item.manualExportNote}</p>
                )}

                {platformKeystoreUnsupported && (
                  <div className="ci-banner is-danger" role="status">
                    <p className="ci-banner-title">
                      Key storage is not available on this platform yet
                    </p>
                    <p>
                      TalkQTE can keep this key only in the macOS Keychain, and
                      it is not available here. Nothing is saved or sent.
                    </p>
                  </div>
                )}

                {providerActive && !supportsDetailAndEdit && (
                  <div className="ci-banner" role="note">
                    <p className="ci-banner-title">
                      What you can do with imported meetings
                    </p>
                    <p>
                      Pause stops a scan and drops pages not yet saved. In
                      Meetings → Imported context you can read a meeting’s
                      stored summary.{' '}
                      {supportsLocalDelete && item.status.retainedCount > 0
                        ? 'Below, you can delete every meeting stored on this computer. Reading transcripts, editing summaries and deleting one meeting at a time are not available yet.'
                        : supportsLocalDelete
                          ? 'Reading transcripts, editing summaries and deleting one meeting at a time are not available yet.'
                          : 'Reading transcripts, editing summaries and deleting the local copy are not available yet.'}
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
                      Delete local {item.displayName} archive (not available
                      yet)
                    </button>
                    <span className="ci-help">
                      Deleting the local copy is not available yet.
                      Disconnecting keeps the imported meeting details and
                      summaries readable on this computer.
                    </span>
                  </div>
                )}

                {supportsLocalDelete &&
                  (item.localDeleteFailures ?? []).length > 0 &&
                  confirmDelete !== item.provider && (
                    <div
                      ref={failureRef}
                      tabIndex={-1}
                      className="ci-banner is-danger"
                      role="alert"
                      aria-label={`Local ${item.displayName} archive not fully deleted`}
                    >
                      <p className="ci-banner-title">
                        Some local {item.displayName} files were not deleted
                      </p>
                      {deleteOutcome?.provider === item.provider &&
                        deleteOutcome.kind === 'refused' &&
                        actionError &&
                        (item.localDeleteFailures ?? []).join('|') !==
                          deleteOutcome.failuresBefore && <p>{actionError}</p>}
                      <p>
                        Not finished:{' '}
                        {(item.localDeleteFailures ?? [])
                          .map(describeDeleteFailure)
                          .join('; ')}
                        . {item.status.retainedCount}{' '}
                        {item.status.retainedCount === 1
                          ? 'meeting is'
                          : 'meetings are'}{' '}
                        still listed.
                      </p>
                      <div className="ci-actions">
                        <button
                          type="button"
                          className="secondary-button ci-danger-button"
                          disabled={controlsDisabled || deleting !== null}
                          onClick={() =>
                            void deleteLocalArchive(
                              item.provider,
                              `Deleted the local ${item.displayName} archive from this computer.`,
                              item.localDeleteFailures,
                            )
                          }
                        >
                          {deleting === item.provider
                            ? 'Deleting…'
                            : 'Try deleting again'}
                        </button>
                      </div>
                    </div>
                  )}

                {deleteOutcome?.provider === item.provider &&
                  deleteOutcome.kind === 'done' &&
                  (item.localDeleteFailures ?? []).length === 0 && (
                    <div
                      ref={outcomeRef}
                      tabIndex={-1}
                      className="ci-banner ci-delete-outcome"
                      role="status"
                    >
                      <p>{deleteOutcome.text}</p>
                    </div>
                  )}

                {deleteOutcome?.provider === item.provider &&
                  deleteOutcome.kind === 'refused' &&
                  actionError &&
                  (item.localDeleteFailures ?? []).join('|') ===
                    deleteOutcome.failuresBefore && (
                    <div
                      ref={failureRef}
                      tabIndex={-1}
                      className="ci-banner is-danger"
                      role="alert"
                    >
                      <p className="ci-banner-title">Not deleted</p>
                      <p>{actionError} Try again in a moment.</p>
                    </div>
                  )}

                {item.status.retainedCount > 0 &&
                  supportsLocalDelete &&
                  (item.localDeleteFailures ?? []).length === 0 &&
                  confirmDelete !== item.provider && (
                    <div className="ci-actions">
                      <button
                        ref={deleteTriggerRef}
                        type="button"
                        className="secondary-button ci-danger-button"
                        disabled={controlsDisabled}
                        onClick={() => {
                          setConfirmDisconnect(null);
                          setDeleteOutcome(null);
                          setConfirmDelete(item.provider);
                          // The safe choice takes focus, never Delete.
                          focusAfter.current = 'keep';
                        }}
                      >
                        Delete local {item.displayName} archive…
                      </button>
                      <span className="ci-help">
                        Separate from disconnecting: removes the copies on this
                        computer and deletes nothing at {item.displayName}.
                      </span>
                    </div>
                  )}

                {confirmDelete === item.provider && (
                  <div
                    className="ci-banner is-danger ci-confirm-delete"
                    role="group"
                    aria-label={`Confirm deleting local ${item.displayName} archive`}
                    onKeyDown={(event) => {
                      if (event.key !== 'Escape' || deleting) return;
                      event.preventDefault();
                      setConfirmDelete(null);
                      focusAfter.current = 'trigger';
                    }}
                  >
                    <p className="ci-banner-title">
                      Delete all {item.status.retainedCount} local{' '}
                      {item.displayName}{' '}
                      {item.status.retainedCount === 1 ? 'meeting' : 'meetings'}{' '}
                      from this computer?
                    </p>
                    {item.provider === 'fireflies' ? (
                      <ul className="ci-list-bullets">
                        <li>
                          Removes their transcripts, summaries, speakers and
                          meeting details, and your local summary edits, from
                          this computer, including meetings kept from an earlier
                          account or scope. This cannot be undone.
                        </li>
                        <li>
                          Nothing is deleted at Fireflies. A running scan is
                          stopped first.
                        </li>
                        <li>
                          Your Fireflies connection and saved API key stay, so a
                          later scan can bring meetings back. Disconnect removes
                          the key.
                        </li>
                        <li>
                          TalkQTE has not copied these meetings into Prior
                          context or saved meetings, so nothing else needs
                          deleting. Backups, such as Time Machine, may still
                          hold copies, and files are deleted, not securely
                          erased.
                        </li>
                      </ul>
                    ) : (
                      <p>
                        Removes every locally archived transcript, summary,
                        note, and local summary edit for {item.displayName}.
                        This cannot be undone. Your records inside{' '}
                        {item.displayName} are unaffected.
                      </p>
                    )}
                    <div className="ci-actions">
                      <button
                        type="button"
                        className="secondary-button ci-danger-button"
                        disabled={controlsDisabled || deleting !== null}
                        onClick={() =>
                          void deleteLocalArchive(
                            item.provider,
                            `Deleted ${item.status.retainedCount} local ${item.displayName} ${item.status.retainedCount === 1 ? 'meeting' : 'meetings'} from this computer. Nothing was deleted at ${item.displayName}.`,
                            item.localDeleteFailures,
                          )
                        }
                      >
                        {deleting === item.provider
                          ? 'Deleting…'
                          : `Delete ${item.status.retainedCount} local ${item.status.retainedCount === 1 ? 'meeting' : 'meetings'}`}
                      </button>
                      <button
                        ref={keepRef}
                        type="button"
                        className="secondary-button"
                        disabled={deleting === item.provider}
                        onClick={() => {
                          setConfirmDelete(null);
                          focusAfter.current = 'trigger';
                        }}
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

      {/* Planned, not built: kept one click away so it never reads as a
          setting. */}
      <details
        className="settings-more ci-planned"
        aria-label="Outbound cues and embedded display status"
      >
        <summary>
          Planned, not built: sharing cues with Granola and Fireflies
        </summary>
        <div className="ci-section">
          <div className="ci-section-head">
            <div className="ci-heading-row">
              <h4 className="ci-part-heading">
                Outbound Cues &amp; Embedded Vendor Display
              </h4>
              <span className="ci-chip ci-chip-band">
                Designed, not built · Unverified
              </span>
            </div>
            <p className="ci-copy">
              Importing meetings does not send anything back to Granola or
              Fireflies or show TalkQTE inside them. Both are tracked
              separately, each with its own checks.
            </p>
          </div>

          <div className="ci-two-col">
            <article className="ci-provider">
              <div className="ci-provider-title">
                <h5 className="ci-item-heading">
                  Outbound selected cues to vendor knowledge base
                </h5>
                <span className="ci-chip ci-chip-band">
                  Designed, not built
                </span>
              </div>
              <p className="ci-copy">
                Planned explicit review for sending selected TalkQTE cues into
                Granola private notes (paid append tool; schema and idempotency
                unverified) or exposing selected suggestions on demand through
                Fireflies’ official AskFred Custom MCP Connector (explicit OAuth
                2.0/API key toggle and disconnect). Outbound cues stay labeled
                as <strong>TalkQTE suggestions</strong> with provenance and
                status, never silently becoming meeting facts or decisions.
              </p>
            </article>

            <article className="ci-provider">
              <div className="ci-provider-title">
                <h5 className="ci-item-heading">
                  Embedded live cues inside Granola &amp; Fireflies
                </h5>
                <span className="ci-chip ci-chip-band">Unverified surface</span>
              </div>
              <p className="ci-copy">
                Distinct from TalkQTE’s standalone floating companion and from
                knowledge-base writeback. Neither Granola nor Fireflies
                currently establishes a third-party live cue renderer. If built
                later, embedded cues must stay ephemeral and never write unused
                suggestions into the host meeting record.
              </p>
            </article>
          </div>
        </div>
      </details>
    </section>
  );
}
