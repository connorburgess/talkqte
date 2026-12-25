import { useLayoutEffect, type RefObject } from 'react';

/** Where someone was reading when they left the notebook during a call. */
export interface ReadingPosition {
  session: string;
  tab: string;
  /** Page scroll. */
  page: number;
  /** Scroll of the open tab's own box, when it has one. */
  panel: number;
  /** The first transcript line in view, with its distance from the top. */
  line?: { id: string; offset: number };
  atEnd: boolean;
}

const box = (tab: string) =>
  tab === 'transcript'
    ? document.getElementById('transcript-panel')
    : tab === 'notes'
      ? document.querySelector<HTMLElement>('#notes-panel .note-editor')
      : null;

function firstLine(panel: HTMLElement): ReadingPosition['line'] {
  const top = panel.getBoundingClientRect().top;
  for (const line of panel.querySelectorAll('[id^="transcript-line-"]')) {
    const bounds = line.getBoundingClientRect();
    if (bounds.bottom > top) return { id: line.id, offset: bounds.top - top };
  }
}

/** Remembers the reading position as the notebook leaves the page and puts it
 * back when it returns, for the same live session only. Renders nothing. */
export function LiveReadingPosition({
  session,
  tab,
  saved,
  onRestored,
}: {
  /** The live session, or undefined when none runs. */
  session: string | undefined;
  tab: string;
  saved: RefObject<ReadingPosition | null>;
  onRestored: (panel: HTMLElement | null) => void;
}) {
  useLayoutEffect(() => {
    const position = saved.current;
    if (!position || position.session !== session) return;
    if (position.tab === tab) {
      const panel = box(tab);
      if (panel) {
        panel.scrollTop = position.atEnd ? panel.scrollHeight : position.panel;
        const line =
          !position.atEnd &&
          position.line &&
          document.getElementById(position.line.id);
        // Lines can be added or regrouped above it while it was away.
        if (line)
          panel.scrollTop +=
            line.getBoundingClientRect().top -
            panel.getBoundingClientRect().top -
            position.line!.offset;
      }
      onRestored(panel);
    }
    window.scrollTo(0, position.page);
    // Only when the notebook appears.
  }, []);

  // The cleanup of a component leaving with the notebook runs while the
  // notebook's elements are still in the page.
  useLayoutEffect(
    () => () => {
      if (!session) {
        saved.current = null;
        return;
      }
      const panel = box(tab);
      saved.current = {
        session,
        tab,
        page: window.scrollY,
        panel: panel?.scrollTop ?? 0,
        line: panel && tab === 'transcript' ? firstLine(panel) : undefined,
        atEnd:
          !!panel &&
          tab === 'transcript' &&
          panel.scrollHeight - panel.scrollTop - panel.clientHeight <= 48,
      };
    },
    [session, tab, saved],
  );
  return null;
}
