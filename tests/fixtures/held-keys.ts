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
