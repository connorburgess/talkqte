import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
} from 'react';
import * as bridge from './bridge';
import type { CueSnapshot } from './types';

/** How long after the button is up the native side may take to answer. */
const PUT_DOWN_LATE_MS = 400;

/** Parts of the companion that answer a press themselves. */
const CONTROLS = [
  'a[href]',
  'button',
  'input',
  'select',
  'textarea',
  'label',
  'summary',
  '[contenteditable]:not([contenteditable="false"])',
  '[role="separator"]',
  // The peeks' scrolling areas, whether or not they overflow now.
  '[tabindex]:not([tabindex="-1"])',
].join(',');

/** A control that a press may also drag the companion by: Hold's target,
 * and on a touch screen the bar's status area, which shows its words on a tap. */
const TRAVELS = '[data-drags]';
/** The cue card and the cards that ask something ("Call ended", a call or
 * calendar offer, the end of a session). A tap on a card's words is not a
 * drag either: the card would be held for a moment, and a press on Dismiss
 * or Stop & save right after it would be lost. The bar and the peeks'
 * headings are picked up at once, so that a card arriving under a still
 * press on them waits for the drop. */
const CARD = '.cue-card, .call-prompt, .end-prompt';
/** How far the pointer travels before a press on either is a drag. */
const TRAVEL_PX = 4;

function afterTravel(from: MouseEvent, begin: () => void) {
  const moved = (event: MouseEvent) => {
    if (!(event.buttons & 1)) return end();
    if (
      Math.hypot(event.clientX - from.clientX, event.clientY - from.clientY) <
      TRAVEL_PX
    )
      return;
    end();
    begin();
  };
  const end = () => {
    window.removeEventListener('mousemove', moved);
    window.removeEventListener('mouseup', end);
  };
  window.addEventListener('mousemove', moved);
  window.addEventListener('mouseup', end);
}

function scrolls(element: Element) {
  if (element.scrollHeight <= element.clientHeight + 1) return false;
  const { overflowY } = getComputedStyle(element);
  return overflowY === 'auto' || overflowY === 'scroll';
}

/** Whether a press on `target` picks the companion up: anywhere inside
 * `shell`, words included, that is not a control and does not scroll. */
export function picksUp(target: EventTarget | null, shell: Element): boolean {
  let element =
    target instanceof Element
      ? target
      : target instanceof Node
        ? target.parentElement
        : null;
  for (; element; element = element.parentElement) {
    if (element.matches(CONTROLS) || scrolls(element)) return false;
    if (element === shell) return true;
  }
  return false;
}

/** Moves the companion's window with the pointer. The system does the
 * moving; the page says where a drag may begin and shows that it is held. */
export function useCompanionDrag() {
  const [held, setHeld] = useState(false);
  const putDown = useCallback(() => setHeld(false), []);
  useEffect(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    bridge
      .watchPutDown(putDown)
      .then((unlisten) => {
        if (disposed) unlisten();
        else stop = unlisten;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      stop?.();
    };
  }, [putDown]);
  // The native side says when the companion is put down, once its window is
  // free to change. The system usually keeps the mouse-up to itself during a
  // drag; a pointer seen here with its button up only ends it if that word
  // never comes, so the card is never left waiting.
  useEffect(() => {
    if (!held) return;
    let late: number | undefined;
    const released = () => {
      late ??= window.setTimeout(putDown, PUT_DOWN_LATE_MS);
    };
    const moved = (event: MouseEvent) => {
      if (!(event.buttons & 1)) released();
    };
    window.addEventListener('mouseup', released);
    window.addEventListener('mousemove', moved);
    return () => {
      window.clearTimeout(late);
      window.removeEventListener('mouseup', released);
      window.removeEventListener('mousemove', moved);
    };
  }, [held, putDown]);
  const pickUp = () => {
    setHeld(true);
    bridge
      .dragCompanion()
      .then((began) => {
        if (!began) putDown();
      })
      .catch(putDown);
  };
  const onMouseDown = (event: ReactMouseEvent<HTMLElement>) => {
    if (event.button !== 0 || event.ctrlKey) return;
    // Hold's target reaches over the lower half of the cue's words, so a
    // press there is a hold if it stays and a drag if it travels.
    if (event.target instanceof Element && event.target.closest(TRAVELS)) {
      afterTravel(event.nativeEvent, pickUp);
      return;
    }
    if (!picksUp(event.target, event.currentTarget)) return;
    // No text selection starts, and Tauri's own handler for the bar's
    // `data-tauri-drag-region` does not start a second drag.
    event.preventDefault();
    event.stopPropagation();
    if (event.target instanceof Element && event.target.closest(CARD))
      afterTravel(event.nativeEvent, pickUp);
    else pickUp();
  };
  // The window follows the pointer, so the button comes up over whatever was
  // pressed. That is the end of a drag, not a press on it.
  const onClickCapture = (event: ReactMouseEvent<HTMLElement>) => {
    if (!held || !event.detail) return false;
    event.preventDefault();
    event.stopPropagation();
    return true;
  };
  return { held, onMouseDown, onClickCapture };
}

/** The snapshot to show while the companion is held. Its window keeps its
 * size until it is put down, so the card in it does too: a cue, prompt or
 * peek that arrives or goes meanwhile shows its change on the drop. The bar
 * stays current throughout. */
export function useSteadyCard(
  state: CueSnapshot | null,
  held: boolean,
): CueSnapshot | null {
  const before = useRef(state);
  useEffect(() => {
    if (!held) before.current = state;
  }, [state, held]);
  const was = before.current;
  if (!held || !state || !was) return state;
  const next = { ...state };
  if (state.cue?.id !== was.cue?.id) next.cue = was.cue;
  if (state.callEndPrompt?.id !== was.callEndPrompt?.id)
    next.callEndPrompt = was.callEndPrompt;
  if (state.notesPeekOpen !== was.notesPeekOpen) {
    next.notesPeekOpen = was.notesPeekOpen;
    next.preparedNotes = was.preparedNotes;
  }
  if (state.transcriptPeekOpen !== was.transcriptPeekOpen) {
    next.transcriptPeekOpen = was.transcriptPeekOpen;
    next.transcriptPeek = was.transcriptPeek;
  }
  if (state.listPeekOpen !== was.listPeekOpen) {
    next.listPeekOpen = was.listPeekOpen;
    next.listPeek = was.listPeek;
  }
  if (state.listPeekTall !== was.listPeekTall)
    next.listPeekTall = was.listPeekTall;
  return next;
}
