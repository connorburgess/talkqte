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
  highlightedLine = null,
}: {
  markdown: string;
  /** The heading of the section showing these notes; a first heading
   * that repeats it is not shown twice. */
  sectionTitle?: string;
  className?: string;
  canCite?: (time: string) => boolean;
  onCite?: (time: string) => void;
  /** Optional 1-based line number in `markdown` highlighted from a saved note citation. */
  highlightedLine?: number | null;
}) {
  const blocks: ReactNode[] = [];
  let list: { text: string; lineNumber: number }[] = [];
  const flush = () => {
    if (!list.length) return;
    const items = list;
    list = [];
    blocks.push(
      <ul key={`ul-${blocks.length}`}>
        {items.map((item) => (
          <li
            key={item.lineNumber}
            data-note-line={item.lineNumber}
            tabIndex={-1}
            className={
              highlightedLine === item.lineNumber
                ? 'is-cited-note-line'
                : undefined
            }
          >
            {withCitations(item.text, canCite, onCite)}
          </li>
        ))}
      </ul>,
    );
  };
  const lines = markdown.split('\n');
  for (let idx = 0; idx < lines.length; idx++) {
    const lineNumber = idx + 1;
    const line = lines[idx].trimEnd();
    const bullet =
      /^\s*[-*+] (.*)$/.exec(line) ?? /^\s*\d+[.)] (.*)$/.exec(line);
    if (bullet) {
      list.push({ text: bullet[1], lineNumber });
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
      const headingClass =
        highlightedLine === lineNumber ? 'is-cited-note-line' : undefined;
      blocks.push(
        heading[1].length <= 2 ? (
          <h3
            key={`h-${blocks.length}`}
            data-note-line={lineNumber}
            tabIndex={-1}
            className={headingClass}
          >
            {text}
          </h3>
        ) : (
          <h4
            key={`h-${blocks.length}`}
            data-note-line={lineNumber}
            tabIndex={-1}
            className={headingClass}
          >
            {text}
          </h4>
        ),
      );
      continue;
    }
    blocks.push(
      <p
        key={`p-${blocks.length}`}
        data-note-line={lineNumber}
        tabIndex={-1}
        className={
          highlightedLine === lineNumber ? 'is-cited-note-line' : undefined
        }
      >
        {withCitations(line, canCite, onCite)}
      </p>,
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
