import { useEffect, useState } from 'react';
import { desktop } from '../lib/bridge';
import {
  formatBuildSourceChanges,
  readBuildInfo,
  type BuildInfo,
} from '../lib/build-info';
import {
  checkForUpdates,
  downloadAndInstallUpdate,
  setCheckForUpdatesAtLaunch,
  watchUpdates,
  type UpdateHoldReason,
  type UpdateStatus,
} from '../lib/updates';

function failureMessage(failure: unknown, fallback: string) {
  if (typeof failure === 'string' && failure) return failure;
  if (failure instanceof Error && failure.message) return failure.message;
  return fallback;
}

/** What an update waits for, in the words of what is running. */
const PAUSED: Record<UpdateHoldReason, string> = {
  liveSession: 'Update paused until this session ends',
  microphone: 'Update paused while the microphone is in use',
  applicationAudio: 'Update paused while an app’s audio is being captured',
  dictation: 'Update paused until dictation stops',
};

function progressSummary(status: UpdateStatus): string {
  if (status.phase === 'installing') return 'Installing update…';
  if (status.phase === 'restarting') return 'Restarting TalkQTE…';
  const downloaded = status.downloadedBytes ?? 0;
  const total = status.totalBytes ?? 0;
  if (total > 0) {
    const percent = Math.min(100, Math.round((downloaded / total) * 100));
    return `Downloading update… ${percent}%`;
  }
  return 'Downloading update…';
}

/** Settings → Updates: current version, launch-check toggle, manual check,
 * and install/restart offer when no live session, mic check, or dictation is active. */
export function UpdateSettings({
  initialStatus = null,
}: {
  initialStatus?: UpdateStatus | null;
}) {
  const [status, setStatus] = useState<UpdateStatus | null>(initialStatus);
  const [buildInfo, setBuildInfo] = useState<BuildInfo | null>(null);
  const [buildLoaded, setBuildLoaded] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    if (!desktop) return;
    let alive = true;
    let stop: (() => void) | undefined;
    readBuildInfo()
      .then((info) => {
        if (!alive) return;
        setBuildInfo(info);
        setBuildLoaded(true);
      })
      .catch(() => {
        if (!alive) return;
        setBuildInfo(null);
        setBuildLoaded(true);
      });
    watchUpdates((next) => {
      if (!alive) return;
      setStatus(next);
      if (next.phase !== 'error' && next.error === undefined) {
        setError('');
      } else if (next.error) {
        setError(next.error);
      }
    })
      .then((unlisten) => {
        if (alive) stop = unlisten;
        else unlisten();
      })
      .catch(() => {
        if (alive) setError('Update controls are unavailable.');
      });
    return () => {
      alive = false;
      stop?.();
    };
  }, []);

  if (!desktop) return null;
  if (!status) {
    return error ? (
      <section className="setting" aria-labelledby="settings-update-heading">
        <div className="update-settings">
          <h3
            className="setting-heading"
            id="settings-update-heading"
            tabIndex={-1}
          >
            Updates
          </h3>
          <p className="update-error" role="alert">
            {error}
          </p>
        </div>
      </section>
    ) : null;
  }

  const paused = status.hold !== null;
  const inProgress =
    status.phase === 'checking' ||
    status.phase === 'downloading' ||
    status.phase === 'installing' ||
    status.phase === 'restarting';
  const canCheck =
    !busy && !inProgress && !status.labRun && status.configured && !paused;
  const shownError = error || status.error || '';

  return (
    <section className="setting" aria-labelledby="settings-update-heading">
      <div className="update-settings">
        <div className="setting-header">
          <h3
            className="setting-heading"
            id="settings-update-heading"
            tabIndex={-1}
          >
            Updates
          </h3>
          <span className="update-version">v{status.currentVersion}</span>
        </div>
        <p>
          Checks signed GitHub Releases. Never during a session, mic check, or
          dictation.
        </p>

        <label className="processing-option">
          <input
            type="checkbox"
            checked={status.checkAtLaunch}
            disabled={busy || inProgress || status.labRun}
            onChange={(event) => {
              const enabled = event.target.checked;
              setBusy(true);
              setError('');
              setCheckForUpdatesAtLaunch(enabled)
                .then((next) => setStatus(next))
                .catch((failure) =>
                  setError(
                    failureMessage(
                      failure,
                      'The update preference was not saved.',
                    ),
                  ),
                )
                .finally(() => setBusy(false));
            }}
          />
          <span>Check for updates on launch</span>
        </label>

        {status.labRun && (
          <p className="small muted" role="status">
            Lab runs do not check for updates.
          </p>
        )}

        {!status.labRun && !status.configured && (
          <p className="small muted" role="status">
            Automatic updates are not set up for this copy of TalkQTE yet. To
            get a newer version, install the new app over this one.
          </p>
        )}

        {/* A copy that never updates has nothing to pause. */}
        {status.hold && status.configured && !status.labRun && (
          <p className="update-paused" role="status">
            {PAUSED[status.hold]}
          </p>
        )}

        <div className="update-actions">
          <button
            type="button"
            className="secondary-button"
            disabled={!canCheck}
            onClick={() => {
              setBusy(true);
              setError('');
              checkForUpdates()
                .then((next) => {
                  setStatus(next);
                  if (next.error) setError(next.error);
                })
                .catch((failure) =>
                  setError(
                    failureMessage(
                      failure,
                      'Could not check for updates right now.',
                    ),
                  ),
                )
                .finally(() => setBusy(false));
            }}
          >
            {status.phase === 'checking'
              ? 'Checking for updates…'
              : 'Check for updates'}
          </button>
          {status.phase === 'upToDate' && !paused && !shownError && (
            <span className="small muted" role="status">
              TalkQTE is up to date.
            </span>
          )}
        </div>

        {!paused && status.available && (
          <div
            className="update-offer"
            role="group"
            aria-label={`Update available: v${status.available.version}`}
          >
            <div className="update-offer-head">
              <h4 className="update-offer-title">
                Update available: v{status.available.version}
              </h4>
            </div>
            {status.available.notes && (
              <p className="update-notes">{status.available.notes}</p>
            )}
            <p className="small muted">
              Restarting quits TalkQTE; export or keep any session notes you
              want to save first.
            </p>
            {(status.phase === 'downloading' ||
              status.phase === 'installing' ||
              status.phase === 'restarting') && (
              <div className="update-progress" role="status">
                <progress
                  aria-label="Update download progress"
                  value={
                    status.phase === 'downloading' &&
                    status.totalBytes &&
                    status.totalBytes > 0
                      ? (status.downloadedBytes ?? 0)
                      : undefined
                  }
                  max={
                    status.phase === 'downloading' &&
                    status.totalBytes &&
                    status.totalBytes > 0
                      ? status.totalBytes
                      : undefined
                  }
                />
                <span className="small muted">{progressSummary(status)}</span>
              </div>
            )}
            <div className="update-offer-actions">
              <button
                type="button"
                className="primary-button"
                disabled={busy || inProgress}
                onClick={() => {
                  setBusy(true);
                  setError('');
                  downloadAndInstallUpdate()
                    .then((next) => {
                      setStatus(next);
                      if (next.error) setError(next.error);
                    })
                    .catch((failure) =>
                      setError(
                        failureMessage(
                          failure,
                          'Could not download and install the update.',
                        ),
                      ),
                    )
                    .finally(() => setBusy(false));
                }}
              >
                {status.phase === 'downloading' ||
                status.phase === 'installing' ||
                status.phase === 'restarting'
                  ? progressSummary(status)
                  : 'Download and restart'}
              </button>
            </div>
          </div>
        )}

        {shownError && (
          <p className="update-error" role="alert">
            {shownError}
          </p>
        )}

        {buildLoaded && (
          <div className="update-build-section">
            <h4 className="update-build-heading">Build details</h4>
            {buildInfo ? (
              <dl className="update-build-details" aria-label="Build details">
                <dt>Source commit</dt>
                <dd>{buildInfo.commit}</dd>
                <dt>Source changes</dt>
                <dd>{formatBuildSourceChanges(buildInfo.dirty)}</dd>
                <dt>Build profile</dt>
                <dd>{buildInfo.profile}</dd>
                <dt>Target</dt>
                <dd>{buildInfo.target}</dd>
                {buildInfo.sourceDateEpoch !== null && (
                  <>
                    <dt>Source date (UTC)</dt>
                    <dd>
                      {new Date(buildInfo.sourceDateEpoch * 1000).toISOString()}
                    </dd>
                  </>
                )}
              </dl>
            ) : (
              <p className="small muted">Build identity unavailable.</p>
            )}
          </div>
        )}
      </div>
    </section>
  );
}
