import { useEffect, useState } from 'react';
import './BuildVersion.css';
import {
  formatBuildSummary,
  readBuildInfo,
  type BuildInfo,
} from '../lib/build-info';

/** Quiet single-line sidebar footer; only clickable when a real update is available. */
export function BuildVersion({
  read = readBuildInfo,
  updateVersion = null,
  onOpenUpdates,
}: {
  read?: () => Promise<BuildInfo | null>;
  updateVersion?: string | null;
  onOpenUpdates?: () => void;
}) {
  const [info, setInfo] = useState<BuildInfo | null>(null);
  const [state, setState] = useState<'loading' | 'ready' | 'preview' | 'error'>(
    'loading',
  );
  useEffect(() => {
    let active = true;
    read()
      .then((value) => {
        if (!active) return;
        setInfo(value);
        setState(value ? 'ready' : 'preview');
      })
      .catch(() => {
        if (active) setState('error');
      });
    return () => {
      active = false;
    };
  }, [read]);

  const label =
    state === 'ready' && info
      ? formatBuildSummary(info)
      : state === 'preview'
        ? 'Browser preview'
        : state === 'error'
          ? 'Build identity unavailable'
          : 'Reading build identity…';

  return (
    <div className="version build-version">
      <span
        className="build-version-identity"
        title={state === 'ready' && info ? `TalkQTE ${label}` : undefined}
      >
        {label}
      </span>
      {updateVersion && onOpenUpdates && (
        <button
          type="button"
          className="build-version-update"
          title={`Update available: v${updateVersion}. Open update settings`}
          onClick={onOpenUpdates}
        >
          <span className="build-version-update-dot" aria-hidden="true" />
          <span className="build-version-update-label">
            Update · v{updateVersion}
          </span>
        </button>
      )}
    </div>
  );
}
