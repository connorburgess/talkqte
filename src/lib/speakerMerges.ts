/** Speakers the person marked as the same person as another
 * (`speakerId` -> the speaker it joins). Lines keep their own speaker ID;
 * only the label they show joins, so removing an entry restores the split. */
export type SpeakerMerges = Record<number, number>;

export interface SpeakerOption {
  speakerId: number;
  label: string;
}

/** The speaker whose label a line of `speakerId` shows. */
export function mergedSpeaker(
  speakerId: number,
  merges: SpeakerMerges | undefined,
): number {
  return merges?.[speakerId] ?? speakerId;
}

/** The label a line of `speakerId` shows, following a merge. */
export function speakerLabel(
  speakerId: number,
  names: Record<number, string> | undefined,
  merges: SpeakerMerges | undefined,
): string {
  const shown = mergedSpeaker(speakerId, merges);
  return names?.[shown] ?? `Speaker ${shown + 1}`;
}

/** The other speakers (after merges) that `speakerId` could join, and the
 * speakers already joined into it, in speaker order. */
export function speakerMergeOptions(
  speakerId: number,
  heard: Iterable<number>,
  names: Record<number, string> | undefined,
  merges: SpeakerMerges | undefined,
): { targets: SpeakerOption[]; joined: SpeakerOption[] } {
  const ids = [...new Set(heard)].sort((a, b) => a - b);
  const shown = mergedSpeaker(speakerId, merges);
  const targets: SpeakerOption[] = [];
  const joined: SpeakerOption[] = [];
  for (const id of ids) {
    const into = merges?.[id];
    if (into === undefined) {
      if (id !== shown) {
        targets.push({ speakerId: id, label: speakerLabel(id, names, merges) });
      }
    } else if (into === shown) {
      joined.push({ speakerId: id, label: names?.[id] ?? `Speaker ${id + 1}` });
    }
  }
  return { targets, joined };
}

/** Fictional stand-in for the engine's flat speaker merge. */
export function previewMergeSpeakers(
  merges: Record<number, number> | undefined,
  from: number,
  into: number,
): Record<number, number> {
  const root = merges?.[into] ?? into;
  if (root === from || merges?.[from] === root)
    throw new Error('Those speakers can no longer be joined or split.');
  const next: Record<number, number> = {};
  for (const [key, value] of Object.entries(merges ?? {}))
    next[Number(key)] = value === from ? root : value;
  next[from] = root;
  return next;
}

/** Who a saved line is from; empty when a one-source meeting cannot say. */
export function lineSpeaker(
  line: { speakerId?: number; label?: 'you' | 'them' },
  names?: Record<number, string>,
  merges?: Record<number, number>,
): string {
  if (line.speakerId !== undefined)
    return speakerLabel(line.speakerId, names, merges);
  return line.label ? { you: 'You', them: 'Them' }[line.label] : '';
}
