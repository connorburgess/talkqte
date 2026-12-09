// Notebook live transcript auto-scroll and pause behavior during an active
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

async function openLiveTranscript(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 1280, height: 720 });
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
      window.liveTest.publish({ sources, transcript: lines });
    },
    { sources: both, lines: transcript },
  );
}

test('auto-scrolls at bottom, pauses when scrolled up with unread count, and resumes via Jump to latest', async ({
  page,
}) => {
  await openLiveTranscript(page);

  const initial = Array.from({ length: 16 }, (_, i) => makeLine(i));
  await publishLines(page, initial);

  const panel = page.locator('#transcript-panel');
  const scroll = panel.locator('.transcript-scroll');
  const jumpButton = panel.locator('.transcript-jump-latest');

  const scrollState = () =>
    scroll.evaluate((el) => ({
      scrollTop: el.scrollTop,
      scrollHeight: el.scrollHeight,
      clientHeight: el.clientHeight,
      distanceFromBottom: el.scrollHeight - el.scrollTop - el.clientHeight,
    }));

  // Container overflows and starts pinned near the bottom.
  await expect
    .poll(async () => (await scrollState()).scrollHeight)
    .toBeGreaterThan((await scrollState()).clientHeight + 100);
  await expect
    .poll(async () => (await scrollState()).distanceFromBottom)
    .toBeLessThanOrEqual(48);
  await expect(jumpButton).toHaveCount(0);

  // New line while pinned at bottom auto-scrolls smoothly to keep it in view.
  const withLine16 = [
    ...initial,
    makeLine(
      16,
      'Fictional update 16: the shade cloth is scheduled for Friday.',
    ),
  ];
  await publishLines(page, withLine16);
  await expect(panel).toContainText('shade cloth is scheduled for Friday');
  await expect
    .poll(async () => (await scrollState()).distanceFromBottom)
    .toBeLessThanOrEqual(48);
  await expect(jumpButton).toHaveCount(0);

  // User scrolls up to re-read an earlier point.
  await scroll.evaluate((el) => {
    el.scrollTop = 0;
    el.dispatchEvent(new Event('scroll'));
  });
  await expect(jumpButton).toBeVisible();
  await expect(jumpButton).toHaveAttribute('type', 'button');
  await expect(jumpButton).toHaveText('Jump to latest');

  // Two new lines arrive while scrolled up: auto-scroll stays paused (not yanked)
  // and the button shows the unread count.
  const withTwoNew = [
    ...withLine16,
    makeLine(17, 'Fictional update 17: north wing sensors passed calibration.'),
    makeLine(
      18,
      'Fictional update 18: compost delivery moved to Monday morning.',
    ),
  ];
  await publishLines(page, withTwoNew);
  await expect(panel).toContainText('compost delivery moved to Monday morning');
  expect((await scrollState()).scrollTop).toBe(0);
  await expect(jumpButton).toBeVisible();
  await expect(jumpButton).toContainText('Jump to latest');
  await expect(jumpButton.locator('.transcript-jump-latest-count')).toHaveText(
    '2 new',
  );

  // Scroll container is keyboard-accessible and does not announce every line aloud.
  await expect(scroll).toHaveAttribute('role', 'log');
  await expect(scroll).toHaveAttribute('aria-live', 'off');
  await expect(scroll).toHaveAttribute('tabindex', '0');

  // Clicking Jump to latest scrolls back to bottom, hides the button, and
  // resumes auto-scroll on subsequent incoming lines.
  await jumpButton.click();
  await expect(jumpButton).toHaveCount(0);
  await expect
    .poll(async () => (await scrollState()).distanceFromBottom)
    .toBeLessThanOrEqual(48);

  const withLine19 = [
    ...withTwoNew,
    makeLine(
      19,
      'Fictional update 19: closing out the weekly garden checklist.',
    ),
  ];
  await publishLines(page, withLine19);
  await expect(panel).toContainText('closing out the weekly garden checklist');
  await expect
    .poll(async () => (await scrollState()).distanceFromBottom)
    .toBeLessThanOrEqual(48);
  await expect(jumpButton).toHaveCount(0);
});

test('scrolling back to the bottom manually clears unread count and resumes auto-scroll', async ({
  page,
}) => {
  await openLiveTranscript(page);

  const initial = Array.from({ length: 16 }, (_, i) => makeLine(i));
  await publishLines(page, initial);

  const panel = page.locator('#transcript-panel');
  const scroll = panel.locator('.transcript-scroll');
  const jumpButton = panel.locator('.transcript-jump-latest');

  await scroll.evaluate((el) => {
    el.scrollTop = 0;
    el.dispatchEvent(new Event('scroll'));
  });
  await expect(jumpButton).toBeVisible();

  const withOneNew = [
    ...initial,
    makeLine(16, 'Fictional update 16: watering timer verified on zone B.'),
  ];
  await publishLines(page, withOneNew);
  await expect(jumpButton.locator('.transcript-jump-latest-count')).toHaveText(
    '1 new',
  );

  // Manually scroll back to the bottom.
  await scroll.evaluate((el) => {
    el.scrollTop = el.scrollHeight;
    el.dispatchEvent(new Event('scroll'));
  });
  await expect(jumpButton).toHaveCount(0);

  // Auto-scroll is resumed for the next incoming line.
  const withNext = [
    ...withOneNew,
    makeLine(17, 'Fictional update 17: zone C moisture sensor is nominal.'),
  ];
  await publishLines(page, withNext);
  await expect(panel).toContainText('zone C moisture sensor is nominal');
  await expect
    .poll(async () =>
      scroll.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight),
    )
    .toBeLessThanOrEqual(48);
  await expect(jumpButton).toHaveCount(0);
});
