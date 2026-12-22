import type { Page } from '@playwright/test';

/**
 * Resizes the window and returns how far the page is wider than it, in the
 * first frame shown at the new size and again two frames later.
 *
 * Reading straight after `setViewportSize` can land before the page has
 * handled the resize. A resize observer runs after layout, just before the
 * frame is shown, and one added now runs after the app's own.
 */
export async function overflowWhenResized(
  page: Page,
  size: { width: number; height: number },
) {
  const shown = await page.evaluateHandle((width) => {
    const overflow = () => document.documentElement.scrollWidth - innerWidth;
    const frame = () => new Promise(requestAnimationFrame);
    const first = new Promise<number>((resolve) => {
      const observer = new ResizeObserver(() => {
        if (innerWidth !== width) return;
        observer.disconnect();
        resolve(overflow());
      });
      observer.observe(document.querySelector('.app-shell')!);
    });
    return {
      overflow: first.then(async (firstFrame) => {
        await frame();
        await frame();
        return { firstFrame, settled: overflow() };
      }),
    };
  }, size.width);
  await page.setViewportSize(size);
  return shown.evaluate(({ overflow }) => overflow);
}
