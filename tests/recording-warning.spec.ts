import { expect, test } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

// Fictional snapshots only: no recording, filesystem failure or native callback.
const reason = "the recording timing could not be saved to this Mac's disk.";
for (const width of [1320, 390]) {
  for (const arrival of ['checkpoint', 'final-only', 'none'] as const) {
    test(`${width}px: ${arrival} recording warning follows the current session`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 880 });
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await page.clock.setFixedTime(new Date(2026, 11, 3, 9));
      await standIn(page, '/?live-from-keys');
      await page.evaluate(async () => {
        window.historyTest.setAfterSessionKeep('off');
        await window.liveTest.start();
        await window.liveTest.publish({
          notes: 'Synthetic checklist: inspect the gate.',
          transcript: [
            {
              id: 't1-0-0',
              atMs: 1000,
              speaker: 'You',
              text: 'We will inspect the east gate.',
            },
          ],
          recording: { on: true, captured: true },
        });
      });
      const warning = page
        .getByRole('status')
        .filter({ hasText: 'Audio recording stopped:' });
      await expect(warning).toHaveCount(0);
      if (arrival === 'checkpoint') {
        await page.evaluate(
          (stopped) =>
            window.liveTest.publish({
              recording: { on: false, captured: true, stopped },
            }),
          reason,
        );
        await expect(warning).toHaveText(
          `Audio recording stopped: ${reason} The transcript continues.`,
        );
      }
      await page.evaluate(() =>
        window.captureTest.send({ phase: 'stopping', capture: 'stopping' }),
      );
      if (arrival === 'checkpoint') {
        await expect(warning).toHaveText(
          `Audio recording stopped: ${reason} The session is ending.`,
        );
      } else await expect(warning).toHaveCount(0);
      await page.evaluate(
        async ({ arrival, reason }) => {
          await window.liveTest.publish({
            status: 'ended',
            cue: null,
            recording: {
              on: false,
              captured: true,
              ...(arrival !== 'none' ? { stopped: reason } : {}),
            },
          });
          await window.captureTest.send({ phase: 'ended', capture: 'off' });
        },
        { arrival, reason },
      );
      await expect(
        page.getByRole('heading', { name: 'Live session ended', exact: true }),
      ).toBeVisible();
      if (process.env.RECORDING_QA_DIR && arrival === 'final-only') {
        await page.screenshot({
          path: `${process.env.RECORDING_QA_DIR}/${width}.png`,
          fullPage: true,
        });
      }
      if (arrival === 'none') await expect(warning).toHaveCount(0);
      else {
        await expect(warning).toBeVisible();
        await expect(warning).toHaveText(
          `Audio recording stopped: ${reason} The session has ended.`,
        );
        await expect(warning).not.toContainText(
          /transcript continues|audio (is )?saved|recoverable/i,
        );
      }
      await expect(
        page.getByRole('textbox', { name: 'Meeting notes', exact: true }),
      ).toHaveValue('Synthetic checklist: inspect the gate.');
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth > innerWidth,
        ),
      ).toBe(false);
      // The native contract clears recording on a replacement session. Do not
      // cache the previous reason locally; stale native callbacks are Rust's gate.
      await page.evaluate(async () => {
        await window.liveTest.publish({
          live: true,
          status: 'running',
          recording: undefined,
          transcript: [],
          notes: '',
        });
      });
      await expect(warning).toHaveCount(0);
      await page.evaluate(() =>
        window.liveTest.publish({ recording: { on: true } }),
      );
      await expect(warning).toHaveCount(0);
    });
  }
}
