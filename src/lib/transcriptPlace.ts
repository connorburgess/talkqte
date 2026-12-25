/** A line and how far down its scroller it was, to find the same place in
 * another view of the same transcript. Without a scroller, the window. */
export interface TranscriptPlace {
  element: string;
  top: number;
}

/** The live transcript scrolls in its own box, a saved one with the page. */
export const scrollerOf = (element: HTMLElement | null) =>
  element?.closest<HTMLElement>('.transcript-scroll') ?? null;

const topOf = (scroller: HTMLElement | null) =>
  scroller?.getBoundingClientRect().top ?? 0;

/** Room for the bar that stays at the top while the lines scroll. */
const BAR_PX = 96;

/** The first of these lines, in page order, in view below the bar. */
export function readPlace(
  lines: ArrayLike<Element>,
  scroller: HTMLElement | null,
): TranscriptPlace | undefined {
  const top = topOf(scroller);
  // Halving keeps this cheap on every scroll of a long call.
  let from = 0;
  let to = lines.length;
  while (from < to) {
    const middle = (from + to) >> 1;
    if (lines[middle].getBoundingClientRect().bottom > top + BAR_PX)
      to = middle;
    else from = middle + 1;
  }
  const line = lines[from];
  return (
    line && { element: line.id, top: line.getBoundingClientRect().top - top }
  );
}

export function restorePlace(
  place: TranscriptPlace | undefined,
  scroller: HTMLElement | null,
) {
  const line = place && document.getElementById(place.element);
  if (!line) return;
  const by = line.getBoundingClientRect().top - topOf(scroller) - place.top;
  if (scroller) scroller.scrollTop += by;
  else window.scrollBy(0, by);
}

/** Focuses the line without moving the page, unless it is out of view. */
export function focusLine(line: HTMLElement, scroller: HTMLElement | null) {
  line.focus({ preventScroll: true });
  const bounds = line.getBoundingClientRect();
  const view = scroller?.getBoundingClientRect();
  if (
    bounds.top < Math.max(0, view?.top ?? 0) ||
    bounds.bottom > Math.min(window.innerHeight, view?.bottom ?? Infinity)
  )
    line.scrollIntoView({ block: 'center' });
}
