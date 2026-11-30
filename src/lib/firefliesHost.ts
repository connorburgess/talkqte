import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type {
  CatalogScope,
  FirefliesBodyRead,
  FirefliesBodyReadRequest,
  FirefliesCatalogListing,
  FirefliesDateWindow,
  FirefliesHostStatus,
  FirefliesSelection,
  FirefliesVersionReceipt,
  IntegrationProviderSnapshot,
} from './integrationCatalog';

/**
 * Main-window-only Tauri IPC bridge for the bounded Fireflies native host
 * (PR #503 e8a5a56 / PR #504 2f72f26, plus the explicit summary read).
 *
 * Strictly wired commands only:
 * 1. fireflies_status
 * 2. fireflies_connect
 * 3. fireflies_set_auto_sync
 * 4. fireflies_sync_now
 * 5. fireflies_pause_sync
 * 6. fireflies_disconnect
 * 7. fireflies_catalog_list
 * 8. fireflies_body_read (one selected record's stored summary, on explicit request)
 * 9. fireflies_delete_local_archive (every locally stored meeting, after confirmation)
 *
 * No automatic credential reads, no background sync on launch, no transcript
 * reads, no local summary edit/delete IPC, no cue projection, and no outbound writes.
 */

export const UNAVAILABLE_FIREFLIES_HOST_STATUS: FirefliesHostStatus = {
  backendActivated: false,
  keyState: 'notSet',
  keyStoreKind: 'unavailable',
  credentialVerified: false,
  scope: null,
  accessScope: null,
  autoSyncOptIn: false,
  status: null,
  error: 'unavailable',
  retryNotBeforeMs: 0,
};

/** Honest unactivated Granola snapshot: workspace binding remains unverified
 * so continual Granola archive sync stays explicitly disabled. */
export const GRANOLA_UNACTIVATED_SNAPSHOT: IntegrationProviderSnapshot = {
  provider: 'granola',
  displayName: 'Granola',
  authKind: 'oauth_mcp',
  authLabel: 'OAuth 2.0 · MCP',
  bindingLabel: null,
  bindingVerified: false,
  providerActivated: false,
  accessScope: 'workspace:last30Days',
  timeWindowLabel:
    'Last 30 days (default initial window; paid plans may offer wider history)',
  transcriptEntitlement: 'planLimited',
  transcriptEntitlementDetail:
    'Granola’s free plan shares notes and summaries only; paid plans may include full transcripts. You can still import Granola notes for a session in Notebook → Prior context.',
  autoSyncOptIn: false,
  status: {
    state: 'disconnected',
    retainedCount: 0,
    unavailableCount: 0,
    lastScanAtMs: null,
    nextAttemptAtMs: null,
    coverage: [
      'workspaceBindingUnverified',
      'basicPlan30DayWindow',
      'transcriptPlanLimited',
    ],
    pagesInScan: 0,
  },
  capabilities: {
    supportsSeparateStopScan: false,
    supportsLocalDelete: false,
    supportsDetailAndEdit: false,
  },
  rateLimitNote:
    'Granola allows about 100 requests a minute, shared with your other connected apps.',
  manualExportNote:
    'Granola’s own CSV export covers your full history, even on the free plan (emailed within hours; one export a day). TalkQTE cannot import that file yet.',
};

export function extractFirefliesVersion(
  value: unknown,
): FirefliesVersionReceipt | null {
  if (!value || typeof value !== 'object') return null;
  const v = value as Record<string, unknown>;
  if (
    typeof v.lifetime === 'string' &&
    v.lifetime.length > 0 &&
    typeof v.revision === 'number' &&
    Number.isSafeInteger(v.revision) &&
    v.revision >= 0
  ) {
    return { lifetime: v.lifetime, revision: v.revision };
  }
  return null;
}

export type FirefliesVersionOrder = 'accept' | 'stale' | 'lifetime-changed';

/**
 * Compares an incoming host version receipt against the accepted baseline.
 * - Equal revision in the same lifetime is accepted (safe for duplicate reads/events).
 * - Lower revision in the same lifetime is stale and must be discarded.
 * - A different lifetime is a reload boundary rather than silent adoption.
 */
export function compareFirefliesVersion(
  current: FirefliesVersionReceipt | null,
  incoming: FirefliesVersionReceipt | null,
): FirefliesVersionOrder {
  if (!incoming) return current ? 'stale' : 'accept';
  if (!current) return 'accept';
  if (incoming.lifetime !== current.lifetime) return 'lifetime-changed';
  return incoming.revision >= current.revision ? 'accept' : 'stale';
}

export function isFirefliesHostStatus(
  value: unknown,
): value is FirefliesHostStatus {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  const hasLifetime = v.lifetime !== undefined;
  const hasRevision = v.revision !== undefined;
  if (hasLifetime !== hasRevision) return false;
  if (hasLifetime && !extractFirefliesVersion(v)) return false;
  return (
    typeof v.backendActivated === 'boolean' &&
    typeof v.keyState === 'string' &&
    typeof v.keyStoreKind === 'string' &&
    typeof v.credentialVerified === 'boolean' &&
    typeof v.autoSyncOptIn === 'boolean' &&
    typeof v.retryNotBeforeMs === 'number'
  );
}

/** Reads metadata-only Fireflies host status. Never reads credentials or starts network work. */
export async function firefliesStatus(): Promise<FirefliesHostStatus> {
  if (!isTauri()) return UNAVAILABLE_FIREFLIES_HOST_STATUS;
  try {
    const result = await invoke<unknown>('fireflies_status');
    return isFirefliesHostStatus(result)
      ? result
      : UNAVAILABLE_FIREFLIES_HOST_STATUS;
  } catch {
    // Older native builds without registered fireflies_status remain honestly unavailable.
    return UNAVAILABLE_FIREFLIES_HOST_STATUS;
  }
}

/** Explicitly verifies user_id and binds the requested Fireflies selection + date window.
 * Passing `apiKey: null` explicitly reuses a saved Keychain credential; stays paused after connect. */
export async function firefliesConnect(
  apiKey: string | null,
  selection: FirefliesSelection,
  dateWindow: FirefliesDateWindow,
): Promise<FirefliesHostStatus> {
  if (!isTauri()) {
    throw new Error(
      'Fireflies connection is available in the desktop app only.',
    );
  }
  return invoke<FirefliesHostStatus>('fireflies_connect', {
    apiKey,
    selection,
    dateWindow,
  });
}

export async function firefliesSetAutoSync(
  enabled: boolean,
): Promise<FirefliesHostStatus> {
  if (!isTauri()) {
    throw new Error('Fireflies sync is available in the desktop app only.');
  }
  return invoke<FirefliesHostStatus>('fireflies_set_auto_sync', { enabled });
}

export async function firefliesSyncNow(): Promise<FirefliesHostStatus> {
  if (!isTauri()) {
    throw new Error('Fireflies sync is available in the desktop app only.');
  }
  return invoke<FirefliesHostStatus>('fireflies_sync_now');
}

/** Pause IS Stop in the bounded 7-command host slice (no separate stop_scan). */
export async function firefliesPauseSync(): Promise<FirefliesHostStatus> {
  if (!isTauri()) {
    throw new Error('Fireflies sync is available in the desktop app only.');
  }
  return invoke<FirefliesHostStatus>('fireflies_pause_sync');
}

/** Disconnects Fireflies, clears Keychain credential, stops sync, and keeps retained local metadata readable. */
export async function firefliesDisconnect(): Promise<FirefliesHostStatus> {
  if (!isTauri()) {
    throw new Error(
      'Fireflies disconnect is available in the desktop app only.',
    );
  }
  return invoke<FirefliesHostStatus>('fireflies_disconnect');
}

/** Deletes every locally stored Fireflies meeting after the person confirmed.
 * Stops scanning first; keeps the connection and the saved Keychain key; deletes
 * nothing at Fireflies. Rejects with the host's fixed message when refused or
 * when files were left behind (their kinds arrive in `deleteFailures`). */
export async function firefliesDeleteLocalArchive(): Promise<FirefliesHostStatus> {
  if (!isTauri()) {
    throw new Error(
      'Deleting the local Fireflies archive is available in the desktop app only.',
    );
  }
  return invoke<FirefliesHostStatus>('fireflies_delete_local_archive');
}

/** Metadata-only paginated listing for the exact host-owned retained scope.
 * Never returns transcript or summary bodies. Subsequent pages must pass `snapshot`. */
export async function firefliesCatalogList(
  scope: CatalogScope,
  offset: number,
  limit: number,
  snapshot?: number | null,
): Promise<FirefliesCatalogListing> {
  if (!isTauri()) {
    throw new Error(
      'Imported Fireflies catalog metadata is available in the desktop app only.',
    );
  }
  return invoke<FirefliesCatalogListing>('fireflies_catalog_list', {
    scope,
    offset,
    limit,
    snapshot: snapshot ?? null,
  });
}

/** Subscribes to main-window-only Fireflies host status and catalog-change events. */
export async function watchFirefliesHost(
  onStatus: (status: FirefliesHostStatus) => void,
  onCatalogChanged?: (receipt: FirefliesVersionReceipt | null) => void,
): Promise<() => void> {
  if (!isTauri()) return () => {};
  const unlistenStatus = await listen<unknown>(
    'fireflies:status_changed',
    ({ payload }) => {
      if (isFirefliesHostStatus(payload)) onStatus(payload);
    },
  );
  try {
    const unlistenCatalog = onCatalogChanged
      ? await listen<unknown>('fireflies:catalog_changed', ({ payload }) => {
          onCatalogChanged(extractFirefliesVersion(payload));
        })
      : () => {};
    return () => {
      unlistenStatus();
      unlistenCatalog();
    };
  } catch (error) {
    unlistenStatus();
    throw error;
  }
}

export function isFirefliesBodyRead(
  value: unknown,
): value is FirefliesBodyRead {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  const count = (n: unknown) =>
    typeof n === 'number' && Number.isSafeInteger(n) && n >= 0;
  return (
    extractFirefliesVersion(v) !== null &&
    typeof v.sourceId === 'string' &&
    count(v.entryRevision) &&
    count(v.localSummaryRevision) &&
    v.part === 'summary' &&
    count(v.maxChars) &&
    typeof v.providerSummaryStored === 'boolean' &&
    (v.localSummary === null || typeof v.localSummary === 'string') &&
    Array.isArray(v.sections) &&
    v.sections.every(
      (section: unknown) =>
        !!section &&
        typeof section === 'object' &&
        typeof (section as Record<string, unknown>).key === 'string' &&
        typeof (section as Record<string, unknown>).text === 'string',
    ) &&
    count(v.returnedChars) &&
    count(v.storedChars) &&
    typeof v.truncated === 'boolean'
  );
}

/** Explicit, person-confirmed read of one selected record's stored summary from
 * the local archive. Makes no Fireflies request and sends nothing to a cue model.
 * The caller must discard the reply if the person cancelled, stopped or
 * disconnected meanwhile; the host also refuses reads older than its fence. */
export async function firefliesBodyRead(
  request: FirefliesBodyReadRequest,
): Promise<FirefliesBodyRead> {
  if (!isTauri()) {
    throw new Error(
      'Imported Fireflies summaries are available in the desktop app only.',
    );
  }
  const result = await invoke<unknown>('fireflies_body_read', { request });
  if (!isFirefliesBodyRead(result)) {
    throw new Error('The stored Fireflies summary could not be read.');
  }
  return result;
}
