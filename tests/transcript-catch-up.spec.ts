import { expect, test, type Page } from '@playwright/test';
import { openLiveTranscript, pressMouse } from './fixtures/live-transcript';
import type { Segment, Snapshot, LiveList } from '../src/lib/types';

function publish(page: Page, value: Partial<Snapshot>) {
  return page.evaluate((update) => window.liveTest.publish(update), value);
}
const line = (atMs: number, text: string): Segment => ({
  id: 'plant-' + atMs,
  atMs,
  text,
  speaker: 'You',
});
const topic: LiveList = {
  phase: 'updated',
  sections: ['topic'],
  items: [
    {
      id: 'seed',
      section: 'topic',
      text: 'Spring planting',
      state: 'open',
      current: true,
      addedAtMs: 1000,
      changedAtMs: 1000,
      citations: [],
    },
  ],
};
const warning =
  'Some audio was missed during this session. It may be missing here.';
const silence = 'Nothing was said in the last two minutes.';
function controls(page: Page) {
  const panel = page.locator('#transcript-panel');
  const trigger = panel.getByRole('button', { name: 'Last two minutes' });
  const dialog = page.getByRole('dialog', { name: 'Last two minutes' });
  const close = dialog.getByRole('button', { name: 'Back to live' });
  return { panel, trigger, dialog, close };
}

for (const width of [390, 1440]) {
  test.describe('Last two minutes at ' + width, () => {
    test.beforeEach(async ({ page }) => openLiveTranscript(page, width));
    test('window uses line times, stays still through corrections, and follows live on close', async ({
      page,
    }) => {
      const { trigger, dialog, close, panel } = controls(page);
      const transcript = [
        line(9999, 'Outside'),
        line(10000, 'First seed'),
        line(100000, 'Second seed'),
        line(130000, 'At opening'),
        { ...line(129999, 'Interim'), partial: true },
      ];
      await publish(page, { elapsedMs: 130000, transcript, liveList: topic });
      await pressMouse(page, trigger);
      await expect(dialog).toContainText('Spring planting');
      await expect(dialog).toContainText('First seed');
      await expect(dialog).toContainText('At opening');
      await expect(dialog).not.toContainText(/Outside|Interim|missed/);
      const later = Array.from({ length: 45 }, (_, i) =>
        line(131000 + i * 1000, 'New speech ' + i),
      );
      await publish(page, {
        elapsedMs: 180000,
        transcript: [line(10000, 'Correction'), transcript[3], ...later],
        transcription: { provider: 'Deepgram', droppedAudio: true },
      });
      await expect(dialog).toContainText(warning);
      await expect(dialog).toContainText('First seed');
      await expect(dialog).not.toContainText(
        /New speech|Correction|Second seed/,
      );
      await publish(page, { transcript: [...transcript, ...later] });
      await expect(
        panel.locator('#transcript-line-plant-100000'),
      ).toBeAttached();
      await expect(dialog).not.toContainText('Second seed');
      await pressMouse(page, close);
      await expect(dialog).toHaveCount(0);
      await expect(trigger).toBeFocused();
      await expect(
        panel.locator('#transcript-line-plant-175000'),
      ).toBeInViewport();
      await pressMouse(page, trigger);
      await expect(dialog).toContainText('New speech 44');
      await expect(dialog).not.toContainText('First seed');
    });
    test('short session, source loss, silence and warning at opening', async ({
      page,
    }) => {
      const { trigger, dialog, close } = controls(page);
      const transcript = [line(0, 'First word'), line(5000, 'Fresh soil')];
      await publish(page, {
        elapsedMs: 6000,
        transcript,
        liveList: { ...topic, phase: 'off' },
      });
      await pressMouse(page, trigger);
      await expect(dialog).toContainText('First word');
      await expect(dialog).toContainText('Fresh soil');
      await expect(dialog).not.toContainText(/Spring planting|missed|Topic/);
      await publish(page, {
        sources: {
          microphone: true,
          application: 'Greenhouse',
          applicationEnded: 'closed',
        },
      });
      await expect(dialog).toContainText(warning);
      await pressMouse(page, close);
      await publish(page, { elapsedMs: 125001, sources: { microphone: true } });
      await pressMouse(page, trigger);
      await expect(dialog).toContainText(silence);
      await expect(dialog).not.toContainText(/Fresh soil|missed/);
      await pressMouse(page, close);
      await publish(page, {
        transcription: { provider: 'Deepgram', droppedAudio: true },
      });
      await pressMouse(page, trigger);
      await expect(dialog).toContainText(silence);
      await expect(dialog).toContainText(warning);
    });
    test('clearing and ending discard the excerpt and restore focus', async ({
      page,
    }) => {
      const { trigger, dialog, panel } = controls(page);
      await publish(page, {
        elapsedMs: 8000,
        transcript: [line(1000, 'Old words')],
      });
      await pressMouse(page, trigger);
      await expect(dialog).toContainText('Old words');
      await publish(page, { transcript: [] });
      await expect(dialog).toHaveCount(0);
      await expect(trigger).toBeFocused();
      await publish(page, { transcript: [line(1000, 'Replacement')] });
      await trigger.press('Enter');
      await expect(dialog).toContainText('Replacement');
      await expect(dialog).not.toContainText('Old words');
      await publish(page, { status: 'ended' });
      await expect(dialog).toHaveCount(0);
      await expect(panel).toBeFocused();
    });
    test('paused transcript cannot intercept the return to live', async ({
      page,
    }) => {
      const { panel, trigger, dialog, close } = controls(page);
      const transcript = Array.from({ length: 64 }, (_, i) =>
        line(i * 1000, 'Greenhouse row ' + i + ' needs watering.'),
      );
      await publish(page, { elapsedMs: 65000, transcript });
      await expect(
        panel.locator('#transcript-line-plant-63000'),
      ).toBeAttached();
      await panel.evaluate((el) => {
        el.scrollTop = 0;
        el.scrollIntoView({ block: 'end' });
      });
      await expect(panel.locator('.transcript-jump-latest')).toBeVisible();
      await pressMouse(page, trigger);
      await expect(dialog).toContainText('Greenhouse row 63');
      await pressMouse(page, close);
      await expect(panel.locator('.transcript-jump-latest')).toHaveCount(0);
      await expect(
        panel.locator('#transcript-line-plant-63000'),
      ).toBeInViewport();
    });
    test('Marks, long lines, zoomed search and Escape', async ({ page }) => {
      const { trigger, dialog, panel, close } = controls(page);
      await publish(page, {
        elapsedMs: 5000,
        transcript: [
          line(1000, 'Seed ' + '長い言葉'.repeat(200) + ' مرحبا'),
          line(2000, 'End of excerpt'),
        ],
      });
      const search = panel.getByRole('searchbox');
      await search.fill('Seed');
      await pressMouse(page, panel.getByRole('button', { name: 'Marks (0)' }));
      await expect(
        panel.getByRole('region', { name: 'Marked lines' }),
      ).toBeVisible();
      await trigger.press('Enter');
      await expect(panel.locator('.transcript-marks-list')).toBeHidden();
      await page.setViewportSize({ width: width / 2, height: 422 });
      await expect(dialog).toContainText('مرحبا');
      const region = dialog.getByRole('region');
      expect(
        await region.evaluate((el) => el.scrollWidth - el.clientWidth),
      ).toBeLessThanOrEqual(1);
      await region.focus();
      await page.keyboard.press('End');
      await expect(region.getByText('End of excerpt')).toBeInViewport();
      await expect(close).toBeInViewport();
      await page.keyboard.press('Escape');
      await expect(dialog).toHaveCount(0);
      await expect(trigger).toBeFocused();
      await expect(search).toHaveValue('');
    });
  });
}
