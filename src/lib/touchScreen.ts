import { useSyncExternalStore } from 'react';

/** A touch screen: a coarse pointer, or one that cannot rest on anything.
 * Some phones say they hover; a coarse pointer counts either way. */
const TOUCH = '(hover: none), (pointer: coarse)';

const query = () =>
  typeof matchMedia === 'function' ? matchMedia(TOUCH) : null;

function watch(changed: () => void) {
  const media = query();
  media?.addEventListener('change', changed);
  return () => media?.removeEventListener('change', changed);
}

/** Whether the person is on a touch screen now. A computer that gains or
 * loses a mouse is followed. */
export function useTouchScreen(): boolean {
  return useSyncExternalStore(
    watch,
    () => query()?.matches ?? false,
    () => false,
  );
}
