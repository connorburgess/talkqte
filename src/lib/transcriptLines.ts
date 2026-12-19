import type { Segment, Snapshot } from './types';
import type { EchoLine } from './transcription';

export function transcriptLines(state: Snapshot) {
  const lines: { segment: Segment; echo?: EchoLine }[] = state.transcript.map(
    (segment) => ({ segment }),
  );
  for (const echo of state.sources?.echoes ?? [])
    lines.push({ segment: echo, echo });
  return lines.sort((a, b) => a.segment.atMs - b.segment.atMs);
}

/** Suppressed echoes are hidden in the normal transcript until explicitly kept. */
export function visibleTranscriptLine({ echo }: { echo?: EchoLine }) {
  return !echo || !!echo.kept;
}
