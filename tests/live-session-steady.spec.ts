// The Notebook during a live session keeps still while cues come and go:
// the cue's place keeps one height, so a cue arriving, being replaced,
// expiring or being paused never moves the notes or the live list, and the
// Pause button stays under the pointer. Fictional greenhouse fixture only:
// no microphone, provider or network request is involved.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type { ListItem, LiveList, Segment } from '../src/lib/types';

async function openLiveSession(page: Page, width: number) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width, height: 880 });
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
  await page.goto('/?live&processor&hosted&keys=set');
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());
}

const line = (index: number): Segment => ({
  id: `st-${index}`,
  atMs: (index + 1) * 9_000,
  speaker: index % 2 ? 'You' : 'Speaker 1',
  ...(index % 2 ? {} : { speakerId: 0 }),
  text: `Fictional greenhouse line ${index}: we should confirm the watering valve schedule for bed ${index + 1} before the weekend volunteers arrive.`,
});

const topics = (count: number): LiveList => ({
  phase: 'updated',
  updatedAtMs: 85_000,
  sections: ['topic'],
  items: Array.from(
    { length: count },
    (_, i) =>
      ({
        id: `T${i}`,
        section: 'topic',
        text: ['Seed swap venue', 'Bench bookings', 'Compost order timing'][i],
        state: 'open',
        current: i === count - 1,
        addedAtMs: 10_000 * (i + 1),
        changedAtMs: 10_000 * (i + 1),
        citations: [],
      }) as ListItem,
  ),
});

const cue = (id: string, question: string, source: Segment) => ({
  id,
  kind: 'Owner',
  question,
  evidence: source.text,
  sourceId: source.id,
  remainingMs: 18_000,
  totalMs: 18_000,
  held: false,
  resolvedBy: null,
  note: null,
  aboutFocus: false,
});

/** Where the parts that must keep still sit on the page. */
const positions = (page: Page) =>
  page.evaluate(() => {
    const top = (selector: string) =>
      Math.round(document.querySelector(selector)!.getBoundingClientRect().y);
    return {
      list: top('.live-list'),
      notes: top('.editor-section'),
      footnote: top('.companion-footnote'),
    };
  });

// 1180px is narrow enough that the Cue processing buttons wrap under the
// model's name, as they do at 1320px with some fonts.
for (const width of [1320, 1180, 390]) {
  test(`at ${width}px a cue arriving, being replaced and going moves neither the notes nor the live list`, async ({
    page,
  }) => {
    await openLiveSession(page, width);
    const transcript = Array.from({ length: 6 }, (_, i) => line(i));
    await page.evaluate(
      ({ lines, list }) =>
        window.liveTest.publish({
          transcript: lines,
          elapsedMs: 90_000,
          liveList: list,
        }),
      { lines: transcript, list: topics(2) },
    );
    const cues = page.getByRole('complementary', {
      name: 'Question companion',
    });
    await expect(cues).toContainText('A little room to think.');
    await expect(cues).toContainText('Bench bookings');
    // Wait for web fonts (notably IBM Plex Mono on the Cue processing status)
    // so a late font swap cannot wrap the header between baseline and assertion.
    await page.evaluate(() => document.fonts.ready);
    const before = await positions(page);

    await page.evaluate(
      (next) => window.liveTest.setCue(next),
      cue('live:a', 'Who is ordering the shade cloth?', transcript[5]),
    );
    await expect(
      cues.getByRole('region', { name: 'Suggested question' }),
    ).toContainText('Who is ordering the shade cloth?');
    expect(await positions(page)).toEqual(before);

    // A longer cue with a longer source takes the same place.
    await page.evaluate(
      (next) => window.liveTest.setCue(next),
      cue(
        'live:b',
        'Should the volunteer rota cover the long weekend too, or only weekdays through the end of the month?',
        transcript[4],
      ),
    );
    await expect(cues).toContainText('cover the long weekend too');
    expect(await positions(page)).toEqual(before);

    await page.evaluate(() => window.liveTest.setCue(null));
    await expect(cues).toContainText('A little room to think.');
    expect(await positions(page)).toEqual(before);

    // Pausing cues swaps the waiting words and drops the footnote, but the
    // list and the notes stay where they were.
    await page.getByRole('button', { name: 'Pause cues', exact: true }).click();
    await expect(cues).toContainText('Cues are paused.');
    await expect(cues.locator('.companion-footnote')).toHaveCount(0);
    const paused = await page.evaluate(() => ({
      list: Math.round(
        document.querySelector('.live-list')!.getBoundingClientRect().y,
      ),
      notes: Math.round(
        document.querySelector('.editor-section')!.getBoundingClientRect().y,
      ),
    }));
    // At 390px the header's paused line is two lines long; room for both
    // is kept, so nothing below the header moves either.
    expect(paused).toEqual({ list: before.list, notes: before.notes });

    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(width);
  });
}

test('at 390px Pause cues stays under the pointer, so Resume is where Pause was', async ({
  page,
}) => {
  await openLiveSession(page, 390);
  const pause = page.getByRole('button', { name: 'Pause cues', exact: true });
  await expect(pause).toBeVisible();
  await page.evaluate(() => document.fonts.ready);
  const at = (await pause.boundingBox())!;
  await pause.click();
  const resume = page.getByRole('button', {
    name: 'Resume cues',
    exact: true,
  });
  await expect(resume).toBeVisible();
  const after = (await resume.boundingBox())!;
  expect(Math.round(after.y)).toBe(Math.round(at.y));
  expect(Math.round(after.x)).toBe(Math.round(at.x));
});
