import { useCallback, useEffect, useState } from 'react';
import {
  GRANOLA_UNACTIVATED_SNAPSHOT,
  UNAVAILABLE_FIREFLIES_HOST_STATUS,
  firefliesConnect,
  firefliesDisconnect,
  firefliesPauseSync,
  firefliesSetAutoSync,
  firefliesStatus,
  firefliesSyncNow,
  watchFirefliesHost,
} from '../lib/firefliesHost';
import {
  firefliesHostStatusToProviderSnapshot,
  type FirefliesDateWindow,
  type FirefliesHostStatus,
  type FirefliesSelection,
  type ProviderId,
} from '../lib/integrationCatalog';
import { ContextIntegrations } from './ContextIntegrations';

function errorMessage(error: unknown, fallback: string): string {
  if (error instanceof Error && error.message) return error.message;
  if (typeof error === 'string' && error) return error;
  return fallback;
}

/**
 * Production Settings → Integrations mount.
 * - Reads metadata-only `fireflies_status()` on mount (zero credential reads, zero network).
 * - Wires only the 6 implemented PR #503 Fireflies setup/sync commands;
 *   Granola continual sync stays explicitly disabled (workspace binding unverified).
 * - Keeps unbuilt detail/edit/delete/regeneration controls visibly unavailable.
 */
export function IntegrationsSettingsSection({
  onOpenImportedContext,
}: {
  onOpenImportedContext?: () => void;
}) {
  const [ffStatus, setFfStatus] = useState<FirefliesHostStatus>(
    UNAVAILABLE_FIREFLIES_HOST_STATUS,
  );
  const [busyProvider, setBusyProvider] = useState<ProviderId | null>(null);
  const [actionError, setActionError] = useState('');

  useEffect(() => {
    let alive = true;
    let stopWatch: (() => void) | undefined;

    firefliesStatus()
      .then((next) => {
        if (alive) setFfStatus(next);
      })
      .catch(() => {
        if (alive) setFfStatus(UNAVAILABLE_FIREFLIES_HOST_STATUS);
      });

    void watchFirefliesHost((next) => {
      if (alive) setFfStatus(next);
    }).then((unlisten) => {
      if (alive) stopWatch = unlisten;
      else unlisten();
    });

    return () => {
      alive = false;
      stopWatch?.();
    };
  }, []);

  const runFireflies = useCallback(
    async (work: () => Promise<FirefliesHostStatus>, fallbackError: string) => {
      setBusyProvider('fireflies');
      setActionError('');
      try {
        const next = await work();
        setFfStatus(next);
      } catch (error) {
        setActionError(errorMessage(error, fallbackError));
        // Re-read metadata-only status so UI reflects host truth after refusal.
        firefliesStatus()
          .then(setFfStatus)
          .catch(() => {});
      } finally {
        setBusyProvider(null);
      }
    },
    [],
  );

  const providers = [
    GRANOLA_UNACTIVATED_SNAPSHOT,
    firefliesHostStatusToProviderSnapshot(ffStatus),
  ];

  return (
    <ContextIntegrations
      providers={providers}
      backendActivated={false}
      busyProvider={busyProvider}
      actionError={actionError}
      onConnectFireflies={(
        apiKey: string | null,
        selection: FirefliesSelection,
        dateWindow: FirefliesDateWindow,
      ) =>
        runFireflies(
          () => firefliesConnect(apiKey, selection, dateWindow),
          'Could not connect Fireflies.',
        )
      }
      onToggleAutoSync={(provider, enabled) => {
        if (provider !== 'fireflies') return;
        void runFireflies(
          () => firefliesSetAutoSync(enabled),
          'Could not update Fireflies continual sync.',
        );
      }}
      onSyncNow={(provider) => {
        if (provider !== 'fireflies') return;
        void runFireflies(
          () => firefliesSyncNow(),
          'Could not start Fireflies scan.',
        );
      }}
      onPauseSync={(provider) => {
        if (provider !== 'fireflies') return;
        void runFireflies(
          () => firefliesPauseSync(),
          'Could not pause Fireflies sync.',
        );
      }}
      onDisconnect={(provider) => {
        if (provider !== 'fireflies') return;
        void runFireflies(
          () => firefliesDisconnect(),
          'Could not disconnect Fireflies.',
        );
      }}
      onOpenImportedContext={onOpenImportedContext}
    />
  );
}
