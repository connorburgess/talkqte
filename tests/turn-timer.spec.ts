import { expect, test, type Page } from '@playwright/test';
import { standIn, startLive } from './fixtures/stand-in';

// Drive the fictional meeting clock directly. No wall-clock sleeps.
async function advance(page: Page, elapsedMs: number) {
  await page.evaluate(
    (ms) => window.liveTest.publish({ elapsedMs: ms }),
    elapsedMs,
  );
}

for (const width of [320, 390, 1440]) {
  test(
    'A chair can time consecutive turns without changing the meeting at ' +
      width,
    async ({ page, browserName }) => {
      await page.setViewportSize({ width, height: 844 });
      await standIn(page, '/?live');
      const session = page.getByRole('region', {
        name: 'Session',
        exact: true,
      });
      const clock = session.locator('.session-clock');
      const timer = session.getByRole('timer', { name: 'Elapsed turn time' });
      const start = session.getByRole('button', {
        name: 'Start turn',
        exact: true,
      });
      const restart = session.getByRole('button', { name: 'Restart turn' });
      const dismiss = session.getByRole('button', {
        name: 'Dismiss turn timer',
      });
      const stop = page
        .getByRole('button', { name: 'Stop live session', exact: true })
        .first();
      await expect(start).toHaveCount(0);
      await startLive(page);
      await advance(page, 740_000);
      await expect(clock).toHaveText('12:20');
      await expect(timer).toHaveCount(0);
      await start.press('Enter');
      await expect(timer).toHaveText('Turn 0:00');
      await expect(restart).toBeFocused();
      await advance(page, 830_000);
      await expect(clock).toHaveText('13:50');
      await expect(timer).toHaveText('Turn 1:30');

      const pause = session.getByRole('button', {
        name: 'Pause cues',
        exact: true,
      });
      for (const item of [clock, timer, restart, dismiss, pause, stop]) {
        await expect(item).toBeVisible();
        expect(
          await item.evaluate((el) => {
            const rect = el.getBoundingClientRect();
            return (
              rect.left >= 0 &&
              rect.right <= innerWidth &&
              el.scrollWidth <= el.clientWidth
            );
          }),
        ).toBe(true);
      }
      await stop.click({ trial: true });
      await restart.press('Space');
      await expect(timer).toHaveText('Turn 0:00');
      await expect(clock).toHaveText('13:50');
      await pause.press('Enter');
      await expect(
        session.getByRole('button', { name: 'Resume cues' }),
      ).toBeVisible();
      await advance(page, 835_000);
      await expect(timer).toHaveText('Turn 0:05');
      await restart.focus();
      await page.keyboard.press(
        browserName === 'webkit' && process.platform === 'darwin'
          ? 'Alt+Tab'
          : 'Tab',
      );
      await expect(dismiss).toBeFocused();
      await page.keyboard.press('Enter');
      await expect(start).toBeFocused();
      await expect(timer).toHaveCount(0);
      await expect(clock).toHaveText('13:55');
      expect(
        await page.evaluate(() => window.liveTest.session().cuesPaused),
      ).toBe(true);
      await start.press('Enter');
      await advance(page, 836_000);
      await expect(timer).toHaveText('Turn 0:01');

      await page.evaluate(() => window.captureTest.holdDrain());
      await stop.click();
      await expect(timer).toHaveText('Turn 0:01');
      await page
        .getByRole('button', { name: /^End (and save|meeting)$/ })
        .click();
      await expect(timer).toHaveCount(0);
      await expect(start).toHaveCount(0);
      await page.evaluate(() => window.captureTest.finishStop());
      await expect(clock).toHaveCount(0);
      await startLive(page);
      await expect(clock).toHaveText('0:00');
      await expect(start).toBeVisible();
      await expect(timer).toHaveCount(0);
    },
  );
}

test('Simulated sessions do not offer a turn timer', async ({ page }) => {
  await standIn(page);
  await page.evaluate(() => window.liveTest.simulate());
  await expect(page.locator('.session-clock')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Start turn' })).toHaveCount(0);
});
