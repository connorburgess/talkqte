// Touch first: nothing in the live session or the companion may need a
// keyboard key or a resting pointer. These run on a touch screen (a coarse
// pointer that cannot hover) and, beside each, with a mouse, where nothing
// may change. Fictional stand-in only; a real phone or tablet is not checked
// here.
import { expect, test, type Page } from '@playwright/test';
import { firstCue, firstLine, standIn, startLive } from './fixtures/stand-in';

const card = (page: Page) =>
  page.getByRole('region', { name: 'Suggested question' });
const say = (page: Page) =>
  page.evaluate(([line, asked]) => window.liveTest.say(line, asked), [
    firstLine,
    firstCue,
  ] as const);

async function companion(page: Page, height = 232) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height });
  await standIn(page, '/?window=cue&live');
  await startLive(page);
}

async function notebook(page: Page, width = 390) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width, height: 844 });
  await standIn(page, '/');
  await startLive(page);
}

/** The pointer rests away from the card, on nothing. */
const pointerAway = (page: Page) => page.mouse.move(1, 1);

for (const pointer of ['touch', 'mouse'] as const)
  test.describe(`with a ${pointer}`, () => {
    test.use({ hasTouch: pointer === 'touch' });
    const touch = pointer === 'touch';

    test.beforeEach(async ({ page }) => {
      expect(
        await page.evaluate(
          () =>
            matchMedia('(pointer: coarse)').matches &&
            matchMedia('(hover: none)').matches,
        ),
        'the screen this test means',
      ).toBe(touch);
    });

    for (const where of ['companion', 'notebook'] as const)
      test(`the word Hold is ${
        touch
          ? 'on the cue card without a pointer on it'
          : 'shown under the pointer only'
      }, in the ${where}`, async ({ page }) => {
        await (where === 'companion' ? companion(page) : notebook(page));
        await say(page);
        const hold = card(page).getByRole('button', {
          name: 'Hold',
          exact: true,
        });
        const word = hold.locator('.cue-hold');
        await expect(word).toHaveText('Hold');
        await pointerAway(page);
        await expect(word).toHaveCSS('opacity', touch ? '1' : '0');
        if (touch) {
          // It is the control's name, and a tap on it holds the cue.
          await word.tap();
        } else {
          // The top of the words: Hold's target reaches over their lower half.
          await card(page)
            .getByRole('heading')
            .hover({ position: { x: 6, y: 4 } });
          await expect(word).toHaveCSS('opacity', '1');
          await hold.click();
        }
        await expect(
          card(page).getByRole('button', { name: 'Held', exact: true }),
        ).toBeVisible();
        await pointerAway(page);
        await expect(card(page).locator('.cue-hold')).toHaveCSS('opacity', '1');
      });
  });
