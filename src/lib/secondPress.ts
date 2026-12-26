/** How long a press is taken for the one before it. */
export const SETTLE_MS = 500;
const SAME_SPOT_PX = 24;

let spot: [number, number] | null = null;
let until = 0;

function drop(event: MouseEvent) {
  // What the browser counts as one double click is dropped however late the
  // page handles it. The clock is for presses it counts apart.
  if (event.detail < 2 && performance.now() >= until) {
    window.removeEventListener('mousedown', drop, true);
    window.removeEventListener('click', drop, true);
    return;
  }
  // A key press reports no click count, and a press elsewhere is meant.
  if (
    !spot ||
    (event.type === 'click' && !event.detail) ||
    Math.hypot(spot[0] - event.clientX, spot[1] - event.clientY) > SAME_SPOT_PX
  )
    return;
  event.preventDefault();
  event.stopPropagation();
}

/** Call with a press that puts something else under the pointer, so that the
 * second click of a double click does nothing there. */
export function dropSecondPress(event: Event) {
  spot =
    event instanceof MouseEvent && event.detail
      ? [event.clientX, event.clientY]
      : null;
  settle();
}

/** Call when the page changes only later, from the same press. */
export function settle() {
  if (!spot) return;
  until = performance.now() + SETTLE_MS;
  window.addEventListener('mousedown', drop, true);
  window.addEventListener('click', drop, true);
}

/** For a key held on a control: it repeats, and the repeats would press the
 * control again, or whatever took its focus. Other keys still scroll or move
 * the focus while held. */
export function dropHeldPress(event: {
  key: string;
  repeat: boolean;
  preventDefault: () => void;
}) {
  if (event.repeat && (event.key === 'Enter' || event.key === ' '))
    event.preventDefault();
}

/** The same for everything inside one part of the page, on its `onKeyDown`:
 * a held Enter would also send a form from a field that has just taken the
 * focus. In a field a held Space still types, and so does Enter where it
 * starts a new line. */
export function dropHeldPresses(event: {
  key: string;
  repeat: boolean;
  target: EventTarget;
  preventDefault: () => void;
}) {
  const on = event.target as Element;
  if (event.key === ' ' ? on.closest('button') : !on.closest('textarea'))
    dropHeldPress(event);
}
