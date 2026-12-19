import {
  cueProviderName,
  transcriptionProviderName,
  type CueProvider,
  type KeysStatus,
  type TranscriptionProvider,
} from './providerKeys';

/** Whether the selected transcription or cue provider key is currently notSet. */
export function missingSelectedProviders(
  keys: KeysStatus | undefined,
  stt: TranscriptionProvider,
  cue: CueProvider,
): { sttMissing: boolean; cueMissing: boolean } {
  if (!keys || keys.store?.available === false) {
    return { sttMissing: false, cueMissing: false };
  }
  return {
    sttMissing: (keys[stt]?.state ?? 'notSet') === 'notSet',
    cueMissing: (keys[cue]?.state ?? 'notSet') === 'notSet',
  };
}

/** Concise Step 2 status naming every still-missing selected key at once. */
export function step2MissingKeysNote(
  keys: KeysStatus | undefined,
  stt: TranscriptionProvider,
  cue: CueProvider,
): string | null {
  const { sttMissing, cueMissing } = missingSelectedProviders(keys, stt, cue);
  const sttName = transcriptionProviderName(stt);
  const cueName = cueProviderName(cue);
  if (sttMissing && cueMissing) {
    return `Still needed: ${sttName} (transcription) and ${cueName} (cues).`;
  }
  if (sttMissing) {
    return `Still needed: ${sttName} (transcription).`;
  }
  if (cueMissing) {
    return `Still needed: ${cueName} (cues).`;
  }
  return null;
}

/** Step 4 "Not ready to start" reason that names both missing selected keys
 * at once instead of revealing the second only after the first is saved. */
export function step4NotReadyReason(
  liveUnavailableReason: string | null | undefined,
  keys: KeysStatus | undefined,
  stt: TranscriptionProvider,
  cue: CueProvider,
): string | null {
  if (!liveUnavailableReason) return null;
  const cleaned = liveUnavailableReason.replace(/ in Settings/g, '');
  if (!cleaned.startsWith('Add your ')) return cleaned;
  const { sttMissing, cueMissing } = missingSelectedProviders(keys, stt, cue);
  const sttName = transcriptionProviderName(stt);
  const cueName = cueProviderName(cue);
  if (sttMissing && cueMissing) {
    return `Add your ${sttName} (transcription) and ${cueName} (cues) API keys to start a live session.`;
  }
  if (sttMissing) {
    return `Add your ${sttName} (transcription) API key to start a live session.`;
  }
  if (cueMissing) {
    return `Add your ${cueName} (cues) API key to start a live session.`;
  }
  return cleaned;
}
