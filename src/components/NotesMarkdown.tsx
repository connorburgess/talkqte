import { Fragment, type ReactNode } from 'react';

/** Transcript times written into kept meeting notes, e.g.
 * "(transcript 0:01, 0:09)" or "(your notes line 2; transcript 1:05)". */
const TRANSCRIPT_CITATION = /transcript ((?:\d+:\d{2})(?:, \d+:\d{2})*)/g;

function withCitations(
  text: string,
  canCite: (time: string) => boolean,
  onCite: ((time: string) => void) | undefined,
): ReactNode {
  if (!onCite) return text;
  const out: ReactNode[] = [];
  let last = 0;
  for (const match of text.matchAll(TRANSCRIPT_CITATION)) {
    const start = match.index ?? 0;
    out.push(text.slice(last, start), 'transcript ');
    match[1].split(', ').forEach((time, index) => {
      if (index > 0) out.push(', ');
      out.push(
        canCite(time) ? (
          <button
            key={`${start}-${time}-${index}`}
            type="button"
            className="notes-cite"
            aria-label={`Transcript ${time}`}
            onClick={() => onCite(time)}
          >
            {time}
          </button>
        ) : (
          time
        ),
      );
    });
    last = start + match[0].length;
  }
  out.push(text.slice(last));
  return out.map((part, index) => <Fragment key={index}>{part}</Fragment>);
}

/** Reads kept meeting notes as the app writes them (headings, a bullet list
 * per section, paragraphs) without changing the stored Markdown. Anything
 * else stays as plain text, so a person's own edit is never lost or
 * reinterpreted. Transcript times become buttons only when the saved
 * transcript has a line at that time. */
export function NotesMarkdown({
  markdown,
  className = '',
  canCite = () => false,
  onCite,
  sectionTitle,
}: {
  markdown: string;
  /** The heading of the section showing these notes; a first heading
   * that repeats it is not shown twice. */
  sectionTitle?: string;
  className?: string;
  canCite?: (time: string) => boolean;
  onCite?: (time: string) => void;
}) {
  const blocks: ReactNode[] = [];
  let list: string[] = [];
  const flush = () => {
    if (!list.length) return;
    const items = list;
    list = [];
    blocks.push(
      <ul key={`ul-${blocks.length}`}>
        {items.map((item, index) => (
          <li key={index}>{withCitations(item, canCite, onCite)}</li>
        ))}
      </ul>,
    );
  };
  for (const raw of markdown.split('\n')) {
    const line = raw.trimEnd();
    const bullet = /^\s*[-*] (.*)$/.exec(line);
    if (bullet) {
      list.push(bullet[1]);
      continue;
    }
    flush();
    if (!line.trim()) continue;
    const heading = /^(#{1,6}) (.*)$/.exec(line);
    if (heading) {
      const text = heading[2];
      if (
        blocks.length === 0 &&
        sectionTitle &&
        text.trim().toLowerCase() === sectionTitle.toLowerCase()
      )
        continue;
      blocks.push(
        heading[1].length <= 2 ? (
          <h3 key={`h-${blocks.length}`}>{text}</h3>
        ) : (
          <h4 key={`h-${blocks.length}`}>{text}</h4>
        ),
      );
      continue;
    }
    blocks.push(
      <p key={`p-${blocks.length}`}>{withCitations(line, canCite, onCite)}</p>,
    );
  }
  flush();
  return (
    <div
      className={`notes-markdown ${className}`.trim()}
      data-markdown={markdown}
    >
      {blocks}
    </div>
  );
}
