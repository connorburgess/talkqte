import { expect, type Locator, type Page } from '@playwright/test';

/** Holding an arrow key on each button still does what the browser does with
 * it, such as scrolling: the page does not stop the repeats. */
export async function heldArrowIsLeftAlone(page: Page, buttons: Locator[]) {
  await page.evaluate(() => {
    delete document.body.dataset.stopped;
    window.addEventListener('keydown', (event) => {
      if (event.repeat && event.defaultPrevented)
        document.body.dataset.stopped = event.key;
    });
  });
  for (const button of buttons) {
    await button.focus();
    await page.keyboard.down('ArrowDown');
    await page.keyboard.down('ArrowDown');
    await page.keyboard.up('ArrowDown');
    await expect(button).toBeFocused();
  }
  await expect(page.locator('body')).not.toHaveAttribute('data-stopped');
}

/** Holds a key on what has focus, for longer than a second press is ignored:
 * after that only the repeat itself can be why nothing more happens. */
export async function holdKey(page: Page, key = 'Enter') {
  await page.keyboard.down(key);
  await page.waitForTimeout(650);
  // A second down without an up is the key repeating.
  for (let count = 0; count < 5; count++) {
    await page.keyboard.down(key);
    await page.waitForTimeout(60);
  }
  await page.keyboard.up(key);
}

/** One double click as a mouse makes it, wherever the first click leaves the
 * page: the browser counts the second click as 2. `mouse.click` with a
 * `clickCount` of 2 would send another first click before it, and on a slow
 * machine that one is late enough to be a press of its own. */
export async function doubleClickInPlace(page: Page, button: Locator) {
  await button.scrollIntoViewIfNeeded();
  const box = (await button.boundingBox())!;
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await page.waitForTimeout(150);
  await page.mouse.down({ clickCount: 2 });
  await page.mouse.up({ clickCount: 2 });
}
