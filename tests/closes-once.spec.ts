// Closing a dialog puts the page behind it under the pointer, and the focus on
// the button that opened it. The second press of a double press must do
// nothing there. Each page is scrolled to where a real button is behind Close;
// nothing is put there by the test. Fictional meetings only.
import { expect, test, type Locator, type Page } from '@playwright/test';
import { doubleClickInPlace, holdKey } from './fixtures/held-keys';
import { openLiveTranscript } from './fixtures/live-transcript';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const lines = Array.from({ length: 40 }, (_, n) => ({
  id: `line-${n}`,
  atMs: n * 1_000,
  speaker: n % 2 ? 'You' : 'Speaker 1',
  text: `The FOH crew checks the curtains for scene ${n}.`,
}));
const pause = (page: Page) => page.waitForTimeout(650);
const dialog = (page: Page) => page.getByRole('dialog');
const button = (page: Page, name: string) =>
  page.getByRole('button', { name, exact: true });

/** Scrolls the page until `behind` is under the middle of `close`. */
async function putBehind(page: Page, close: Locator, behind: Locator) {
  const middle = async (one: Locator) => {
    const box = (await one.boundingBox())!;
    return { x: box.x + box.width / 2, y: box.y + box.height / 2, box };
  };
  const [front, back] = [await middle(close), await middle(behind)];
  await page.evaluate((by) => window.scrollBy(0, by), back.y - front.y);
  const { box } = await middle(behind);
  expect(front.x).toBeGreaterThan(box.x);
  expect(front.x).toBeLessThan(box.x + box.width);
  expect(front.y).toBeGreaterThan(box.y);
  expect(front.y).toBeLessThan(box.y + box.height);
}

async function linkMeetings(page: Page, width: number, height: number) {
  await page.setViewportSize({ width, height });
  await standIn(page);
  await page.evaluate((lines) => {
    for (const title of ['Fictional pier W2', 'Fictional pier W1'])
      window.historyTest.add({
        title,
        startedAtMs: 1_750_200_000_000,
        durationMs: 1_800_000,
        sources: 'microphone',
        notes: 'Fictional notes.',
        meetingNotes: '## Decisions\n- Keep the pier closed.',
        cues: [],
        transcript: lines.map(({ atMs, text }) => ({ atMs, text })),
      });
  }, lines);
  await button(page, 'Meetings').click();
  await page.getByRole('button', { name: /^Fictional pier W2/ }).click();
}
async function glossary(page: Page, width: number, height: number) {
  await openLiveTranscript(page, width);
  await page.setViewportSize({ width, height });
  await page.evaluate(
    (transcript) => window.liveTest.publish({ transcript, elapsedMs: 40_000 }),
    lines,
  );
}
async function exported(page: Page, width: number, height: number) {
  await page.setViewportSize({ width, height });
  await standIn(page);
  await page.evaluate(async (transcript) => {
    await window.liveTest.start();
    await window.liveTest.publish({ transcript, elapsedMs: 40_000 });
    await window.liveTest.publish({ status: 'ended' });
  }, lines);
}

for (const [name, start, width, height, opens, closes, behind, unasked] of [
  [
    'Link meetings',
    linkMeetings,
    1024,
    768,
    'Link meetings',
    'Close Link meetings',
    'Archive',
    (page: Page) => button(page, 'Unarchive'),
  ],
  [
    'Link meetings by Cancel',
    linkMeetings,
    820,
    700,
    'Link meetings',
    'Cancel',
    'Edit meeting notes',
    (page: Page) => page.getByRole('textbox', { name: /meeting notes/i }),
  ],
  [
    'the glossary',
    glossary,
    390,
    844,
    'Glossary',
    'Close',
    'Select lines',
    (page: Page) =>
      page.getByRole('region', { name: 'Ask about selected lines' }),
  ],
  [
    'the export',
    exported,
    390,
    844,
    'Export Markdown…',
    'Close export preview',
    'Export Markdown…',
    dialog,
  ],
  [
    'the export by Cancel',
    exported,
    390,
    844,
    'Export Markdown…',
    'Cancel',
    'Transcript 40',
    (page: Page) =>
      page.getByRole('tab', { name: 'Transcript 40', selected: true }),
  ],
] as const)
  test(`a double click that closes ${name} presses nothing on the page behind it`, async ({
    page,
  }) => {
    await start(page, width, height);
    const back = button(page, behind).or(
      page.getByRole('tab', { name: behind, exact: true }),
    );
    await button(page, opens).first().click();
    const close = dialog(page).getByRole('button', {
      name: closes,
      exact: true,
    });
    await expect(close).toBeVisible();
    await pause(page);
    await putBehind(page, close, back);
    // `click` on the page itself, whatever it reaches.
    await page.evaluate(() => {
      const pressed: string[] = [];
      Object.assign(window, { pressed });
      // The page's own handlers are on the root, inside the document.
      document.querySelector('#root')!.addEventListener('click', (event) => {
        const on = (event.target as Element).closest('button');
        pressed.push(on?.getAttribute('aria-label') ?? on?.textContent ?? '');
      });
    });
    await doubleClickInPlace(page, close);
    await pause(page);
    expect(
      await page.evaluate(
        () => (window as unknown as { pressed: string[] }).pressed,
      ),
    ).toHaveLength(1);
    await expect(unasked(page)).toHaveCount(0);
    await expect(dialog(page)).toHaveCount(0);
    // A press of its own there still counts.
    await back.click();
    await expect(unasked(page).first()).toBeVisible();
  });

for (const [name, start, opens, closes] of [
  ['Link meetings', linkMeetings, 'Link meetings', 'Close Link meetings'],
  ['the glossary', glossary, 'Glossary', 'Close'],
  ['the export', exported, 'Export Markdown…', 'Close export preview'],
] as const)
  test(`Enter pressed twice or held on Close does not open ${name} again`, async ({
    page,
  }) => {
    await start(page, 1024, 768);
    const opener = button(page, opens).first();
    for (const how of ['twice', 'held']) {
      await opener.focus();
      await pause(page);
      await page.keyboard.press('Enter');
      const close = dialog(page).getByRole('button', {
        name: closes,
        exact: true,
      });
      await expect(close).toBeVisible();
      await pause(page);
      await close.focus();
      if (how === 'held') await holdKey(page);
      else {
        await page.keyboard.press('Enter');
        await expect(opener).toBeFocused();
        await page.keyboard.press('Enter');
      }
      await pause(page);
      await expect(dialog(page), how).toHaveCount(0);
      await expect(opener).toBeFocused();
    }
    // A press of its own opens it.
    await page.keyboard.press('Enter');
    await expect(dialog(page)).toBeVisible();
  });
