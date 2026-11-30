// Browser tests only. Wraps the fictional native stand-in to add the exact
// 7-command Fireflies native host slice (PR #503 e8a5a56) without modifying
// shared test fixtures or making any real provider/keychain calls.
import { emit } from '@tauri-apps/api/event';
import type {
  CatalogScope,
  FirefliesCatalogListing,
  FirefliesCatalogMetadata,
  FirefliesDateWindow,
  FirefliesHostStatus,
  FirefliesSelection,
} from '../../src/lib/integrationCatalog';
import './native-microphone';

export interface FirefliesRecordedCall {
  cmd: string;
  args: Record<string, unknown>;
}

declare global {
  interface Window {
    firefliesHostTest?: {
      calls: () => FirefliesRecordedCall[];
      status: () => FirefliesHostStatus;
      holdNext: (
        command: 'fireflies_status' | 'fireflies_catalog_list',
      ) => void;
      heldCount: () => number;
      releaseHeld: (error?: string) => void;
      bumpSnapshot: () => Promise<void>;
      setStatus: (next: FirefliesHostStatus) => Promise<void>;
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
      }
    : mode === 'fresh'
      ? {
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
        }
      : {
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
        status = {
          ...status,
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
        await emit('fireflies:status_changed', status);
        return structuredClone(status);
      }
      case 'fireflies_sync_now': {
        if (!status.credentialVerified) {
          throw new Error('Connect Fireflies before starting a scan.');
        }
        status = {
          ...status,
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
        await emit('fireflies:status_changed', status);
        return structuredClone(status);
      }
      case 'fireflies_pause_sync': {
        status = {
          ...status,
          autoSyncOptIn: false,
          status: status.status ? { ...status.status, state: 'paused' } : null,
        };
        await emit('fireflies:status_changed', status);
        return structuredClone(status);
      }
      case 'fireflies_set_auto_sync': {
        const enabled = Boolean(args.enabled);
        if (enabled && !status.credentialVerified) {
          throw new Error('Connect Fireflies before starting a scan.');
        }
        status = {
          ...status,
          autoSyncOptIn: enabled,
          status: status.status
            ? { ...status.status, state: enabled ? 'ready' : 'paused' }
            : null,
        };
        await emit('fireflies:status_changed', status);
        return structuredClone(status);
      }
      case 'fireflies_disconnect': {
        status = {
          ...status,
          keyState: 'notSet',
          credentialVerified: false,
          autoSyncOptIn: false,
          // Local scope & retainedCount remain readable after disconnect!
          status: status.status
            ? { ...status.status, state: 'disconnected' }
            : null,
        };
        await emit('fireflies:status_changed', status);
        return structuredClone(status);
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
          scope: status.scope,
          snapshot,
          total: entries.length,
          lastScanAtMs: status.status?.lastScanAtMs ?? null,
          entries: entries.slice(offset, offset + limit),
        };
        return deliver(cmd, listing);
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
    await emit('fireflies:catalog_changed', null);
  },
  setStatus: async (next: FirefliesHostStatus) => {
    status = structuredClone(next);
    await emit('fireflies:status_changed', status);
  },
};
