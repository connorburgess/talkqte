const MAX_CHIPS = 4;
const MAX_CHIP_CHARS = 28;
const MAX_CHIP_WORDS = 3;

const GENERIC_LABELS = ['Teammate', 'External'] as const;

const MONTHS =
  '(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)';

const DATE_OR_TIME_PATTERNS: RegExp[] = [
  new RegExp(`\\b\\d{1,2}\\s+${MONTHS}(?:\\s*,?\\s*\\d{2,4})?\\b`, 'gi'),
  new RegExp(
    `\\b${MONTHS}\\s+\\d{1,2}(?:st|nd|rd|th)?(?:\\s*,?\\s*\\d{2,4})?\\b`,
    'gi',
  ),
  /\b\d{4}-\d{1,2}-\d{1,2}\b/g,
  /\b\d{1,2}\/\d{1,2}(?:\/\d{2,4})?\b/g,
  /\b\d{1,2}:\d{2}(?::\d{2})?(?:\s*(?:am|pm|utc|gmt|pst|pdt|est|edt|cst|cdt|mst|mdt|cet|cest|ist|jst|aest))?\b/gi,
  /\bQ[1-4]\b/gi,
  /\b(?:19|20)\d{2}\b/g,
];

const GENERIC_MEETING_WORDS = new Set([
  '1:1',
  '1-1',
  '1-on-1',
  'agenda',
  'alignment',
  'all',
  'am',
  'annual',
  'biweekly',
  'call',
  'catch-up',
  'catchup',
  'cet',
  'cest',
  'chat',
  'check-in',
  'checkin',
  'cdt',
  'cst',
  'daily',
  'debrief',
  'demo',
  'discussion',
  'edt',
  'est',
  'everyone',
  'external',
  'follow-up',
  'followup',
  'gmt',
  'group',
  'intro',
  'ist',
  'jst',
  'kick-off',
  'kickoff',
  'live',
  'mdt',
  'meeting',
  'meetings',
  'monthly',
  'mst',
  'no',
  'notes',
  'onboarding',
  'pdt',
  'planning',
  'pm',
  'pre-call',
  'prep',
  'pst',
  'quarterly',
  'recap',
  'retro',
  'retrospective',
  'review',
  'roadmap',
  'session',
  'speaker',
  'stand-up',
  'standup',
  'sync',
  'team',
  'teammate',
  'them',
  'touchpoint',
  'triage',
  'update',
  'updates',
  'us',
  'utc',
  'weekly',
  'with',
  'yet',
  'you',
]);

function trimPunctuation(text: string): string {
  return text
    .replace(/^[\s"'`“”‘’(\[{,;:|/\\—–-]+/, '')
    .replace(/[\s"'`“”‘’)\]},.;:|/\\—–-]+$/, '')
    .trim();
}

function cleanPartyCandidate(raw: string): string | null {
  let text = raw.trim();
  if (!text || /https?:\/\/|@/i.test(text)) return null;

  for (const pattern of DATE_OR_TIME_PATTERNS) {
    text = text.replace(pattern, ' ');
  }
  text = trimPunctuation(text.replace(/\s+/g, ' '));
  if (!text) return null;

  const words = text.split(' ').map(trimPunctuation).filter(Boolean);
  while (
    words.length > 0 &&
    GENERIC_MEETING_WORDS.has(words[0].toLowerCase())
  ) {
    words.shift();
  }
  while (
    words.length > 0 &&
    GENERIC_MEETING_WORDS.has(words[words.length - 1].toLowerCase())
  ) {
    words.pop();
  }

  const cleaned = words.join(' ').trim();
  if (
    !cleaned ||
    cleaned.length < 2 ||
    cleaned.length > MAX_CHIP_CHARS ||
    words.length > MAX_CHIP_WORDS
  ) {
    return null;
  }
  if (!/\p{L}/u.test(cleaned)) return null;
  if (/^\d+$/.test(cleaned) || /^speaker\s+\d+$/i.test(cleaned)) return null;
  if (
    words.every(
      (word) =>
        GENERIC_MEETING_WORDS.has(word.toLowerCase()) || /^\d+$/.test(word),
    )
  ) {
    return null;
  }
  return cleaned;
}

function splitPartyExpression(segment: string): string[] {
  const results: string[] = [];
  const withSplit = segment.split(/\s+with\s+/i);
  for (const part of withSplit) {
    const pieces = part.split(/\s*(?:<>|<->|\/|×)\s*|\s+[x+&]\s+/i);
    for (const piece of pieces) {
      const candidate = cleanPartyCandidate(piece);
      if (candidate) results.push(candidate);
    }
  }
  return results;
}

function extractTitleParties(meetingTitle: string): string[] {
  const normalized = meetingTitle
    .replace(/\bhttps?:\/\/\S+/gi, ' ')
    .trim()
    .replace(/\s+/g, ' ');
  if (!normalized || normalized.length > 160) return [];

  // Default timestamped fallback titles carry no party info.
  if (/^meeting\s*,/i.test(normalized)) return [];

  // Topic separators (`:`, `—`, `–`, ` - `) put the party on the left and
  // the agenda/topic on the right; only inspect the right if the left holds
  // nothing other than generic words (e.g. `Weekly sync: Northwind`).
  const topicMatch = normalized.match(/^(.+?)(?::\s+|\s+[—–-]\s+)(.+)$/);
  if (topicMatch) {
    const left = splitPartyExpression(topicMatch[1]);
    if (left.length > 0) return left;
    return splitPartyExpression(topicMatch[2]);
  }

  // Without a topic or explicit two-party/`with` separator, skip single
  // unpatterned titles conservatively so topics don't become fake org names.
  if (!/(?:<>|<->|\/|×|\s+[x+&]\s+|\s+with\s+)/i.test(normalized)) {
    return [];
  }
  return splitPartyExpression(normalized);
}

/** Builds up to 4 concise, deduplicated 1-click speaker label chips from
 * attendee names offered for the prepared meeting (first), an optional
 * meeting title, plus generic `Teammate` and `External` options, omitting
 * whichever label already matches the speaker's current label. A chip only
 * applies when clicked. */
export function speakerQuickLabels(
  meetingTitle?: string | null,
  currentLabel?: string | null,
  attendeeNames: readonly (string | null | undefined)[] = [],
): string[] {
  const currentKey = (currentLabel ?? '').trim().toLowerCase();
  const generics = GENERIC_LABELS.filter(
    (label) => label.toLowerCase() !== currentKey,
  );
  const maxParties = Math.max(0, MAX_CHIPS - generics.length);

  const parties: string[] = [];
  const seen = new Set<string>(
    GENERIC_LABELS.map((label) => label.toLowerCase()),
  );
  if (currentKey) seen.add(currentKey);

  for (const raw of attendeeNames) {
    const name = raw?.trim().replace(/\s+/g, ' ');
    if (!name || name.length > 80) continue;
    const key = name.toLowerCase();
    if (seen.has(key) || parties.length >= maxParties) continue;
    seen.add(key);
    parties.push(name);
  }

  if (meetingTitle && parties.length < maxParties) {
    for (const candidate of extractTitleParties(meetingTitle)) {
      const key = candidate.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      parties.push(candidate);
      if (parties.length >= maxParties) break;
    }
  }

  return [...parties, ...generics].slice(0, MAX_CHIPS);
}
