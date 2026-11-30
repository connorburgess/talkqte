// Browser tests only. Wraps the fictional native stand-in to add the exact
// 7-command Fireflies native host slice (PR #503 e8a5a56) without modifying
// shared test fixtures or making any real provider/keychain calls.
import { emit } from '@tauri-apps/api/event';
import type {
  CatalogScope,
  FirefliesBodyRead,
  FirefliesBodyReadRequest,
  FirefliesCatalogListing,
  FirefliesCatalogMetadata,
  FirefliesDateWindow,
  FirefliesHostStatus,
  FirefliesSelection,
  FirefliesVersionReceipt,
} from '../../src/lib/integrationCatalog';
import './native-microphone';

export interface FirefliesRecordedCall {
  cmd: string;
  args: Record<string, unknown>;
}

type HoldableFirefliesCommand =
  | 'fireflies_status'
  | 'fireflies_catalog_list'
  | 'fireflies_connect'
  | 'fireflies_set_auto_sync'
  | 'fireflies_sync_now'
  | 'fireflies_pause_sync'
  | 'fireflies_disconnect'
  | 'fireflies_body_read'
  | 'fireflies_delete_local_archive';

declare global {
  interface Window {
    firefliesHostTest?: {
      calls: () => FirefliesRecordedCall[];
      status: () => FirefliesHostStatus;
      holdNext: (command: HoldableFirefliesCommand) => void;
      heldCount: () => number;
      releaseHeld: (error?: string) => void;
      bumpSnapshot: () => Promise<void>;
      setStatus: (next: FirefliesHostStatus) => Promise<void>;
      emitRawStatus: (payload: FirefliesHostStatus) => Promise<void>;
      emitRawCatalogChanged: (
        payload: FirefliesVersionReceipt | null,
      ) => Promise<void>;
      rotateLifetime: (nextLifetime?: string) => string;
      /** Simulates Settings Stop / Disconnect from another view. */
      stop: () => Promise<void>;
      disconnect: () => Promise<void>;
      failNextBodyRead: (message: string) => void;
      /** Next delete leaves these file kinds behind (partial failure). */
      failNextDelete: (kinds: string[]) => void;
      /** Next delete is refused as a page still finishing. */
      busyNextDelete: () => void;
      retainedCount: () => number;
    };
  }
}

const params = new URLSearchParams(window.location.search);
const mode = params.get('ffMode') ?? 'restartSaved';
const totalEntries = Number(params.get('ffTotal') ?? '30');

const defaultScope: CatalogScope = {
  provider: 'fireflies',
  accountId: 'user_harbor_04',
  workspaceId: 'user_harbor_04',
  accessScope: 'ownedMeetings:last30CreationDays',
};

function makeMetadataEntries(count: number): FirefliesCatalogMetadata[] {
  return Array.from({ length: count }, (_, idx) => ({
    sourceId: `ff_rec_${String(idx + 1).padStart(3, '0')}`,
    title: `Fictional Fireflies meeting ${idx + 1}`,
    meetingDate: null,
    dateBasis: null,
    providerCreatedAtMs: Date.UTC(2026, 10, 28 - (idx % 20), 10, 0),
    providerUpdatedAtMs: Date.UTC(2026, 10, 28 - (idx % 20), 11, 0),
    importedAtMs: Date.UTC(2026, 10, 28, 18, 14),
    fetchedAtMs:
      idx === count - 1
        ? Date.UTC(2026, 10, 10, 12, 0)
        : Date.UTC(2026, 10, 28, 18, 14),
    revision: 1,
    available: true,
    componentKinds: ['transcriptJson', 'summaryJson', 'speakersJson'],
    hasLocalSummary: idx === 0,
    localSummaryRevision: idx === 0 ? 2 : 0,
    coverage: [
      'accountScoped',
      'noWorkspaceBinding',
      'providerCreationDateNotMeetingDate',
      'last30TranscriptCreationDaysNotMeetingDays',
    ],
  }));
}

let lifetimeCounter = 1;
let lifetime =
  '1111111111111111111111111111111111111111111111111111111111111111';
let revision = 1;
let snapshot = 1;
const entries = makeMetadataEntries(totalEntries);
const calls: FirefliesRecordedCall[] = [];
let holdCommand: string | null = null;
const heldReplies: Array<(error?: string) => void> = [];
async function deliver<T>(cmd: string, value: T): Promise<T> {
  const captured = structuredClone(value);
  if (holdCommand === cmd) {
    holdCommand = null;
    await new Promise<void>((resolve, reject) =>
      heldReplies.push((error) => {
        if (error) reject(new Error(error));
        else resolve();
      }),
    );
  }
  return captured;
}

let status: FirefliesHostStatus =
  mode === 'unsupportedPlatform'
    ? {
        lifetime,
        revision,
        backendActivated: true,
        keyState: 'notSet',
        keyStoreKind: 'unavailable',
        credentialVerified: false,
        scope: null,
        accessScope: null,
        autoSyncOptIn: false,
        status: null,
        error: 'credentialStore',
        retryNotBeforeMs: 0,
        bodyReadFence: 0,
        deleteFailures: [],
      }
    : mode === 'fresh'
      ? {
          lifetime,
          revision,
          backendActivated: true,
          keyState: 'notSet',
          keyStoreKind: 'keychain',
          credentialVerified: false,
          scope: null,
          accessScope: null,
          autoSyncOptIn: false,
          status: null,
          error: null,
          retryNotBeforeMs: 0,
          bodyReadFence: 0,
          deleteFailures: [],
        }
      : {
          lifetime,
          revision,
          backendActivated: true,
          keyState: 'saved',
          keyStoreKind: 'keychain',
          credentialVerified: false,
          scope: defaultScope,
          accessScope: defaultScope.accessScope,
          autoSyncOptIn: false,
          status: {
            state: 'paused',
            retainedCount: entries.length,
            unavailableCount: 0,
            lastScanAtMs: Date.UTC(2026, 10, 28, 18, 14),
            nextAttemptAtMs: null,
            coverage: [
              'accountScoped',
              'noWorkspaceBinding',
              'providerCreationDateNotMeetingDate',
              'last30TranscriptCreationDaysNotMeetingDays',
            ],
            pagesInScan: 0,
          },
          error: null,
          retryNotBeforeMs: 0,
          bodyReadFence: 0,
          deleteFailures: [],
        };

function scopeString(
  selection: FirefliesSelection,
  dateWindow: FirefliesDateWindow,
): string {
  const sel =
    selection === 'AllAccessibleMeetings'
      ? 'allAccessibleMeetings'
      : 'ownedMeetings';
  const win =
    dateWindow === 'AllAvailableCreationDates'
      ? 'allAvailableCreationDates'
      : 'last30CreationDays';
  return `${sel}:${win}`;
}

let nextBodyReadFailure: string | null = null;
let nextDeleteFailure: string[] | null = null;
let nextDeleteBusy = false;

function stopStatus() {
  revision += 1;
  status = {
    ...status,
    lifetime,
    revision,
    bodyReadFence: revision,
    autoSyncOptIn: false,
    status: status.status ? { ...status.status, state: 'paused' } : null,
  };
}

function disconnectStatus() {
  revision += 1;
  status = {
    ...status,
    lifetime,
    revision,
    bodyReadFence: revision,
    keyState: 'notSet',
    credentialVerified: false,
    autoSyncOptIn: false,
    // Local scope & retainedCount remain readable after disconnect!
    status: status.status ? { ...status.status, state: 'disconnected' } : null,
  };
}

const tauri = (
  window as unknown as {
    __TAURI_INTERNALS__?: {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
    };
  }
).__TAURI_INTERNALS__;

if (tauri) {
  const originalInvoke = tauri.invoke.bind(tauri);
  tauri.invoke = async (cmd: string, args: Record<string, unknown> = {}) => {
    if (!cmd.startsWith('fireflies_')) {
      return originalInvoke(cmd, args);
    }
    calls.push({ cmd, args: { ...args } });

    switch (cmd) {
      case 'fireflies_status':
        return deliver(cmd, status);
      case 'fireflies_connect': {
        const apiKey = (args.apiKey as string | null) ?? null;
        const selection = args.selection as FirefliesSelection;
        const dateWindow = args.dateWindow as FirefliesDateWindow;
        if (apiKey === null && status.keyState !== 'saved') {
          throw new Error('Enter a Fireflies API key.');
        }
        if (apiKey !== null && apiKey.trim().length < 4) {
          throw new Error('The Fireflies API key format is invalid.');
        }
        const access = scopeString(selection, dateWindow);
        const nextScope: CatalogScope = {
          provider: 'fireflies',
          accountId: 'user_harbor_04',
          workspaceId: 'user_harbor_04',
          accessScope: access,
        };
        revision += 1;
        status = {
          ...status,
          lifetime,
          revision,
          bodyReadFence: revision,
          keyState: 'saved',
          credentialVerified: true,
          scope: nextScope,
          accessScope: access,
          autoSyncOptIn: false,
          error: null,
          status: {
            state: 'paused',
            retainedCount: entries.length,
            unavailableCount: 0,
            lastScanAtMs: Date.UTC(2026, 10, 28, 18, 14),
            nextAttemptAtMs: null,
            coverage: [
              'accountScoped',
              'noWorkspaceBinding',
              'providerCreationDateNotMeetingDate',
              ...(dateWindow === 'Last30CreationDays'
                ? ['last30TranscriptCreationDaysNotMeetingDays']
                : []),
            ],
            pagesInScan: 0,
          },
        };
        const captured = await deliver(cmd, status);
        await emit('fireflies:status_changed', captured);
        return captured;
      }
      case 'fireflies_sync_now': {
        if (!status.credentialVerified) {
          throw new Error('Connect Fireflies before starting a scan.');
        }
        revision += 1;
        status = {
          ...status,
          lifetime,
          revision,
          status: {
            ...(status.status ?? {
              retainedCount: entries.length,
              unavailableCount: 0,
              coverage: [],
              pagesInScan: 1,
            }),
            state: 'fetching',
            pagesInScan: 1,
          },
        };
        const captured = await deliver(cmd, status);
        await emit('fireflies:status_changed', captured);
        return captured;
      }
      case 'fireflies_pause_sync': {
        stopStatus();
        const captured = await deliver(cmd, status);
        await emit('fireflies:status_changed', captured);
        return captured;
      }
      case 'fireflies_set_auto_sync': {
        const enabled = Boolean(args.enabled);
        if (enabled && !status.credentialVerified) {
          throw new Error('Connect Fireflies before starting a scan.');
        }
        revision += 1;
        status = {
          ...status,
          lifetime,
          revision,
          autoSyncOptIn: enabled,
          status: status.status
            ? { ...status.status, state: enabled ? 'ready' : 'paused' }
            : null,
        };
        const captured = await deliver(cmd, status);
        await emit('fireflies:status_changed', captured);
        return captured;
      }
      case 'fireflies_disconnect': {
        disconnectStatus();
        const captured = await deliver(cmd, status);
        await emit('fireflies:status_changed', captured);
        return captured;
      }
      case 'fireflies_catalog_list': {
        const reqScope = args.scope as CatalogScope;
        const offset = Number(args.offset ?? 0);
        const limit = Number(args.limit ?? 25);
        const reqSnapshot =
          args.snapshot === undefined || args.snapshot === null
            ? null
            : Number(args.snapshot);
        if (
          !status.scope ||
          JSON.stringify(reqScope) !== JSON.stringify(status.scope)
        ) {
          throw new Error(
            'The Fireflies account or acquisition scope changed. Connect with the intended key and scope.',
          );
        }
        if (limit < 1 || limit > 100) {
          throw new Error('Choose a page of at most 100 archive records.');
        }
        if (offset > 0 && reqSnapshot !== snapshot) {
          throw new Error('The archive changed. Restart the listing.');
        }
        const listing: FirefliesCatalogListing = {
          lifetime,
          revision,
          scope: status.scope,
          snapshot,
          total: entries.length,
          lastScanAtMs: status.status?.lastScanAtMs ?? null,
          entries: entries.slice(offset, offset + limit),
        };
        return deliver(cmd, listing);
      }
      case 'fireflies_delete_local_archive': {
        if (nextDeleteBusy) {
          nextDeleteBusy = false;
          throw new Error('A Fireflies operation is still finishing.');
        }
        const failed = nextDeleteFailure;
        nextDeleteFailure = null;
        // Mirrors the native host: Stop first, fence reads, then remove files.
        if (!failed || !failed.includes('meetingContent')) entries.splice(0);
        snapshot += 1;
        revision += 2;
        status = {
          ...status,
          lifetime,
          revision,
          bodyReadFence: revision,
          autoSyncOptIn: false,
          error: failed ? 'deleteIncomplete' : null,
          deleteFailures: failed ?? [],
          status: status.status
            ? {
                ...status.status,
                state:
                  status.status.state === 'disconnected'
                    ? 'disconnected'
                    : 'paused',
                retainedCount: entries.length,
                unavailableCount: 0,
                pagesInScan: 0,
              }
            : null,
        };
        const captured = await deliver(cmd, status);
        await emit('fireflies:status_changed', captured);
        await emit('fireflies:catalog_changed', { lifetime, revision });
        if (failed) {
          throw new Error(
            'Some local Fireflies files could not be deleted. Try again.',
          );
        }
        return captured;
      }
      case 'fireflies_body_read': {
        const request = args.request as FirefliesBodyReadRequest;
        const failure = nextBodyReadFailure;
        nextBodyReadFailure = null;
        // Mirrors the native checks: lifetime, fence, scope, record, revision.
        const fence = status.bodyReadFence ?? 0;
        if (
          request.lifetime !== lifetime ||
          request.afterRevision > revision ||
          request.afterRevision < fence
        ) {
          throw new Error('The Fireflies operation was stopped.');
        }
        if (JSON.stringify(request.scope) !== JSON.stringify(status.scope)) {
          throw new Error(
            'The Fireflies account or acquisition scope changed. Connect with the intended key and scope.',
          );
        }
        if (failure) throw new Error(failure);
        const index = entries.findIndex((e) => e.sourceId === request.sourceId);
        if (index < 0) {
          throw new Error(
            'This meeting is no longer in the local Fireflies archive. Refresh the list.',
          );
        }
        const entry = entries[index];
        if (entry.revision !== request.entryRevision) {
          throw new Error('The archive changed. Restart the listing.');
        }
        const truncated = index === 1;
        const read: FirefliesBodyRead = {
          lifetime,
          revision,
          sourceId: entry.sourceId,
          entryRevision: entry.revision,
          localSummaryRevision: entry.localSummaryRevision,
          part: 'summary',
          maxChars: 20000,
          providerSummaryStored: true,
          localSummary: entry.hasLocalSummary
            ? 'Fictional local edit: repaint the harbor walkway after the spring tide.'
            : null,
          sections: [
            {
              key: 'overview',
              text: `Fictional overview ${index + 1}: the harbor walkway repaint moves to spring.`,
            },
            {
              key: 'action_items',
              text: 'Fictional: Lena drafts the signage brief.',
            },
            { key: 'keywords', text: 'harbor walkway\nsignage' },
          ],
          returnedChars: truncated ? 20000 : 160,
          storedChars: truncated ? 26400 : 160,
          truncated,
        };
        return deliver(cmd, read);
      }
      default:
        throw new Error(`Unsupported command: ${cmd}`);
    }
  };
}

window.firefliesHostTest = {
  calls: () => structuredClone(calls),
  status: () => structuredClone(status),
  holdNext: (command) => {
    holdCommand = command;
  },
  heldCount: () => heldReplies.length,
  releaseHeld: (error) => {
    heldReplies.shift()?.(error);
  },
  bumpSnapshot: async () => {
    snapshot += 1;
    revision += 1;
    status = { ...status, lifetime, revision };
    await emit('fireflies:catalog_changed', { lifetime, revision });
  },
  setStatus: async (next: FirefliesHostStatus) => {
    revision += 1;
    status = {
      ...structuredClone(next),
      lifetime: next.lifetime ?? lifetime,
      revision,
    };
    await emit('fireflies:status_changed', status);
  },
  emitRawStatus: async (payload: FirefliesHostStatus) => {
    await emit('fireflies:status_changed', structuredClone(payload));
  },
  emitRawCatalogChanged: async (payload: FirefliesVersionReceipt | null) => {
    await emit('fireflies:catalog_changed', structuredClone(payload));
  },
  rotateLifetime: (nextLifetime?: string) => {
    lifetimeCounter += 1;
    lifetime = nextLifetime ?? String(lifetimeCounter).repeat(64).slice(0, 64);
    revision = 1;
    status = { ...status, lifetime, revision, bodyReadFence: 0 };
    return lifetime;
  },
  stop: async () => {
    stopStatus();
    await emit('fireflies:status_changed', structuredClone(status));
  },
  disconnect: async () => {
    disconnectStatus();
    await emit('fireflies:status_changed', structuredClone(status));
  },
  failNextBodyRead: (message: string) => {
    nextBodyReadFailure = message;
  },
  failNextDelete: (kinds: string[]) => {
    nextDeleteFailure = kinds;
  },
  busyNextDelete: () => {
    nextDeleteBusy = true;
  },
  retainedCount: () => entries.length,
};
