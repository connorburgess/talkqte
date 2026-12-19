import type {
  CommitmentCorrection,
  CommitmentSourceRef,
  ConfirmedCommitment,
  KeptMeeting,
} from './meetingHistory';
import { clockTime } from './types';

export const MAX_COMMITMENT_SOURCES = 8;
export const MAX_COMMITMENT_OWNER_CHARS = 80;
export const MAX_COMMITMENT_DUE_CHARS = 80;
export const MAX_COMMITMENT_TEXT_CHARS = 1_000;

export interface ConfirmableActionItem {
  /** 1-based line number in the meeting's effective kept notes. */
  lineNumber: number;
  /** Exact heading text from the Action items section. */
  sectionHeading: string;
  /** Exact verbatim line from effective kept notes (without trailing CR). */
  lineText: string;
  /** Verbatim extracted action text (list marker stripped, end trimmed). */
  quotedText: string;
  /** Verified note line ref plus any matching transcript timestamp refs. */
  sources: CommitmentSourceRef[];
}

export function effectiveNotesRevision(
  meeting: Pick<KeptMeeting, 'notesRevision'>,
): number {
  const rev = meeting.notesRevision;
  return typeof rev === 'number' && Number.isInteger(rev) && rev >= 1 ? rev : 1;
}

const TRANSCRIPT_CITATION = /transcript ((?:\d+:\d{2})(?:, \d+:\d{2})*)/g;

function recognizeActionItemsHeading(
  line: string,
): { isActionItems: boolean; heading: string } | null {
  const match = /^ {0,3}(#{1,6})[ \t]+(.+?)\s*#*$/.exec(line);
  if (!match) return null;
  const heading = match[2].trim();
  if (!heading) return null;
  const normalized = heading
    .replace(/:+$/, '')
    .trim()
    .replace(/\s+/g, ' ')
    .toLowerCase();
  const isActionItems =
    normalized === 'action items' ||
    normalized === 'action item' ||
    normalized === 'actions';
  return { isActionItems, heading };
}

function isPlaceholderLine(trimmed: string): boolean {
  const normalized = trimmed.replace(/\.+$/, '').toLowerCase();
  return normalized === 'none stated' || normalized === 'none';
}

function stripListMarker(line: string): string | null {
  const bullet = /^ {0,3}(?:[-*+] |\d+[.)] )(.*)$/.exec(line);
  return bullet ? bullet[1].trimEnd() : null;
}

function isFenceDelimiter(line: string): string | null {
  const fence = /^ {0,3}(`{3,}|~{3,})/.exec(line);
  return fence ? fence[1][0] : null;
}

/**
 * Extracts confirmable action items from a kept meeting's effective kept notes
 * using the exact same Action items section and 1-based line-number rules as
 * Rust's `series::extract_meeting_loose_ends` / `commitments::verify_sources_and_quote`.
 */
export function extractConfirmableActionItems(
  meeting: Pick<
    KeptMeeting,
    'meetingNotes' | 'meetingNotesEdit' | 'transcript'
  >,
): ConfirmableActionItem[] {
  const effective = meeting.meetingNotesEdit ?? meeting.meetingNotes;
  if (!effective || !effective.trim()) return [];

  let currentHeading: string | null = null;
  let inFence: string | null = null;
  const items: ConfirmableActionItem[] = [];
  const rawLines = effective.split('\n');

  for (let i = 0; i < rawLines.length; i++) {
    const lineNumber = i + 1;
    const line = rawLines[i].replace(/\r$/, '');
    const trimmed = line.trim();

    const fence = isFenceDelimiter(line);
    if (inFence) {
      if (fence === inFence) inFence = null;
      continue;
    }
    if (fence) {
      inFence = fence;
      continue;
    }

    const heading = recognizeActionItemsHeading(line);
    if (heading) {
      currentHeading = heading.isActionItems ? heading.heading : null;
      continue;
    }

    if (!currentHeading) continue;
    if (!trimmed || isPlaceholderLine(trimmed)) continue;

    const entryText = stripListMarker(line);
    if (!entryText || !entryText.trim()) continue;

    const sources: CommitmentSourceRef[] = [
      {
        kind: 'note',
        lineNumber,
        sectionHeading: currentHeading,
        lineText: line,
      },
    ];

    // Attach exact matching transcript citations when the note line cites
    // transcript times (e.g. "(transcript 0:09, 1:05)").
    const seenTranscriptIndices = new Set<number>();
    for (const match of entryText.matchAll(TRANSCRIPT_CITATION)) {
      for (const time of match[1].split(', ')) {
        if (sources.length >= MAX_COMMITMENT_SOURCES) break;
        const lineIndex = meeting.transcript.findIndex(
          (entry) =>
            clockTime(entry.atMs) === time && entry.text.trim().length > 0,
        );
        if (lineIndex >= 0 && !seenTranscriptIndices.has(lineIndex)) {
          seenTranscriptIndices.add(lineIndex);
          const transcriptLine = meeting.transcript[lineIndex];
          sources.push({
            kind: 'transcript',
            lineIndex,
            atMs: transcriptLine.atMs,
            text: transcriptLine.text,
          });
        }
      }
    }

    items.push({
      lineNumber,
      sectionHeading: currentHeading,
      lineText: line,
      quotedText: entryText,
      sources,
    });
  }

  return items;
}

export function primaryNoteSource(
  sources: CommitmentSourceRef[],
): Extract<CommitmentSourceRef, { kind: 'note' }> | null {
  for (const source of sources) {
    if (source.kind === 'note') return source;
  }
  return null;
}

export function transcriptSources(
  sources: CommitmentSourceRef[],
): Extract<CommitmentSourceRef, { kind: 'transcript' }>[] {
  return sources.filter(
    (source): source is Extract<CommitmentSourceRef, { kind: 'transcript' }> =>
      source.kind === 'transcript',
  );
}

/**
 * Checks whether a persisted commitment on a kept meeting still matches the
 * meeting's current `notesRevision`, cited note/transcript sources, and verbatim
 * quoted wording. Mirrors Rust's `verify_commitment_freshness`.
 */
export function isCommitmentFresh(
  meeting: Pick<
    KeptMeeting,
    'notesRevision' | 'meetingNotes' | 'meetingNotesEdit' | 'transcript'
  >,
  commitment: ConfirmedCommitment,
  extractedActions?: ConfirmableActionItem[],
): boolean {
  if (commitment.notesRevision !== effectiveNotesRevision(meeting)) {
    return false;
  }
  const actions = extractedActions ?? extractConfirmableActionItems(meeting);
  const noteRefs = commitment.sources.filter(
    (source): source is Extract<CommitmentSourceRef, { kind: 'note' }> =>
      source.kind === 'note',
  );
  if (noteRefs.length === 0) return false;

  for (const source of commitment.sources) {
    if (source.kind === 'transcript') {
      const line = meeting.transcript[source.lineIndex];
      if (!line || line.atMs !== source.atMs || line.text !== source.text) {
        return false;
      }
    }
  }

  let primaryQuoted: string | null = null;
  for (const noteRef of noteRefs) {
    const matched = actions.find(
      (action) =>
        action.lineNumber === noteRef.lineNumber &&
        action.sectionHeading === noteRef.sectionHeading &&
        action.lineText === noteRef.lineText,
    );
    if (!matched) return false;
    if (primaryQuoted === null) primaryQuoted = matched.quotedText;
  }

  return primaryQuoted === commitment.quotedText;
}

/**
 * Trims optional correction fields and omits empty strings so missing owners
 * and dates stay undefined (blank in UI; never inferred or saved as placeholders).
 */
export function normalizeCorrection(draft: {
  owner?: string;
  due?: string;
  text?: string;
}): CommitmentCorrection {
  const owner = draft.owner?.trim() ?? '';
  const due = draft.due?.trim() ?? '';
  const text = draft.text?.trim() ?? '';
  const out: CommitmentCorrection = {};
  if (owner) out.owner = owner;
  if (due) out.due = due;
  if (text) out.text = text;
  return out;
}
