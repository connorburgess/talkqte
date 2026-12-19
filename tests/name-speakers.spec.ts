import { test, expect } from '@playwright/test';
import { openLiveTranscript } from './fixtures/live-transcript';
import type { Segment } from '../src/lib/types';
for (const width of [390, 1440]) {
  test(
    'Name speakers keeps live edits and groups remote lines at ' + width,
    async ({ page }) => {
      await openLiveTranscript(page, width, '/?keys=set&reject-speaker-rename');
      const line = (id: number, speakerId: number, text: string): Segment => ({
        id: 'pot-' + id,
        atMs: id * 1000,
        speakerId,
        speaker: 'Speaker ' + (speakerId + 1),
        text,
      });
      const excerpt = 'The orchids need shade on the upper greenhouse bench.';
      const lines = [
        line(1, 2, 'Discarded early line. '.repeat(10)),
        line(2, 1, 'The trays are ready.'),
        { ...line(16, 0, 'More trays.'), atMs: 2500 },
        line(3, 2, excerpt),
        ...Array.from({ length: 9 }, (_, i) => line(i + 4, 2, 'Yes.')),
        { ...line(13, 5, 'Unfinished'), partial: true },
        { id: 'mic', atMs: 14000, speaker: 'You', text: 'Ready.' },
      ];
      const publish = (transcript: Segment[]) =>
        page.evaluate((snapshot) => window.liveTest.publish(snapshot), {
          transcript,
          sources: {
            microphone: true,
            application: 'Garden',
            applicationAttached: true,
          },
          speakerMerges: { 1: 0 },
        });
      await publish(lines);
      const trigger = page.getByRole('button', { name: /^Name speakers/ });
      await expect(trigger).toHaveText('Name speakers (2)');
      await trigger.press('Enter');
      const list = page.getByRole('region', { name: 'Name speakers' });
      const edits = list.getByRole('button', { name: /^Rename/ });
      await expect(edits).toHaveText(['Speaker 3', 'Speaker 1']);
      await expect(list).toContainText(excerpt);
      await expect(list).not.toContainText('Discarded');
      await expect(list.getByRole('button', { name: /Play/ })).toHaveCount(0);
      await edits.first().click();
      const input = list.getByRole('textbox');
      const name = '森'.repeat(60);
      if (width === 390) {
        await page.evaluate(() => (document.documentElement.style.zoom = '2'));
        expect(
          await list.evaluate((el) => el.scrollWidth - el.clientWidth),
        ).toBeLessThanOrEqual(1);
        await page.evaluate(() => (document.documentElement.style.zoom = '1'));
      }
      await input.fill(name);
      await publish([...lines, line(15, 3, 'Water starts tomorrow.')]);
      await expect(trigger).toHaveText('Name speakers (3)');
      await page.evaluate(() =>
        window.liveTest.publish({ speakerNames: { 2: 'Rae' } }),
      );
      await expect(trigger).toHaveText('Name speakers (2)');
      await expect(input).toBeFocused();
      await expect(input).toHaveValue(name);
      await input.press('Enter');
      await expect(list).toContainText('The speaker could not be renamed');
      await input.press('Enter');
      await expect(edits).toHaveText([name, 'Speaker 1', 'Speaker 4']);
      await expect(trigger).toHaveText('Name speakers (2)');
      expect(
        await list.evaluate((el) => el.scrollWidth - el.clientWidth),
      ).toBeLessThanOrEqual(1);
      await edits.nth(1).click();
      await input.press('Escape');
      await expect(edits.nth(1)).toBeFocused();
      for (const [i, label] of [
        [1, 'Amal'],
        [2, 'Amal'],
      ] as const) {
        await edits.nth(i).click();
        await input.fill(label);
        await input.press('Enter');
        await expect(edits.nth(i)).toHaveText(label);
      }
      await expect(list).toContainText('All speakers named');
      await expect(
        page
          .locator('#transcript-panel')
          .getByRole('button', { name: 'Rename Amal' })
          .last(),
      ).toBeVisible();
      await expect(
        page
          .locator('#transcript-panel')
          .getByRole('button', { name: 'Rename Speaker 2' }),
      ).toHaveCount(0);
      await expect(
        page
          .locator('#transcript-panel')
          .getByRole('button', { name: 'Rename ' + name })
          .first(),
      ).toBeVisible();
      await trigger.press('Escape');
      await expect(trigger).toHaveCount(0);
      await expect(page.locator('#transcript-panel')).toBeFocused();
    },
  );
}

test('Name speakers removes a row merged into a named speaker while open', async ({
  page,
}) => {
  await openLiveTranscript(page, 390);
  await page.evaluate(() =>
    window.liveTest.publish({
      sources: {
        microphone: true,
        application: 'Garden',
        applicationAttached: true,
      },
      transcript: [0, 1].map((id) => ({
        id: 'fern-' + id,
        speakerId: id,
        speaker: 'Speaker ' + (id + 1),
        atMs: 1000 * id,
        text: 'More seedlings.',
      })),
      speakerNames: { 0: 'Amal' },
    }),
  );
  await page.getByRole('button', { name: 'Name speakers (1)' }).click();
  const list = page.getByRole('region', { name: 'Name speakers' });
  await list.getByRole('button', { name: 'Rename Speaker 2' }).click();
  await expect(list.getByRole('textbox')).toBeFocused();
  await page.evaluate(() =>
    window.liveTest.publish({ speakerMerges: { 1: 0 } }),
  );
  await expect(list).toContainText('All speakers named');
  await expect(list.getByRole('textbox')).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Name speakers (0)' }),
  ).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(page.locator('#transcript-panel')).toBeFocused();
});
