import { useState } from 'react';
import { usePlatform, type PlatformCapabilities } from '../lib/platform';
import {
  checkPermissions,
  permissionCheckAvailable,
  permissionProviderName,
  type PermissionState,
  type PermissionsCheck,
} from '../lib/permissionCheck';

type Os = PlatformCapabilities['os'];

function keyLine(state: PermissionState, os: Os): string {
  if (os === 'windows')
    return state === 'ready'
      ? 'Read from Windows Credential Manager.'
      : 'Could not be read from Windows Credential Manager. Remove the key and enter it again.';
  if (os === 'linux' || os === 'other')
    return state === 'ready'
      ? 'Read from your desktop keyring.'
      : 'Could not be read from your desktop keyring. Unlock it or allow access, or remove the key and enter it again.';
  return state === 'ready'
    ? 'Allowed. A session will not ask again until TalkQTE quits.'
    : 'Not allowed. Check again and choose Always Allow when macOS asks, or remove and re-enter the key.';
}

function microphoneLine(state: PermissionState, os: Os): string {
  // Windows and Linux have no access prompt to answer ahead of time, so the
  // check cannot see the setting: say where it is instead of "Allowed."
  if (os === 'windows')
    return 'Windows does not ask ahead. If Settings → Privacy & security → Microphone does not let desktop apps use the microphone, a session cannot start until you turn that on.';
  if (os === 'linux' || os === 'other')
    return 'Not asked ahead on this system. TalkQTE uses the default input from your sound settings when a session starts.';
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
 * in one go, before a meeting, so macOS dialogs never appear during one. On
 * Windows and Linux it reads each saved key and names the platform's own
 * store and microphone setting. */
export function PermissionCheck() {
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<PermissionsCheck | null>(null);
  const [error, setError] = useState('');
  const platform = usePlatform();

  // Before Rust has said which platform this is, show nothing rather than
  // macOS words on Windows.
  if (!permissionCheckAvailable || !platform) return null;
  const os = platform.os;
  const macos = os === 'macos';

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

  const lines = result
    ? [
        ...(result.keys.length === 0
          ? [
              {
                id: 'none',
                state: undefined,
                name: '',
                text: 'No keys are saved yet, so there is nothing to allow.',
              },
            ]
          : result.keys.map(({ provider, state }) => ({
              id: provider,
              state,
              name: `${permissionProviderName(provider)} key:`,
              text: keyLine(state, os),
            }))),
        {
          id: 'microphone',
          state: result.microphone,
          name: 'Microphone:',
          text: microphoneLine(result.microphone, os),
        },
        ...(macos && result.systemAudio === 'atFirstSession'
          ? [
              {
                id: 'systemAudio',
                state: result.systemAudio,
                name: 'System Audio Recording Only:',
                text: 'macOS asks the first time a session listens to system audio; it cannot be asked ahead without recording.',
              },
            ]
          : []),
      ]
    : [];
  const waiting = macos
    ? 'macOS may show a dialog now. Nothing is recorded or sent.'
    : 'Nothing is recorded or sent.';

  return (
    <section className="setting" aria-labelledby="permission-check-heading">
      <div>
        <h3 className="setting-heading" id="permission-check-heading">
          Permissions
        </h3>
        <p>
          {macos
            ? 'macOS asks before TalkQTE can use your saved keys and your microphone, and may ask again after TalkQTE is updated. Check now, before a meeting, so it does not ask during one. If macOS asks for your Keychain password, choose Always Allow.'
            : os === 'windows'
              ? 'Check now, before a meeting, that TalkQTE can read your saved keys from Windows Credential Manager. Windows does not ask for them or for the microphone with a prompt.'
              : 'Check now, before a meeting, that TalkQTE can read your saved keys from your desktop keyring. Your keyring may ask you to unlock it.'}
        </p>
        <button
          type="button"
          className="secondary-button"
          disabled={busy}
          onClick={() => void run()}
        >
          {busy ? 'Checking…' : 'Check permissions'}
        </button>
        {/* Always there, so that a screen reader is told both the wait and
            the result. Errors have their own alert. */}
        <p className="visually-hidden" role="status">
          {busy
            ? waiting
            : lines.length > 0 &&
              `Check finished. ${lines.map(({ name, text }) => `${name} ${text}`.trim()).join(' ')}`}
        </p>
        {busy && <p className="small muted">{waiting}</p>}
        {error && (
          <p role="alert" className="setting-error">
            {error}
          </p>
        )}
        {result && !busy && (
          <ul className="permission-check-list" aria-label="Permission check">
            {lines.map(({ id, state, name, text }) => (
              <li key={id} data-permission-state={state}>
                {name && <strong>{name}</strong>} {text}
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}
