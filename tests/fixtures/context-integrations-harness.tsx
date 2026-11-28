import { StrictMode, useState } from 'react';
import { createRoot } from 'react-dom/client';
import '../../src/tokens.css';
import '../../src/styles.css';
import { ContextIntegrations } from '../../src/components/ContextIntegrations';
import { ContextLibrary } from '../../src/components/ContextLibrary';
import {
  createFictionalIntegrationFixtures,
  editEntryLocalSummary,
  revertEntryLocalSummary,
  type CatalogEntryView,
  type IntegrationProviderSnapshot,
  type ProviderId,
  type SyncState,
} from '../../src/lib/integrationCatalog';

function Harness() {
  const params = new URLSearchParams(window.location.search);
  const backendActivated = params.get('activated') === 'true';
  const overrideState = params.get('granolaState') as SyncState | null;
  const simulateConflict = params.get('simulateConflict') === 'true';

  const initial = createFictionalIntegrationFixtures();
  const [providers, setProviders] = useState<IntegrationProviderSnapshot[]>(
    () =>
      overrideState
        ? initial.providers.map((p) =>
            p.provider === 'granola'
              ? { ...p, status: { ...p.status, state: overrideState } }
              : p,
          )
        : initial.providers,
  );
  const [entries, setEntries] = useState<CatalogEntryView[]>(
    () => initial.entries,
  );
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
          const current = entries.find(
            (e) =>
              e.provider === view.provider &&
              e.entry.source.sourceId === view.entry.source.sourceId,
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
                item.provider === view.provider &&
                item.entry.source.sourceId === view.entry.source.sourceId
                  ? { ...item, entry: result.entry }
                  : item,
              ),
            );
          }
          return result;
        }}
        onRevertLocalSummary={(view, expectedSourceRev, expectedLocalRev) => {
          const current = entries.find(
            (e) =>
              e.provider === view.provider &&
              e.entry.source.sourceId === view.entry.source.sourceId,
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
                item.provider === view.provider &&
                item.entry.source.sourceId === view.entry.source.sourceId
                  ? { ...item, entry: result.entry }
                  : item,
              ),
            );
          }
          return result;
        }}
        onDeleteLocalEntry={(view) => {
          setEntries((prev) =>
            prev.filter(
              (item) =>
                !(
                  item.provider === view.provider &&
                  item.entry.source.sourceId === view.entry.source.sourceId
                ),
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
          const id = `${view.provider}:${view.entry.source.sourceId}`;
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
