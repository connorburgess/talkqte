// Notebook marks during an active
// session. Fictional greenhouse planning fixture only: no microphone, audio
// capture, provider, or network request is involved.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-qa';
import type {} from './fixtures/native-meeting-history';
import type { Segment } from '../src/lib/types';

const both = {
  microphone: true,
  application: 'Fictional Call',
  applicationAttached: true,
};

async function openLiveTranscript(page: Page, width: number) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width, height: 844 });
  await page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-microphone.ts',
      ),
    });
  });
  await page.goto('/?keys=set');
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());
  await page.getByRole('tab', { name: /Transcript/i }).click();
}

const makeLine = (index: number, text?: string): Segment => ({
  id: `lt-${index}`,
  atMs: (index + 1) * 12_000,
  speaker: index % 2 === 0 ? 'Speaker 1' : 'You',
  ...(index % 2 === 0 ? { speakerId: 0 } : {}),
  text:
    text ??
    `Fictional greenhouse update line ${index}: checking the watering valve schedule for bed ${index + 1}.`,
});

async function publishLines(page: Page, transcript: Segment[]) {
  await page.evaluate(
    ({ sources, lines }) => {
      return window.liveTest.publish({ sources, transcript: lines });
    },
    { sources: both, lines: transcript },
  );
}

for (const width of [390, 1440]) {
  test.describe('Transcript marks at ' + width, () => {
    test.beforeEach(async ({ page }) => openLiveTranscript(page, width));
    test('toggle during search, return to two lines a minute apart, remove and follow live', async ({
      page,
    }) => {
      const lines = Array.from({ length: 32 }, (_, i) => makeLine(i));
      lines[1] = makeLine(1, 'The orchard delivery is Tuesday.');
      lines[6] = makeLine(6, 'The pots arrive next week.');
      await publishLines(page, lines);
      const panel = page.locator('#transcript-panel');
      const search = panel.getByRole('searchbox');
      const first = panel.locator('#transcript-line-lt-1');
      const second = panel.locator('#transcript-line-lt-6');
      const mark = first.getByRole('button', { name: 'Mark line at 0:24' });
      const list = panel.getByRole('region', { name: 'Marked lines' });
      const marks = (n: number) =>
        panel.getByRole('button', { name: 'Marks (' + n + ')', exact: true });
      await search.fill('orchard');
      await expect(first.locator('mark')).toHaveText('orchard');
      await mark.focus();
      for (const pressed of [true, false, true]) {
        await page.keyboard.press('Space');
        await expect(mark).toBeFocused();
        await expect(mark).toHaveAttribute('aria-pressed', String(pressed));
        await expect(marks(Number(pressed))).toBeVisible();
        await expect(search).toHaveValue('orchard');
      }
      await search.fill('pots');
      await second.getByRole('button', { name: 'Mark line at 1:24' }).click();
      await expect(marks(2)).toBeVisible();
      await panel.getByRole('button', { name: 'Back to live' }).click();
      await marks(2).click();
      await expect(list).toContainText(
        'Marks disappear when this session ends.',
      );
      await list.getByRole('button', { name: /orchard delivery/ }).click();
      await expect(first).toBeFocused();
      await expect(first).toBeInViewport();
      await expect(list).toBeHidden();
      await marks(2).click();
      await list.getByRole('button', { name: /pots arrive/ }).click();
      await expect(second).toBeFocused();
      await expect(second).toBeInViewport();
      await marks(2).click();
      await list.getByRole('button', { name: 'Remove mark at 0:24' }).click();
      await expect(marks(1)).toBeFocused();
      await expect(mark).toHaveAttribute('aria-pressed', 'false');
      await expect(list).not.toContainText('orchard delivery');
      await expect(list).toContainText('pots arrive');
      await page.keyboard.press('Escape');
      await panel.getByRole('button', { name: 'Back to live' }).click();
      await publishLines(page, [...lines, makeLine(32)]);
      await expect(panel.locator('#transcript-line-lt-32')).toBeInViewport();
      expect(
        await panel.evaluate((el) => el.scrollWidth - el.clientWidth),
      ).toBeLessThanOrEqual(1);
    });
    test('visible jumps stay still, removed lines and restarted sessions lose marks', async ({
      page,
    }) => {
      const lines = [
        makeLine(0, 'Orchard plan.'),
        { ...makeLine(1), partial: true },
      ];
      await publishLines(page, lines);
      const panel = page.locator('#transcript-panel');
      const mark = panel.getByRole('button', { name: 'Mark line at 0:12' });
      await expect(panel.locator('#transcript-line-lt-1 button')).toHaveCount(
        0,
      );
      await mark.click();
      const trigger = panel.getByRole('button', {
        name: 'Marks (1)',
        exact: true,
      });
      await trigger.click();
      const scroll = () =>
        panel.evaluate((el) => [window.scrollY, el.scrollTop]);
      const before = await scroll();
      await panel.getByRole('button', { name: /Orchard plan/ }).click();
      await expect(panel.locator('#transcript-line-lt-0')).toBeFocused();
      expect(await scroll()).toEqual(before);
      await trigger.click();
      await publishLines(page, []);
      await expect(
        panel.getByRole('button', { name: 'Marks (0)', exact: true }),
      ).toBeVisible();
      await expect(
        panel.getByRole('button', { name: /Orchard plan/ }),
      ).toHaveCount(0);
      await publishLines(page, lines);
      await expect(mark).toHaveAttribute('aria-pressed', 'false');
      await page.keyboard.press('Escape');
      await mark.click();
      await expect(trigger).toBeVisible();
      await page.evaluate(async () => {
        await window.liveTest.publish({ status: 'ended' });
        await window.liveTest.publish({ status: 'running' });
      });
      await page.getByRole('tab', { name: /Transcript/i }).click();
      await expect(mark).toHaveAttribute('aria-pressed', 'false');
      await expect(
        panel.getByRole('button', { name: 'Marks (0)', exact: true }),
      ).toBeVisible();
    });
  });
}
