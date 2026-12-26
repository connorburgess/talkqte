const pages = new WeakSet<Element>();

/** Whether the page this control is on gives its focus back by itself. */
export function focusIsKept(control: Element) {
  for (let at: Element | null = control; at; at = at.parentElement)
    if (pages.has(at)) return true;
  return false;
}

/** For a page of settings, as a `ref`. A control is disabled while its change
 * is being saved, and the browser then takes the keyboard focus away from it.
 * This gives the focus back once the control can take it, or to the heading
 * of its setting if the control has gone. Nothing happens if the person has
 * pressed or moved to something else in the meantime. */
export function keepFocus(root: HTMLElement | null) {
  if (!root) return;
  pages.add(root);
  let last: HTMLElement | null = null;
  let heading: HTMLElement | null = null;
  let frame = 0;

  const onFocus = ({ target }: FocusEvent) => {
    last = root.contains(target as Node) ? (target as HTMLElement) : null;
    heading =
      last?.closest('section')?.querySelector<HTMLElement>('h3, h4') ?? null;
  };
  // A press that does not take the focus still says where the person is.
  const onPress = () => {
    last = null;
  };
  const restore = () => {
    if (!last || document.activeElement !== document.body) return;
    if (last.isConnected) {
      if (!last.matches(':disabled')) last.focus({ preventScroll: true });
    } else if (heading?.isConnected) {
      if (!heading.hasAttribute('tabindex')) heading.tabIndex = -1;
      heading.focus({ preventScroll: true });
    }
  };
  // Two frames, so that a control with its own place for the focus goes first.
  const observer = new MutationObserver(() => {
    if (!last || document.activeElement !== document.body) return;
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(restore);
    });
  });

  document.addEventListener('focusin', onFocus);
  document.addEventListener('pointerdown', onPress, true);
  observer.observe(root, {
    subtree: true,
    childList: true,
    attributeFilter: ['disabled'],
  });
  return () => {
    cancelAnimationFrame(frame);
    observer.disconnect();
    document.removeEventListener('focusin', onFocus);
    document.removeEventListener('pointerdown', onPress, true);
  };
}
