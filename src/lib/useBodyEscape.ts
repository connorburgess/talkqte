import { useEffect, useRef } from 'react';

/** macOS WebKit, which the installed app runs in, does not focus a button,
 * checkbox or radio button on a mouse click. After such a click focus is on
 * the body, so an Escape handler on a container never sees the key. While
 * `active`, this takes Escape on the document when focus is on the body and
 * nothing else has handled it. `onEscape` returns whether it acted; Escape
 * pressed inside a control still goes to the container's own handler. */
export function useBodyEscape(active: boolean, onEscape: () => boolean) {
  const latest = useRef(onEscape);
  latest.current = onEscape;
  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return;
      if (event.target !== document.body) return;
      if (latest.current()) event.preventDefault();
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [active]);
}
