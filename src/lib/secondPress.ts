/** How long a press is taken for the one before it. */
export const SETTLE_MS = 500;
const SAME_SPOT_PX = 24;

type Spot = {
  x: number;
  y: number;
  screenX: number;
  screenY: number;
  /** The window's height at that press. */
  height: number;
};
let spot: Spot | null = null;
let until = 0;
/** The press started a session or dictation. */
let started = false;

const spotOf = (event: MouseEvent): Spot => ({
  x: event.clientX,
  y: event.clientY,
  screenX: event.screenX,
  screenY: event.screenY,
  height: window.innerHeight,
});

/** Whether the pointer is where it was. The place in the window says so while
 * the window keeps its height. The companion's window grows and shrinks under
 * a still pointer, up or down but never sideways: then the place on the
 * screen has to be the same, and the place in the window may have moved by no
 * more than the window grew. Not every system says where on the screen a press
 * was: headless WebKit on Linux does not. 0, 0 means unknown, and what is not
 * known is not the same. */
function isSameSpot(was: Spot, now: Spot) {
  const [dx, dy] = [now.x - was.x, now.y - was.y];
  const grown = now.height - was.height;
  if (!grown) return Math.hypot(dx, dy) <= SAME_SPOT_PX;
  return (
    !!(now.screenX || now.screenY) &&
    Math.hypot(now.screenX - was.screenX, now.screenY - was.screenY) <=
      SAME_SPOT_PX &&
    Math.abs(dx) <= SAME_SPOT_PX &&
    dy >= Math.min(0, grown) - SAME_SPOT_PX &&
    dy <= Math.max(0, grown) + SAME_SPOT_PX
  );
}

function stopWaiting() {
  window.removeEventListener('mousedown', drop, true);
  window.removeEventListener('click', drop, true);
}

function drop(event: MouseEvent) {
  // What the browser counts as one double click is dropped however late the
  // page handles it. The clock is for presses it counts apart.
  // The spot is kept: `settle` may still come, after a slow save.
  if (!spot || (event.detail < 2 && performance.now() >= until))
    return stopWaiting();
  // A click without a count comes from a key, a label or the page itself. It
  // has no place, so it neither is the second press nor ends the wait for it.
  if (event.type === 'click' && !event.detail) return;
  // A press elsewhere is meant, and so is what follows it on the first spot.
  // Its own click comes after this, and can start a wait of its own.
  if (!isSameSpot(spot, spotOf(event))) {
    spot = null;
    return stopWaiting();
  }
  // Stopping is never held back, whatever was pressed before it. Only the
  // double click that started something does not also end it, where the button
  // for that takes the place of Start.
  const stops =
    event.target instanceof Element && event.target.closest('[data-stops]');
  if (
    stops &&
    !(started && event.detail > 1 && stops.matches('[data-stops="start"]'))
  )
    return;
  event.preventDefault();
  event.stopPropagation();
}

/** Call with a press that puts something else under the pointer, so that the
 * second click of a double click does nothing there. */
export function dropSecondPress(event: Event) {
  started =
    event.target instanceof Element && !!event.target.closest('[data-starts]');
  spot = event instanceof MouseEvent && event.detail ? spotOf(event) : null;
  settle();
}

/** The same for every button inside one part of the page, on its
 * `onClickCapture`. Not for one marked `data-steps`, made to be pressed again
 * and again. */
export function dropSecondPresses(event: {
  target: EventTarget;
  nativeEvent: Event;
}) {
  const button = (event.target as Element).closest('button');
  if (button && !button.matches('[data-steps]'))
    dropSecondPress(event.nativeEvent);
}

/** Call when the page changes only later, from the same press. */
export function settle() {
  if (!spot) return;
  until = performance.now() + SETTLE_MS;
  window.addEventListener('mousedown', drop, true);
  window.addEventListener('click', drop, true);
}

/** The same for the page a session leaves when it ends. The press that started
 * that session did not end it, so the next Start on the same spot is meant. */
export function settleAfterSession() {
  if (!started) settle();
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

/** Where the key now down was first pressed. */
let pressedOn: EventTarget | null = null;
window.addEventListener(
  'keydown',
  (event) => {
    if (!event.repeat) pressedOn = event.target;
  },
  true,
);

/** The same for everything inside one part of the page, on its `onKeyDown`:
 * a held Enter would also send a form from a field that has just taken the
 * focus. In a field a held Space still types, and so does Enter where it
 * starts a new line, unless the key went down on a button and the focus came
 * to the field under it. A button marked `data-steps` still repeats. */
export function dropHeldPresses(event: {
  key: string;
  repeat: boolean;
  target: EventTarget;
  preventDefault: () => void;
}) {
  const on = event.target as Element;
  if (on.closest('[data-steps]')) return;
  if (
    (pressedOn && pressedOn !== on) ||
    (event.key === ' ' ? on.closest('button') : !on.closest('textarea'))
  )
    dropHeldPress(event);
}

/** Moves the focus, after a key press, to a control the person did not
 * choose. The second press of a double press does nothing there. */
export function focusQuietly(
  element: HTMLElement | null | undefined,
  options?: FocusOptions,
) {
  if (!element) return;
  element.focus(options);
  const quietUntil = performance.now() + SETTLE_MS;
  const quiet = (event: KeyboardEvent) => {
    if (performance.now() >= quietUntil)
      element.removeEventListener('keydown', quiet);
    else if (
      event.key === 'Enter' ||
      (event.key === ' ' && element.matches('button, [role="switch"]'))
    )
      event.preventDefault();
  };
  element.addEventListener('keydown', quiet);
}
