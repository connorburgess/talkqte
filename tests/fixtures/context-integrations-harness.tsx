import { StrictMode, useState } from 'react';
import { createRoot } from 'react-dom/client';
import '../../src/tokens.css';
import '../../src/styles.css';
import { ContextIntegrations } from '../../src/components/ContextIntegrations';
import { ContextLibrary } from '../../src/components/ContextLibrary';
import {
  catalogEntryKey,
  createFictionalIntegrationFixtures,
  editEntryLocalSummary,
  firefliesHostStatusToProviderSnapshot,
  firefliesListingToEntryViews,
  revertEntryLocalSummary,
  type CatalogEntryView,
  type FirefliesCatalogListing,
  type FirefliesHostStatus,
  type IntegrationProviderSnapshot,
  type ProviderId,
  type SyncState,
} from '../../src/lib/integrationCatalog';

function Harness() {
  const params = new URLSearchParams(window.location.search);
  const backendActivated = params.get('activated') === 'true';
  const overrideState = params.get('granolaState') as SyncState | null;
  const simulateConflict = params.get('simulateConflict') === 'true';
  const includeDuplicateSourceId = params.get('duplicateSourceId') === 'true';
  const firefliesHostSlice = params.get('firefliesHostSlice') === 'true';

  const initial = createFictionalIntegrationFixtures();
  const [providers, setProviders] = useState<IntegrationProviderSnapshot[]>(
    () => {
      if (firefliesHostSlice) {
        const hostStatus: FirefliesHostStatus = {
          backendActivated: true,
          keyState: 'saved',
          keyStoreKind: 'keychain',
          credentialVerified: false,
          scope: {
            provider: 'fireflies',
            accountId: 'user_harbor_04',
            workspaceId: 'user_harbor_04',
            accessScope: 'ownedMeetings:last30CreationDays',
          },
          accessScope: 'ownedMeetings:last30CreationDays',
          autoSyncOptIn: false,
          status: {
            state: 'paused',
            retainedCount: 1,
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
          retryNotBeforeMs: Date.UTC(2026, 10, 30, 0, 0),
        };
        return [firefliesHostStatusToProviderSnapshot(hostStatus)];
      }
      return overrideState
        ? initial.providers.map((p) =>
            p.provider === 'granola'
              ? { ...p, status: { ...p.status, state: overrideState } }
              : p,
          )
        : initial.providers;
    },
  );
  const [entries, setEntries] = useState<CatalogEntryView[]>(() => {
    if (firefliesHostSlice) {
      const listing: FirefliesCatalogListing = {
        scope: {
          provider: 'fireflies',
          accountId: 'user_harbor_04',
          workspaceId: 'user_harbor_04',
          accessScope: 'ownedMeetings:last30CreationDays',
        },
        snapshot: 4,
        total: 1,
        lastScanAtMs: Date.UTC(2026, 10, 28, 18, 14),
        entries: [
          {
            sourceId: 'ff_host_meta_01',
            title: 'Solstice Harbor metadata-only record',
            meetingDate: null,
            dateBasis: null,
            providerCreatedAtMs: Date.UTC(2026, 10, 21, 9, 42),
            providerUpdatedAtMs: Date.UTC(2026, 10, 21, 10, 5),
            importedAtMs: Date.UTC(2026, 10, 28, 18, 14),
            fetchedAtMs: Date.UTC(2026, 10, 28, 18, 14),
            revision: 1,
            available: true,
            componentKinds: ['transcriptJson', 'summaryJson', 'speakersJson'],
            hasLocalSummary: true,
            localSummaryRevision: 2,
            coverage: [
              'providerCreationDateNotMeetingDate',
              'last30TranscriptCreationDaysNotMeetingDays',
            ],
          },
        ],
      };
      return firefliesListingToEntryViews(listing);
    }
    if (!includeDuplicateSourceId) return initial.entries;
    // Same provider, accessScope, and sourceId (`grn_harbor_q4_01`),
    // distinct accountId + workspaceId to verify full 5-tuple isolation.
    const secondWorkspaceEntry: CatalogEntryView = {
      provider: 'granola',
      scope: {
        provider: 'granola',
        accountId: 'acct_beacon_02',
        workspaceId: 'ws_beacon_ops',
        accessScope: 'workspace:last30Days',
      },
      scopeDisplayLabel: 'Granola · Beacon Ops',
      entry: {
        source: {
          sourceId: 'grn_harbor_q4_01',
          title: 'Northwind Harbor Q4 launch sync (Beacon Ops copy)',
          meetingDate: '2026-11-18T14:00:00-08:00',
          dateBasis: 'meeting_at',
          providerCreatedAtMs: Date.UTC(2026, 10, 18, 22, 5),
          providerUpdatedAtMs: Date.UTC(2026, 10, 18, 23, 20),
          components: [
            {
              kind: 'summary',
              text: 'Beacon Ops independent summary for the same source ID in a separate account and workspace.',
            },
          ],
          coverage: ['basicPlan30DayWindow', 'transcriptPlanLimited'],
        },
        importedAtMs: Date.UTC(2026, 10, 19, 8, 0),
        fetchedAtMs: Date.UTC(2026, 10, 28, 18, 10),
        revision: 1,
        available: true,
        localSummary: null,
        localSummaryRevision: 0,
      },
    };
    return [...initial.entries, secondWorkspaceEntry];
  });
  const [sessionPriorIds, setSessionPriorIds] = useState<string[]>([]);
  const [conflictInjected, setConflictInjected] = useState(simulateConflict);

  function updateProvider(
    provider: ProviderId,
    fn: (current: IntegrationProviderSnapshot) => IntegrationProviderSnapshot,
  ) {
    setProviders((prev) =>
      prev.map((item) => (item.provider === provider ? fn(item) : item)),
    );
  }

  return (
    <main
      style={{
        maxWidth: '1080px',
        margin: '0 auto',
        padding: '24px 16px 48px',
        display: 'grid',
        gap: '32px',
      }}
    >
      <header>
        <h1 style={{ margin: 0, fontSize: '26px', lineHeight: 1.2 }}>
          Context Integrations Isolated Harness
        </h1>
        <p
          style={{ margin: '8px 0 0', color: 'var(--muted)', fontSize: '14px' }}
        >
          Fictional test fixture harness for isolated Granola &amp; Fireflies
          integration components. Selected for session Prior context:{' '}
          <strong data-testid="session-prior-count">
            {sessionPriorIds.length}
          </strong>
        </p>
      </header>

      {/* The section heading these settings sit under in the app. */}
      <h2>Integrations</h2>
      <ContextIntegrations
        providers={providers}
        backendActivated={backendActivated}
        onToggleAutoSync={(provider, enabled) =>
          updateProvider(provider, (p) => ({
            ...p,
            autoSyncOptIn: enabled,
            status: {
              ...p.status,
              state: enabled ? 'ready' : 'paused',
            },
          }))
        }
        onSyncNow={(provider) =>
          updateProvider(provider, (p) => ({
            ...p,
            status: { ...p.status, state: 'fetching', pagesInScan: 2 },
          }))
        }
        onPauseSync={(provider) =>
          updateProvider(provider, (p) => ({
            ...p,
            autoSyncOptIn: false,
            status: { ...p.status, state: 'paused' },
          }))
        }
        onStopScan={(provider) =>
          updateProvider(provider, (p) => ({
            ...p,
            status: { ...p.status, state: 'paused' },
          }))
        }
        onRetry={(provider) =>
          updateProvider(provider, (p) => ({
            ...p,
            status: { ...p.status, state: 'ready' },
          }))
        }
        onDisconnect={(provider) =>
          updateProvider(provider, (p) => ({
            ...p,
            autoSyncOptIn: false,
            status: {
              ...p.status,
              state: 'disconnected',
              // Disconnecting NEVER deletes locally retained items!
            },
          }))
        }
        onDeleteLocalArchive={(provider) => {
          updateProvider(provider, (p) => ({
            ...p,
            status: { ...p.status, retainedCount: 0, unavailableCount: 0 },
          }));
          setEntries((prev) =>
            prev.filter((item) => item.provider !== provider),
          );
        }}
        onChangeAccessScope={(provider, accessScope) =>
          updateProvider(provider, (p) => ({ ...p, accessScope }))
        }
      />

      <ContextLibrary
        entries={entries}
        backendActivated={backendActivated}
        onEditLocalSummary={(
          view,
          expectedSourceRev,
          expectedLocalRev,
          text,
        ) => {
          const targetKey = catalogEntryKey(
            view.scope,
            view.entry.source.sourceId,
          );
          const current = entries.find(
            (e) =>
              catalogEntryKey(e.scope, e.entry.source.sourceId) === targetKey,
          );
          if (!current) {
            return {
              ok: false,
              error: 'conflict',
              message: 'Entry not found.',
            };
          }
          // When conflict simulation is requested, pretend localSummaryRevision moved ahead by 1.
          const effectiveEntry = conflictInjected
            ? {
                ...current.entry,
                localSummaryRevision: current.entry.localSummaryRevision + 1,
              }
            : current.entry;
          if (conflictInjected) setConflictInjected(false);

          const result = editEntryLocalSummary(
            effectiveEntry,
            expectedSourceRev,
            expectedLocalRev,
            text,
          );
          if (result.ok) {
            setEntries((prev) =>
              prev.map((item) =>
                catalogEntryKey(item.scope, item.entry.source.sourceId) ===
                targetKey
                  ? { ...item, entry: result.entry }
                  : item,
              ),
            );
          }
          return result;
        }}
        onRevertLocalSummary={(view, expectedSourceRev, expectedLocalRev) => {
          const targetKey = catalogEntryKey(
            view.scope,
            view.entry.source.sourceId,
          );
          const current = entries.find(
            (e) =>
              catalogEntryKey(e.scope, e.entry.source.sourceId) === targetKey,
          );
          if (!current) {
            return {
              ok: false,
              error: 'conflict',
              message: 'Entry not found.',
            };
          }
          const result = revertEntryLocalSummary(
            current.entry,
            expectedSourceRev,
            expectedLocalRev,
          );
          if (result.ok) {
            setEntries((prev) =>
              prev.map((item) =>
                catalogEntryKey(item.scope, item.entry.source.sourceId) ===
                targetKey
                  ? { ...item, entry: result.entry }
                  : item,
              ),
            );
          }
          return result;
        }}
        onDeleteLocalEntry={(view) => {
          const targetKey = catalogEntryKey(
            view.scope,
            view.entry.source.sourceId,
          );
          setEntries((prev) =>
            prev.filter(
              (item) =>
                catalogEntryKey(item.scope, item.entry.source.sourceId) !==
                targetKey,
            ),
          );
          updateProvider(view.provider, (p) => ({
            ...p,
            status: {
              ...p.status,
              retainedCount: Math.max(0, p.status.retainedCount - 1),
              unavailableCount: !view.entry.available
                ? Math.max(0, p.status.unavailableCount - 1)
                : p.status.unavailableCount,
            },
          }));
        }}
        onSelectForSession={(view) => {
          const id = catalogEntryKey(view.scope, view.entry.source.sourceId);
          setSessionPriorIds((prev) =>
            prev.includes(id) ? prev : [...prev, id],
          );
        }}
      />
    </main>
  );
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Harness />
  </StrictMode>,
);
