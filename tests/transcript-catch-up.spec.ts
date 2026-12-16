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
const silence = 'No finished transcript lines in the last two minutes.';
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
    test('separate sources read in time order even when the answer arrived first', async ({
      page,
    }) => {
      const { trigger, dialog } = controls(page);
      await publish(page, {
        elapsedMs: 5000,
        transcript: [
          line(4000, 'On Tuesday.'),
          {
            ...line(2000, 'When do we plant?'),
            speaker: 'Speaker 1',
            speakerId: 0,
          },
        ],
      });
      await pressMouse(page, trigger);
      await expect(dialog).toContainText(
        'This view stays still while the conversation continues.',
      );
      await expect(dialog.locator('bdi')).toHaveText([
        'When do we plant?',
        'On Tuesday.',
      ]);
    });
    test('no final lines does not imply silence, and clearing dismisses an empty view', async ({
      page,
    }) => {
      const { trigger, dialog } = controls(page);
      await publish(page, { elapsedMs: 2000, transcript: [] });
      await pressMouse(page, trigger);
      await expect(dialog).toContainText(silence);
      const partial = { ...line(1000, 'In progress'), partial: true };
      await publish(page, { transcript: [partial] });
      await expect(page.locator('#transcript-line-plant-1000')).toBeAttached();
      await publish(page, { transcript: [] });
      await expect(dialog).toHaveCount(0);
      await expect(trigger).toBeFocused();
      await publish(page, {
        transcript: [partial],
        transcription: { provider: 'Deepgram', droppedAudio: true },
      });
      await pressMouse(page, trigger);
      await expect(dialog).toContainText(silence);
      await expect(dialog).toContainText(warning);
      await expect(dialog).not.toContainText('In progress');
    });
    test('aging out keeps old words while explicit removals disappear', async ({
      page,
    }) => {
      const { panel, trigger, dialog } = controls(page);
      const first = line(1000, 'First row');
      const second = line(2000, 'Second row');
      const third = line(3000, 'Third row');
      const fourth = line(4000, 'Fourth row');
      await publish(page, {
        elapsedMs: 4000,
        transcript: [first, second, third],
      });
      await pressMouse(page, trigger);
      await publish(page, { transcript: [second, third, fourth] });
      await expect(panel.locator('#transcript-line-plant-4000')).toBeAttached();
      await expect(dialog.locator('bdi')).toHaveText([
        'First row',
        'Second row',
        'Third row',
      ]);
      await publish(page, { transcript: [second, fourth] });
      await expect(dialog.locator('bdi')).toHaveText([
        'First row',
        'Second row',
      ]);
      await publish(page, {
        transcript: [fourth],
        sources: {
          microphone: true,
          application: 'Greenhouse',
          echoes: [second],
        },
      });
      await expect(dialog.locator('bdi')).toHaveText(['First row']);
      await publish(page, { transcript: [] });
      await expect(dialog).toHaveCount(0);
    });
    test('zoomed search keeps the match below the toolbar', async ({
      page,
    }) => {
      const { panel, trigger } = controls(page);
      await page.setViewportSize({ width: width / 2, height: 422 });
      await publish(page, {
        elapsedMs: 50000,
        transcript: Array.from({ length: 40 }, (_, i) =>
          line(i * 1000, i === 15 ? 'Seed' : 'Soil for row ' + i),
        ),
      });
      const search = panel.getByRole('searchbox');
      await search.fill('Seed');
      await expect(trigger).toHaveCount(0);
      const match = panel.locator('mark');
      await expect(match).toBeInViewport();
      expect(
        await match.evaluate((el) => {
          const bounds = el.getBoundingClientRect();
          return (
            document.elementFromPoint(
              bounds.left + bounds.width / 2,
              bounds.top + bounds.height / 2,
            ) === el
          );
        }),
      ).toBe(true);
      await search.fill('');
      await expect(trigger).toBeVisible();
    });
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
      await expect(trigger).toHaveCount(0);
      await search.press('Escape');
      await expect(trigger).toBeVisible();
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
