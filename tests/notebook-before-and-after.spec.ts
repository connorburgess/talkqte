// The Notebook just before a call and just after one: what a finger can press,
// where the keyboard can be seen, and that the cards and questions read as
// they should. Fictional stand-in only: no microphone, provider or network.
import { expect, test, type Page } from '@playwright/test';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const AMBER = 'rgb(135, 85, 0)';
const INK = 'rgb(17, 21, 27)';
const DANGER = 'rgb(156, 52, 24)';

const line = { atMs: 4_000, text: 'Fictional: the gate needs a new latch.' };
const button = (page: Page, name: string) =>
  page.getByRole('button', { name, exact: true });

/** The notebook opens with one fictional meeting that was never saved. */
async function withRecovery(page: Page, query = '') {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.addInitScript(
    (meeting) => Object.assign(window, { standInRecovery: meeting }),
    {
      title: 'Fictional orchard planning',
      startedAtMs: Date.UTC(2026, 10, 30, 14, 5),
      durationMs: 1_260_000,
      sources: 'microphone',
      transcript: [line],
      notes: '',
      cues: [],
    },
  );
  await standIn(page, `/?live${query}`);
  await expect(
    page.getByRole('heading', { name: 'Unsaved meeting found' }),
  ).toBeVisible();
}

/** A fictional session with one line, ended and saved. */
async function ended(page: Page, asked = async () => {}) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await standIn(page, '/?live');
  await startLive(page);
  await page.evaluate(
    (said) =>
      window.liveTest.publish({
        transcript: [{ id: 't1', speaker: 'You', ...said }],
      }),
    line,
  );
  await button(page, 'Stop live session').click();
  await asked();
  await button(page, 'End and save').click();
  await expect(
    page.getByRole('heading', { name: 'Live session ended' }),
  ).toBeVisible();
}

for (const pointer of ['touch', 'mouse'] as const)
  test.describe(pointer, () => {
    test.use({ hasTouch: pointer === 'touch' });
    for (const width of [390, 1320])
      test(`after a call, the way home, the details and the notes choice have ${pointer === 'touch' ? '44px targets' : 'the sizes they had'} at ${width}px`, async ({
        page,
      }) => {
        await page.setViewportSize({ width, height: 880 });
        await ended(page);
        for (const target of [
          page.locator('.breadcrumb').getByRole('button', { name: 'Notebook' }),
          page.locator('summary', { hasText: 'Session details' }),
          page.locator('label', { hasText: 'Include my notes' }),
        ]) {
          const { width: w, height: h } = (await target.boundingBox())!;
          if (pointer === 'touch') {
            expect(h).toBeGreaterThanOrEqual(43.99);
            expect(w).toBeGreaterThanOrEqual(43.99);
          } else expect(h).toBeLessThan(32);
        }
        expect(
          await page.evaluate(
            () => document.documentElement.scrollWidth - innerWidth,
          ),
        ).toBeLessThanOrEqual(0);
      });
  });

for (const width of [390, 1320])
  test(`an unsaved meeting stands clear of the calendar above it at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await withRecovery(page);
    const calendar = (await page.locator('.calendar-optin-bar').boundingBox())!;
    const offer = (await page.locator('.recovery-offer').boundingBox())!;
    expect(offer.y - (calendar.y + calendar.height)).toBeGreaterThanOrEqual(12);
  });

test('with the keyboard, a heading that takes focus shows the amber ring', async ({
  page,
}) => {
  await withRecovery(page);
  await button(page, 'Discard').focus();
  await page.keyboard.press('Enter');
  await expect(button(page, 'Keep it for now')).toBeFocused();
  // Longer than a second press is taken for the first.
  await page.waitForTimeout(650);
  await button(page, 'Discard for good').focus();
  await page.keyboard.press('Enter');
  const heading = page.getByRole('heading', { name: 'Ready for a meeting' });
  await expect(heading).toBeFocused();
  await expect(heading).toHaveCSS('outline-color', AMBER);
  await expect(heading).toHaveCSS('outline-style', 'solid');
});

test('a recovery answer that is refused with its offer gone looks like the error it is', async ({
  page,
}) => {
  await withRecovery(page, '&recovery-of-current');
  await button(page, 'Keep in Meetings').click();
  const refused = page.getByRole('alert').filter({
    hasText: 'so nothing was changed',
  });
  await expect(refused).toBeFocused();
  await expect(refused).toHaveCSS('color', DANGER);
  await expect(refused).toHaveCSS('border-top-color', DANGER);
});

test('the questions before ending and before leaving are in the ink of a title', async ({
  page,
}) => {
  await ended(page, () =>
    expect(page.getByText('End this meeting?')).toHaveCSS('color', INK),
  );
  await page.locator('#meeting-notes').fill('Fictional.');
  await expect(page.getByText('Meeting changed since save.')).toBeVisible();
  await page
    .locator('.breadcrumb')
    .getByRole('button', { name: 'Notebook' })
    .click();
  await expect(
    page.getByText('Save changes before returning to Notebook?'),
  ).toHaveCSS('color', INK);
});
