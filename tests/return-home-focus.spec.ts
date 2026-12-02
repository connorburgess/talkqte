import { expect, test } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

// Fictional in-memory meeting only. Cancelling Home must preserve both the
// working copy and a usable keyboard position at the control that opened it.
for (const width of [1320, 390]) {
  for (const entry of ['sidebar', 'breadcrumb', 'brand'] as const) {
    test(`${width}px: ${entry} Home cancellation returns keyboard focus`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 880 });
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await standIn(page, '/?live-from-keys');
      await page.evaluate(async () => {
        window.historyTest.setAfterSessionKeep('ask');
        await window.liveTest.publish({
          live: true,
          status: 'running',
          transcript: [],
          cue: null,
        });
        await window.liveTest.publish({
          status: 'ended',
          elapsedMs: 180_000,
          notes: 'Fictional greenhouse rota: confirm the Friday volunteer.',
          transcript: [
            {
              id: 't1-0-0',
              atMs: 4_000,
              speaker: 'You',
              text: 'Fictional: the Friday slot is still open.',
            },
          ],
          cue: null,
        });
      });
      await expect(page.locator('.session-badge')).toHaveText('In memory');
      const opener =
        entry === 'brand'
          ? page.getByRole('link', { name: 'TalkQTE', exact: true })
          : entry === 'breadcrumb'
            ? page
                .locator('.breadcrumb')
                .getByRole('button', { name: 'Notebook', exact: true })
            : page
                .getByRole('navigation', { name: 'Main navigation' })
                .getByRole('button', { name: 'Notebook', exact: true });
      const confirmation = page.getByRole('group', {
        name: 'Return to Notebook home?',
      });
      for (const cancel of ['Stay', 'Escape']) {
        await opener.focus();
        await page.keyboard.press('Enter');
        await expect(
          confirmation.getByRole('button', { name: 'Stay', exact: true }),
        ).toBeFocused();
        if (cancel === 'Stay') await page.keyboard.press('Enter');
        else await page.keyboard.press('Escape');
        await expect(confirmation).toHaveCount(0);
        await expect(
          page.getByRole('textbox', { name: 'Meeting notes', exact: true }),
        ).toHaveValue(
          'Fictional greenhouse rota: confirm the Friday volunteer.',
        );
        expect(
          await page.evaluate(() => window.historyTest.meetings()),
        ).toEqual([]);
        expect(
          await page.evaluate(
            () => document.documentElement.scrollWidth > innerWidth,
          ),
        ).toBe(false);
        if (
          process.env.FOCUS_QA_DIR &&
          entry === 'breadcrumb' &&
          cancel === 'Stay'
        ) {
          await page.screenshot({
            path: `${process.env.FOCUS_QA_DIR}/${width}.png`,
            fullPage: true,
          });
        }
        await expect(opener).toBeFocused();
        // A second Enter must reopen Home immediately, without tabbing from
        // the document start or accidentally triggering another control.
        await page.keyboard.press('Enter');
        await expect(confirmation).toBeVisible();
        await page.keyboard.press('Escape');
      }
    });
  }
}
