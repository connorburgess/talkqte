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

/** Two clicks a double click apart, wherever the first one leaves the page. */
export async function doubleClickInPlace(page: Page, button: Locator) {
  await button.scrollIntoViewIfNeeded();
  const box = (await button.boundingBox())!;
  const at = [box.x + box.width / 2, box.y + box.height / 2] as const;
  await page.mouse.click(...at);
  await page.waitForTimeout(150);
  await page.mouse.click(...at, { clickCount: 2 });
}

/** One double click as a mouse makes it: the browser counts the second click
 * as 2, with no third one between. */
export async function realDoubleClick(page: Page, button: Locator) {
  await button.scrollIntoViewIfNeeded();
  const box = (await button.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  for (const clickCount of [1, 2]) {
    await page.mouse.down({ clickCount });
    await page.mouse.up({ clickCount });
    await page.waitForTimeout(150);
  }
}
