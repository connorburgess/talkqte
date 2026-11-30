import { invoke } from '@tauri-apps/api/core';
import { desktop } from './bridge';

/** One line of Settings → Check permissions, as Rust reports it
 * (src-tauri/src/permission_check.rs). No key text ever crosses IPC. */
export type PermissionState =
  'ready' | 'refused' | 'denied' | 'atFirstSession' | 'unavailable';

export type PermissionKeyProvider =
  'deepgram' | 'elevenlabs' | 'anthropic' | 'openai' | 'gemini';

export interface PermissionsCheck {
  keys: { provider: PermissionKeyProvider; state: PermissionState }[];
  microphone: PermissionState;
  systemAudio: PermissionState;
}

const STATES: readonly PermissionState[] = [
  'ready',
  'refused',
  'denied',
  'atFirstSession',
  'unavailable',
];
const PROVIDERS: readonly PermissionKeyProvider[] = [
  'deepgram',
  'elevenlabs',
  'anthropic',
  'openai',
  'gemini',
];

export function isPermissionsCheck(value: unknown): value is PermissionsCheck {
  if (!value || typeof value !== 'object') return false;
  const v = value as Record<string, unknown>;
  return (
    Array.isArray(v.keys) &&
    v.keys.every(
      (entry) =>
        !!entry &&
        typeof entry === 'object' &&
        PROVIDERS.includes(
          (entry as Record<string, unknown>).provider as PermissionKeyProvider,
        ) &&
        STATES.includes(
          (entry as Record<string, unknown>).state as PermissionState,
        ),
    ) &&
    STATES.includes(v.microphone as PermissionState) &&
    STATES.includes(v.systemAudio as PermissionState)
  );
}

export const permissionCheckAvailable = desktop;

export async function checkPermissions(): Promise<PermissionsCheck> {
  const reply = await invoke<unknown>('check_permissions');
  if (!isPermissionsCheck(reply)) {
    throw new Error('The permission check could not finish. Try again.');
  }
  return reply;
}

export function permissionProviderName(provider: PermissionKeyProvider) {
  switch (provider) {
    case 'deepgram':
      return 'Deepgram';
    case 'elevenlabs':
      return 'ElevenLabs';
    case 'anthropic':
      return 'Anthropic';
    case 'openai':
      return 'OpenAI';
    case 'gemini':
      return 'Gemini';
  }
}
