import { useCallback, useEffect, useRef } from 'react';
import { focusIsKept } from './keepFocus';

/** A button that is disabled while its change is on the way loses the
 * keyboard focus to the page. Call the returned function as the change
 * starts; once `busy` is over, focus goes back to that button, unless it has
 * gone or the person has moved on. A page with `keepFocus` does this for its
 * own buttons. */
export function useFocusAfterBusy(busy: boolean) {
  const pressed = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    if (busy || !pressed.current) return;
    const control = pressed.current;
    pressed.current = null;
    if (
      control.isConnected &&
      document.hasFocus() &&
      document.activeElement === document.body
    )
      control.focus({ preventScroll: true });
  }, [busy]);
  return useCallback(() => {
    const { activeElement } = document;
    if (
      activeElement instanceof HTMLButtonElement &&
      !focusIsKept(activeElement)
    )
      pressed.current = activeElement;
  }, []);
}
