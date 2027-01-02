import {
  cueProviderName,
  transcriptionProviderName,
  type CueProvider,
  type KeysStatus,
  type TranscriptionProvider,
} from './providerKeys';

/** The selected providers with no key saved, and those whose saved key the
 * provider refused, each with what it is for. */
function selectedKeysNeeded(
  keys: KeysStatus | undefined,
  stt: TranscriptionProvider,
  cue: CueProvider,
): { missing: string[]; rejected: string[] } {
  if (!keys || keys.store?.available === false)
    return { missing: [], rejected: [] };
  const selected = [
    [keys[stt], `${transcriptionProviderName(stt)} (transcription)`],
    [keys[cue], `${cueProviderName(cue)} (cues)`],
  ] as const;
  const inState = (state: string) =>
    selected
      .filter(([key]) => (key?.state ?? 'notSet') === state)
      .map(([, name]) => name);
  return { missing: inState('notSet'), rejected: inState('rejected') };
}

/** Concise Step 2 status naming every selected key still needed at once. */
export function step2MissingKeysNote(
  keys: KeysStatus | undefined,
  stt: TranscriptionProvider,
  cue: CueProvider,
): string | null {
  const { missing, rejected } = selectedKeysNeeded(keys, stt, cue);
  const replace = rejected.length
    ? `${rejected.length > 1 ? 'new keys' : 'a new key'} for ${rejected.join(' and ')}`
    : '';
  const needed = [missing.join(' and '), replace].filter(Boolean);
  return needed.length ? `Still needed: ${needed.join(', and ')}.` : null;
}

/** Step 4 "Not ready to start" reason that names both selected keys still
 * needed at once instead of revealing the second only after the first. */
export function step4NotReadyReason(
  liveUnavailableReason: string | null | undefined,
  keys: KeysStatus | undefined,
  stt: TranscriptionProvider,
  cue: CueProvider,
): string | null {
  if (!liveUnavailableReason) return null;
  const cleaned = liveUnavailableReason.replace(/ in Settings/g, '');
  // Only a reason about keys is put in other words.
  if (!/^Add your | rejected your API key/.test(cleaned)) return cleaned;
  const { missing, rejected } = selectedKeysNeeded(keys, stt, cue);
  // One refused key and nothing else: the app's own words say it.
  if (!missing.length && rejected.length < 2) return cleaned;
  const keyOrKeys = (names: string[]) => (names.length > 1 ? 'keys' : 'key');
  const add = `Add your ${missing.join(' and ')} API ${keyOrKeys(missing)}`;
  const rejectedKeys = `the rejected ${rejected.join(' and ')} ${keyOrKeys(rejected)}`;
  if (!missing.length)
    return `Replace ${rejectedKeys} to start a live session.`;
  return rejected.length
    ? `${add} and replace ${rejectedKeys} to start a live session.`
    : `${add} to start a live session.`;
}
