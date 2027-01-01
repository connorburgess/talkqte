// The Notebook just before and just after a call: what comes first, where the
// keyboard goes and what the page says. Fictional stand-in only: no
// microphone, provider or network.
import { expect, test, type Page } from '@playwright/test';
import { doubleClickInPlace } from './fixtures/held-keys';
import type {} from './fixtures/native-meeting-history';
import { standIn, startLive } from './fixtures/stand-in';

const line = { atMs: 4_000, text: 'Fictional: the gate needs a new latch.' };
const button = (page: Page, name: string) =>
  page.getByRole('button', { name, exact: true });
const offer = (page: Page) =>
  page.getByRole('region', { name: 'Keep this meeting?' });
const black = (page: Page) => page.locator('.primary-button:visible');
const count = (page: Page, command: string) =>
  page.evaluate(
    (name) =>
      window.microphoneTest.calls.filter((call) => call === name).length,
    command,
  );
/** Longer than a second press is taken for the first. */
const settled = (page: Page) => page.waitForTimeout(650);

/** A fictional session with one line, running. */
async function running(page: Page, mode: 'auto' | 'ask' | 'off' = 'auto') {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await standIn(page, '/?live');
  await page.evaluate(
    (mode) => window.historyTest.setAfterSessionKeep(mode),
    mode,
  );
  await startLive(page);
  await page.evaluate(
    (said) =>
      window.liveTest.publish({
        transcript: [{ id: 't1', speaker: 'You', ...said }],
      }),
    line,
  );
}
/** Ended with the keyboard, by the notebook's own question. */
async function endAndSave(page: Page) {
  await button(page, 'Stop live session').click();
  await button(page, 'End and save').focus();
  await page.keyboard.press('Enter');
}
/** Ended by the app itself, so the after-session setting decides. */
const endsByItself = (page: Page) =>
  page.evaluate(() => window.liveTest.publish({ status: 'ended' }));

test.describe('the call that just ended comes first', () => {
  for (const width of [390, 1320])
    test(`a saved call is opened by the one main button, which has the keyboard, at ${width}px`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 880 });
      await running(page);
      await endAndSave(page);
      const open = button(page, 'Open in Meetings');
      await expect(open).toBeFocused();
      await expect(open).toHaveAccessibleDescription(/^Saved “Meeting, .*”$/);
      await expect(button(page, 'Generate notes')).toBeEnabled();
      await expect(black(page)).toHaveText(['Open in Meetings']);
      await expect(button(page, 'Start live session')).toBeInViewport();
      await settled(page);
      await page.keyboard.press('Enter');
      await expect(
        page.getByText('Fictional: the gate needs a new latch.').first(),
      ).toBeVisible();
      await expect(
        page.getByRole('button', { name: 'Meetings', exact: true }),
      ).toHaveAttribute('aria-current', 'page');
      expect(await count(page, 'start_live_session')).toBe(0);
    });

  test('Start is still one press away after a call', async ({ page }) => {
    await running(page);
    await endAndSave(page);
    await expect(button(page, 'Open in Meetings')).toBeFocused();
    await button(page, 'Start live session').click();
    await expect.poll(() => count(page, 'start_live_session')).toBe(1);
  });

  test('before a call Start is the main button', async ({ page }) => {
    await standIn(page, '/?live');
    await expect(black(page)).toHaveText(['Start live session']);
  });

  test('while the choice is open, the button that saves is the main one, and then the saved meeting is', async ({
    page,
  }) => {
    await running(page, 'ask');
    await endsByItself(page);
    await expect(black(page)).toHaveText(['Keep meeting']);
    await button(page, 'Keep meeting').focus();
    await page.keyboard.press('Enter');
    await expect(button(page, 'Open in Meetings')).toBeFocused();
    await expect(black(page)).toHaveText(['Open in Meetings']);
  });

  test('a save that fails leaves the keyboard on the button that saves', async ({
    page,
  }) => {
    await running(page);
    await page.evaluate(() => {
      window.historyTest.setUnsaved({ copyWaits: true });
      window.historyTest.failNext('The meeting could not be saved.');
    });
    await endAndSave(page);
    await expect(button(page, 'Keep meeting')).toBeFocused();
    await expect(black(page)).toHaveText(['Keep meeting']);
  });

  test('a meeting that is only in memory has its export as the main button', async ({
    page,
  }) => {
    await running(page, 'off');
    await endsByItself(page);
    await expect(black(page)).toHaveText(['Export Markdown…']);
    await expect(button(page, 'Start live session')).toHaveClass(
      /secondary-button/,
    );
  });

  test('a double click on Keep meeting does not press what moves under it', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 880 });
    await running(page, 'ask');
    await endsByItself(page);
    await expect(button(page, 'Generate notes')).toBeEnabled();
    // Whatever the layout brings under the pointer, the press is not its own.
    await page.evaluate(() => {
      document.body.dataset.presses = '';
      document.addEventListener('click', (event) => {
        const on = (event.target as Element).closest('button');
        document.body.dataset.presses += `${on?.textContent ?? 'page'};`;
      });
    });
    await doubleClickInPlace(page, button(page, 'Keep meeting'));
    await expect(button(page, 'Open in Meetings')).toBeVisible();
    await expect(page.locator('body')).toHaveAttribute(
      'data-presses',
      'Keep meeting;',
    );
  });
});
