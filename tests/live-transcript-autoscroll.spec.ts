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
  const scroll = panel;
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

  // Scroll container is keyboard-accessible.
  await expect(scroll).toHaveAttribute('role', 'tabpanel');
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
  const scroll = panel;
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

test('a new match leaves the earlier date in place until Next, and Back to live follows new speech', async ({
  page,
}) => {
  await openLiveTranscript(page);
  const lines = Array.from({ length: 30 }, (_, i) => makeLine(i));
  lines[6] = makeLine(6, 'Delivery is on Tuesday.');
  await publishLines(page, lines);
  const panel = page.locator('#transcript-panel');
  const find = panel.getByRole('searchbox', {
    name: 'Find in live transcript',
  });
  await find.fill('delivery');
  const early = panel.locator('#transcript-line-lt-6');
  await expect(early.locator('mark')).toHaveText('Delivery');
  await expect(early).toBeInViewport();
  const top = () => panel.evaluate((el) => el.scrollTop);
  const position = await top();
  lines.push(makeLine(30, 'Correction: delivery is on Friday.'));
  await publishLines(page, lines);
  await expect(panel.getByText('1 of 2')).toBeVisible();
  expect(await top()).toBe(position);
  await expect(early).toBeInViewport();
  await panel.getByRole('button', { name: 'Next', exact: true }).click();
  const correction = panel.locator('#transcript-line-lt-30');
  await expect(correction.locator('mark')).toHaveText('delivery');
  await expect(correction).toBeInViewport();
  await panel.getByRole('button', { name: 'Previous', exact: true }).click();
  await expect(early).toBeInViewport();
  await panel.getByRole('button', { name: 'Back to live' }).click();
  await expect(find).toHaveValue('');
  await expect(find).toBeFocused();
  await publishLines(page, [
    ...lines,
    ...Array.from({ length: 10 }, (_, i) => makeLine(31 + i)),
  ]);
  await expect(panel.locator('#transcript-line-lt-40')).toBeInViewport();
});

test('live find treats punctuation literally and clears on Escape or leaving Transcript', async ({
  page,
}) => {
  await openLiveTranscript(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await publishLines(page, [
    makeLine(0, 'The label says [A].'),
    makeLine(1, 'Use [A] again.'),
  ]);
  const find = page.getByRole('searchbox', { name: 'Find in live transcript' });
  await find.fill('.*');
  await expect(page.getByText('No matches', { exact: true })).toBeVisible();
  await find.fill('[a]');
  await find.press('Enter');
  await expect(page.getByText('2 of 2', { exact: true })).toBeVisible();
  await find.press('Shift+Enter');
  await expect(page.getByText('1 of 2', { exact: true })).toBeVisible();
  expect(
    await page
      .locator('.live-find')
      .evaluate((el) => el.scrollWidth <= el.clientWidth),
  ).toBe(true);
  await find.press('Escape');
  await expect(find).toHaveValue('');
  await find.fill('label');
  await page.getByRole('tab', { name: 'Notes', exact: true }).click();
  await page.getByRole('tab', { name: /Transcript/i }).click();
  await expect(find).toHaveValue('');
});

test('delayed speech above a match keeps its window position at narrow width', async ({
  page,
}) => {
  await openLiveTranscript(page);
  await page.setViewportSize({ width: 390, height: 844 });
  const lines = Array.from({ length: 40 }, (_, i) => makeLine(i));
  lines[12] = makeLine(12, 'Delivery is on Tuesday.');
  await publishLines(page, lines);
  await page
    .getByRole('searchbox', { name: 'Find in live transcript' })
    .fill('delivery');
  const chosen = page.locator('#transcript-line-lt-12 mark');
  await expect(chosen).toBeInViewport();
  const y = () => chosen.evaluate((el) => el.getBoundingClientRect().top);
  const start = await y();
  for (const n of [1, 8, 0]) {
    await publishLines(page, [
      ...lines,
      ...Array.from({ length: n }, (_, i) => ({
        ...makeLine(100 + i),
        atMs: lines[12].atMs - 10 + i,
      })),
    ]);
    await expect(page.locator('#transcript-line-lt-100')).toHaveCount(
      n ? 1 : 0,
    );
    if (n === 8)
      await expect(page.locator('#transcript-line-lt-107')).toHaveCount(1);
    await expect(chosen).toBeInViewport();
    expect(Math.abs((await y()) - start)).toBeLessThan(3);
  }
});

test('Next, Previous and Back to live expose the line inside the narrow window', async ({
  page,
}) => {
  await openLiveTranscript(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole('tab', { name: /Transcript/i }).click();
  const lines = Array.from({ length: 300 }, (_, i) => makeLine(i));
  lines[8] = makeLine(8, 'Delivery is on Tuesday.');
  await publishLines(page, lines);
  const panel = page.locator('#transcript-panel');
  await panel.getByRole('searchbox').fill('delivery');
  await expect(panel.locator('#transcript-line-lt-8 mark')).toBeInViewport();
  await publishLines(page, [
    ...lines,
    makeLine(300, 'Correction: delivery is on Friday.'),
  ]);
  await panel.getByRole('button', { name: 'Next', exact: true }).click();
  await expect(panel.locator('#transcript-line-lt-300 mark')).toBeInViewport({
    ratio: 0.99,
  });
  await panel.getByRole('button', { name: 'Previous', exact: true }).click();
  await expect(panel.locator('#transcript-line-lt-8 mark')).toBeInViewport({
    ratio: 0.99,
  });
  // Leave the toolbar visible but clip the bottom of the panel again.
  await panel.evaluate((el) =>
    window.scrollBy(
      0,
      el.getBoundingClientRect().bottom - window.innerHeight - 140,
    ),
  );
  expect(
    await panel.evaluate((el) => el.getBoundingClientRect().bottom),
  ).toBeGreaterThan(844);
  await panel.getByRole('button', { name: 'Back to live' }).click();
  await expect(panel.locator('#transcript-line-lt-300')).toBeInViewport({
    ratio: 0.99,
  });
});

test('refining a match and moving between visible dates leave the page still', async ({
  page,
}) => {
  await openLiveTranscript(page);
  await page.setViewportSize({ width: 390, height: 844 });
  const lines = Array.from({ length: 40 }, (_, i) => makeLine(i));
  lines[10] = makeLine(10, 'Delivery on Tuesday.');
  lines[11] = makeLine(11, 'Delivery on Wednesday.');
  await publishLines(page, lines);
  const panel = page.locator('#transcript-panel');
  const find = panel.getByRole('searchbox');
  await find.fill('deliver');
  await panel.evaluate((el) =>
    window.scrollBy(
      0,
      el.getBoundingClientRect().bottom - window.innerHeight - 60,
    ),
  );
  const position = () =>
    panel.evaluate((el) => [el.getBoundingClientRect().top, el.scrollTop]);
  const start = await position();
  for (const id of [10, 11])
    await expect(panel.locator('#transcript-line-lt-' + id)).toBeInViewport({
      ratio: 0.99,
    });
  await find.press('y');
  await expect(find).toHaveValue('delivery');
  expect(await position()).toEqual(start);
  await find.press('Enter');
  await expect(panel.locator('#transcript-line-lt-11 mark')).toBeInViewport();
  expect(await position()).toEqual(start);
});

async function publishFirstEcho(page: Page, lines: Segment[]) {
  const mic = lines[lines.length - 1];
  const panel = page.locator('#transcript-panel');
  // The first late application line adds both a session notice and
  // the Show echoes button above the sentence we are reading.
  await page.evaluate((value) => window.liveTest.publish(value), {
    transcript: [
      ...lines.slice(0, -1),
      { ...mic, id: 'call', speaker: 'Them', atMs: mic.atMs + 120 },
    ],
    sources: { ...both, echoDropped: 1, echoes: [{ ...mic, kept: false }] },
  });
  await expect(
    panel.getByRole('button', { name: 'Show 1 likely echo line' }),
  ).toBeAttached();
}

for (const width of [390, 1440]) {
  test(`the first echo keeps earlier speech in place at ${width}px`, async ({
    page,
  }) => {
    await openLiveTranscript(page);
    await page.setViewportSize({ width, height: 844 });
    const lines = Array.from({ length: 60 }, (_, i) => makeLine(i));
    await publishLines(page, lines);
    const panel = page.locator('#transcript-panel');
    const sentence = page.locator('#transcript-line-lt-28');
    await sentence.evaluate((el) => el.scrollIntoView({ block: 'center' }));
    const latest = panel.locator('.transcript-jump-latest');
    await expect(latest).toBeVisible();
    const position = () =>
      sentence.evaluate(async (el) => {
        await new Promise((resolve) =>
          requestAnimationFrame(() => requestAnimationFrame(resolve)),
        );
        return el.getBoundingClientRect().top;
      });
    const before = await position();

    await publishFirstEcho(page, lines);
    expect(Math.abs((await position()) - before)).toBeLessThanOrEqual(1);
    await expect(sentence).toBeInViewport();
    await latest.click();
    await expect(page.locator('#transcript-line-call')).toBeInViewport();
    await expect(latest).toHaveCount(0);
  });
}

test('the first echo leaves the reader elsewhere in the notebook', async ({
  page,
}) => {
  await openLiveTranscript(page);
  await page.setViewportSize({ width: 390, height: 844 });
  const lines = Array.from({ length: 60 }, (_, i) => makeLine(i));
  await publishLines(page, lines);
  const panel = page.locator('#transcript-panel');
  await page
    .locator('#transcript-line-lt-28')
    .evaluate((el) => el.scrollIntoView({ block: 'center' }));
  await expect(panel.locator('.transcript-jump-latest')).toBeVisible();
  await page.evaluate(() => window.scrollTo(0, 80));
  await expect(panel).not.toBeInViewport();
  const heading = page.locator('h1:visible');
  await expect(heading).toBeInViewport();
  const position = () =>
    heading.evaluate((el) => el.getBoundingClientRect().top);
  const before = await position();
  await publishFirstEcho(page, lines);
  expect(await position()).toBe(before);
  await expect(panel).not.toBeInViewport();
});

test('Page Up keeps keyboard reading steady when the first echo arrives at the top of the notebook', async ({
  page,
  browserName,
}) => {
  await openLiveTranscript(page);
  await page.setViewportSize({ width: 1440, height: 844 });
  const lines = Array.from({ length: 60 }, (_, i) => ({
    ...makeLine(i),
    speaker: i % 2 ? 'You' : 'Them',
    speakerId: undefined,
  }));
  await publishLines(page, lines);
  await page.evaluate(() => document.fonts.ready);
  const panel = page.locator('#transcript-panel');
  await page.locator('#transcript-tab').focus();
  await page.keyboard.press(
    browserName === 'webkit' && process.platform === 'darwin'
      ? 'Alt+Tab'
      : 'Tab',
  );
  await expect(panel).toBeFocused();
  await page.keyboard.press('PageUp');
  await expect(panel.locator('.transcript-jump-latest')).toBeVisible();
  // Wait for the keyboard scroll to settle before measuring the sentence.
  await panel.evaluate(async (el) => {
    let last = -1;
    let settled = 0;
    for (let frame = 0; frame < 120 && settled < 6; frame++) {
      await new Promise(requestAnimationFrame);
      settled = el.scrollTop === last ? settled + 1 : 0;
      last = el.scrollTop;
    }
    if (settled < 6) throw new Error('Page Up did not settle');
  });
  expect(await page.evaluate(() => window.scrollY)).toBe(0);
  const sentence = page.locator('#transcript-line-lt-52');
  await expect(sentence).toBeInViewport();
  const position = () =>
    sentence.evaluate((el) => el.getBoundingClientRect().top);
  const before = await position();
  await publishFirstEcho(page, lines);
  await expect(panel).toBeFocused();
  expect(Math.abs((await position()) - before)).toBeLessThanOrEqual(1);
});
