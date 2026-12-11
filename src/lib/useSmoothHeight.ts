import { useLayoutEffect, useRef, type RefObject } from 'react';

const DURATION_MS = 220;
const EASE_OUT = 'cubic-bezier(0.22, 1, 0.36, 1)';

/**
 * Eases a container from its previous height to its new one when `key`
 * changes, so adding or removing a row slides what follows instead of making
 * it jump. Other size changes (a narrower window, wrapping text) follow at once.
 * With Reduce Motion on, every change is immediate.
 */
export function useSmoothHeight(
  ref: RefObject<HTMLElement | null>,
  key: string,
) {
  const last = useRef<number | null>(null);
  const animation = useRef<Animation | null>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    // Track the resting height between keyed changes, but not the frames of
    // our own animation.
    const observer = new ResizeObserver(() => {
      if (!animation.current) last.current = el.offsetHeight;
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref]);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const from = animation.current
      ? el.getBoundingClientRect().height
      : last.current;
    animation.current?.cancel();
    animation.current = null;
    el.style.overflow = '';
    const to = el.offsetHeight;
    last.current = to;
    if (
      from === null ||
      Math.abs(from - to) < 1 ||
      typeof el.animate !== 'function' ||
      window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
    )
      return;
    el.style.overflow = 'clip';
    const running = el.animate(
      [{ height: `${from}px` }, { height: `${to}px` }],
      { duration: DURATION_MS, easing: EASE_OUT },
    );
    animation.current = running;
    const settle = () => {
      if (animation.current !== running) return;
      animation.current = null;
      el.style.overflow = '';
      last.current = el.offsetHeight;
    };
    running.onfinish = settle;
    running.oncancel = settle;
    // A key change should only ever animate once, from where it is now.
  }, [key]);
}
