import { useState } from 'react';
import {
  checkPermissions,
  permissionCheckAvailable,
  permissionProviderName,
  type PermissionState,
  type PermissionsCheck,
} from '../lib/permissionCheck';

function keyLine(state: PermissionState): string {
  return state === 'ready'
    ? 'Allowed. A session will not ask again until TalkQTE quits.'
    : 'Not allowed. Check again and choose Always Allow when macOS asks, or remove and re-enter the key.';
}

function microphoneLine(state: PermissionState): string {
  switch (state) {
    case 'ready':
      return 'Allowed.';
    case 'denied':
      return 'Denied. Turn on TalkQTE in System Settings → Privacy & Security → Microphone.';
    default:
      return 'Could not be checked here; macOS asks when a session starts.';
  }
}

/** Settings → Check permissions: asks for everything a live session needs
 * in one go, before a meeting, so macOS dialogs never appear during one. */
export function PermissionCheck() {
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<PermissionsCheck | null>(null);
  const [error, setError] = useState('');

  if (!permissionCheckAvailable) return null;

  async function run() {
    setBusy(true);
    setError('');
    try {
      setResult(await checkPermissions());
    } catch (reason) {
      setError(
        typeof reason === 'string'
          ? reason
          : reason instanceof Error
            ? reason.message
            : 'The permission check could not finish. Try again.',
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="setting" aria-labelledby="permission-check-heading">
      <div>
        <h2 id="permission-check-heading">Permissions</h2>
        <p>
          macOS asks before TalkQTE can use your saved keys and your microphone,
          and may ask again after TalkQTE is updated. Check now, before a
          meeting, so it does not ask during one. If macOS asks for your
          Keychain password, choose Always Allow.
        </p>
        <button
          type="button"
          className="secondary-button"
          disabled={busy}
          onClick={() => void run()}
        >
          {busy ? 'Checking…' : 'Check permissions'}
        </button>
        {busy && (
          <p className="small muted" role="status">
            macOS may show a dialog now. Nothing is recorded or sent.
          </p>
        )}
        {error && (
          <p role="alert" className="setting-error">
            {error}
          </p>
        )}
        {result && !busy && (
          <ul className="permission-check-list" aria-label="Permission check">
            {result.keys.length === 0 ? (
              <li>No keys are saved yet, so there is nothing to allow.</li>
            ) : (
              result.keys.map(({ provider, state }) => (
                <li key={provider} data-permission-state={state}>
                  <strong>{permissionProviderName(provider)} key:</strong>{' '}
                  {keyLine(state)}
                </li>
              ))
            )}
            <li data-permission-state={result.microphone}>
              <strong>Microphone:</strong> {microphoneLine(result.microphone)}
            </li>
            {result.systemAudio === 'atFirstSession' && (
              <li data-permission-state="atFirstSession">
                <strong>Screen &amp; System Audio Recording:</strong> macOS asks
                the first time a session listens to system audio; it cannot be
                asked ahead without recording.
              </li>
            )}
          </ul>
        )}
      </div>
    </section>
  );
}
