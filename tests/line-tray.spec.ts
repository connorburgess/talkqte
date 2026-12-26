// Lines from several meetings: search results added to a tray in Meetings and
// read in date order. In this window's memory only. Fictional meetings; no
// capture, provider or network request.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type { KeptMeeting } from '../src/lib/meetingHistory';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const APRIL = 'Quayside hall · first visit';
const MAY = 'Quayside hall · terms';
const JUNE = 'Quayside hall · sign-off';
const FIRST = 'Fictional: they want a deposit of two hundred.';
const SECOND = 'The deposit is now three hundred, back within ten days.';
const THIRD = 'Fictional: we agreed the deposit comes off the last invoice.';
const WORDS = [FIRST, SECOND, THIRD];

type Saved = Omit<KeptMeeting, 'id' | 'revision'>;
const meeting = (
  title: string,
  startedAtMs: number,
  more: Partial<KeptMeeting>,
): Saved => ({
  title,
  startedAtMs,
  durationMs: 1_800_000,
  sources: 'both',
  notes: '',
  cues: [],
  transcript: [],
  ...more,
});
const chat = (index: number) => ({
  atMs: 1_000 + index * 9_000,
  label: 'you' as const,
  text: `Fictional remark ${index + 1} about the chairs.`,
});

const MEETINGS = [
  meeting(APRIL, Date.UTC(2026, 3, 14, 9), {
    speakerNames: { 0: 'Oona' },
    transcript: [
      ...Array.from({ length: 20 }, (_, index) => chat(index)),
      { atMs: 362_000, label: 'them', speakerId: 0, text: FIRST },
    ],
  }),
  meeting(MAY, Date.UTC(2026, 4, 12, 9), {
    notes: `Bring the floor plan.\n- ${SECOND}\n- Ask about parking.`,
  }),
  meeting(JUNE, Date.UTC(2026, 5, 9, 9), {
    transcript: [chat(0), { atMs: 65_000, label: 'you', text: THIRD }],
  }),
];

declare global {
  interface Window {
    sentToNative: string[];
  }
}

async function open(page: Page, saved: Saved[] = MEETINGS) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.addInitScript((meetings) => {
    Object.assign(window, {
      standInMeetings: meetings,
      standInAutoPriorContext: false,
    });
  }, saved);
  await standIn(page);
  await page.evaluate(() => {
    const native = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (name: string, args?: unknown, options?: unknown) => unknown;
        };
      }
    ).__TAURI_INTERNALS__;
    const { invoke } = native;
    window.sentToNative = [];
    native.invoke = (name, args, options) => {
      window.sentToNative.push(JSON.stringify([name, args ?? null]));
      return invoke(name, args, options);
    };
  });
  await meetingsPage(page);
}

const meetingsPage = (page: Page) =>
  page.getByRole('button', { name: 'Meetings', exact: true }).first().click();
const search = (page: Page, words: string) =>
  page.getByRole('searchbox', { name: 'Search meetings' }).fill(words);
const found = (page: Page, title: string) =>
  page.getByRole('list', { name: `Found in ${title}` });
const action = (page: Page, title: string) =>
  found(page, title).locator('.history-hit-tray');
const tray = (page: Page) => page.getByRole('region', { name: /^Tray/ });
const rows = (page: Page) => tray(page).getByRole('listitem');
const texts = (page: Page) => tray(page).locator('.history-hit-text');
const said = (page: Page) => tray(page).getByRole('status').locator('p');

/** Waits out the half second in which a press in one place is one press. */
const pause = (page: Page) => page.waitForTimeout(550);

async function add(page: Page, title: string) {
  await action(page, title).click();
  await expect(action(page, title)).toHaveText('Take off tray');
  await pause(page);
}

/** One line from each call, added in another order than their dates. */
async function addThree(page: Page) {
  await search(page, 'deposit');
  for (const title of [JUNE, APRIL, MAY]) await add(page, title);
  await expect(texts(page)).toHaveText(WORDS);
  await expect(texts(page).first()).toBeVisible();
}

const shot = async (page: Page, name: string) => {
  if (!process.env.TRAY_SHOTS) return;
  await page.evaluate(() => window.scrollTo(0, 0));
  await page.screenshot({
    path: `${process.env.TRAY_SHOTS}/${name}-${test.info().project.name}.png`,
    fullPage: true,
  });
};

for (const width of [390, 1320])
  test(`three lines from three calls read in date order at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page);
    await expect(tray(page)).toHaveCount(0);
    await search(page, 'deposit');
    await expect(action(page, JUNE)).toHaveText('Add to tray');
    await expect(tray(page)).toHaveCount(0);
    await shot(page, `before-${width}`);
    await addThree(page);

    await expect(
      tray(page).getByRole('heading', { name: 'Tray (3)' }),
    ).toBeVisible();
    await expect(tray(page)).toContainText(
      'The tray isn’t saved. Quitting TalkQTE empties it.',
    );
    await expect(rows(page).nth(0)).toContainText(APRIL);
    await expect(rows(page).nth(0)).toContainText('Apr 14, 2026');
    await expect(rows(page).nth(0)).toContainText('Oona');
    await expect(rows(page).nth(0)).toContainText('6:02');
    await expect(rows(page).nth(1)).toContainText(MAY);
    await expect(rows(page).nth(1)).toContainText('Your notes');
    await expect(rows(page).nth(2)).toContainText(JUNE);
    await expect(rows(page).nth(2)).toContainText('You');
    // Nothing here asks, or says that it will.
    await expect(tray(page).getByRole('textbox')).toHaveCount(0);

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - innerWidth,
      ),
    ).toBeLessThanOrEqual(0);
    expect(
      (await new AxeBuilder({ page }).include('.history').analyze()).violations,
    ).toEqual([]);
    if (width === 390)
      for (const target of [
        action(page, APRIL),
        rows(page).first().getByRole('button').last(),
        tray(page).getByRole('button', { name: 'Empty tray' }),
      ])
        expect((await target.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    await shot(page, `three-${width}`);

    await tray(page).getByRole('button', { name: 'Hide lines' }).click();
    await expect(rows(page)).toHaveCount(0);
    await shot(page, `hidden-${width}`);
    await tray(page).getByRole('button', { name: 'Show lines' }).click();
    await expect(rows(page)).toHaveCount(3);
  });

for (const width of [390, 1320])
  test(`an edited line and a deleted meeting's line leave, each said once, and the third stays, at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page);
    await addThree(page);
    // One change each, both before the tray is on screen again.
    await rows(page).nth(2).getByRole('button').first().click();
    await expect(page.locator('.transcript-line.is-cited')).toHaveText(THIRD);
    await page.evaluate(
      async ([april, may]) => {
        const history = window.historyTest;
        await history.changeLine(april, 20, { text: 'Fictional: changed.' });
        const { id } = history.meetings().find((m) => m.title === may)!;
        await history.deleteExternal(id);
      },
      [APRIL, MAY],
    );
    await page.getByRole('button', { name: 'Back to tray' }).click();
    await expect(texts(page)).toHaveText([THIRD]);
    await expect(said(page)).toHaveText(
      'A line left the tray because it changed in its meeting. A line left the tray because its meeting was deleted.',
    );
    await expect(rows(page).getByRole('button').first()).toBeFocused();
    await shot(page, `left-${width}`);

    // Said once: not again on the next visit.
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await meetingsPage(page);
    await expect(texts(page)).toHaveText([THIRD]);
    await expect(texts(page).first()).toBeVisible();
    await expect(said(page)).toHaveCount(0);
  });

test('a change while the tray is on screen shows no old word at any time', async ({
  page,
}) => {
  await open(page);
  await addThree(page);
  await rows(page).nth(0).getByRole('button').first().focus();
  await page.evaluate(async (april) => {
    window.historyTest.holdNextOpen();
    await window.historyTest.changeLine(april, 20, {
      text: 'Fictional: they want nothing.',
    });
  }, APRIL);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.openHeld()))
    .toBe(true);
  // Being read again: the rows keep their room and hold their words back.
  for (const text of WORDS)
    await expect(tray(page).getByText(text)).toBeHidden();
  await expect(tray(page).getByText(APRIL)).toBeHidden();
  await expect(
    tray(page).getByRole('button', { name: 'Take off tray', exact: true }),
  ).toHaveCount(3);
  await shot(page, 'checking-1320');
  await page.evaluate(() => window.historyTest.releaseOpen());
  await expect(texts(page)).toHaveText([SECOND, THIRD]);
  await expect(texts(page).first()).toBeVisible();
  await expect(said(page)).toHaveText(
    'A line left the tray because it changed in its meeting.',
  );
  await expect(rows(page).nth(0).getByRole('button').first()).toBeFocused();
});

test('a line that cannot be read is not called deleted, and the last one leaves only the sentence', async ({
  page,
}) => {
  await open(page);
  await search(page, 'deposit');
  await add(page, APRIL);
  await page.evaluate(async (april) => {
    window.historyTest.setMeetingUnreadable(april, true);
    await window.historyTest.changeLine(april, 0, {});
  }, APRIL);
  await expect(said(page)).toHaveText(
    'A line left the tray because its meeting couldn’t be read.',
  );
  await expect(rows(page)).toHaveCount(0);
  await expect(tray(page)).not.toContainText('deleted');
  await expect(tray(page)).not.toContainText(APRIL);
  await shot(page, 'unreadable-1320');
  await tray(page).getByRole('button', { name: 'Dismiss' }).click();
  await expect(tray(page)).toHaveCount(0);
  await expect(
    page.getByRole('searchbox', { name: 'Search meetings' }),
  ).toBeFocused();
});

test('names and titles are read again, and a line that only moved stays and opens where it is', async ({
  page,
}) => {
  await open(page);
  await addThree(page);
  await page.evaluate(async (april) => {
    await window.historyTest.insertLine(april, 0, {
      atMs: 500,
      label: 'you',
      text: 'Fictional: hello.',
    });
  }, APRIL);
  await expect(texts(page)).toHaveText(WORDS);
  await rows(page).nth(0).getByRole('button').first().click();
  await expect(page.locator('.transcript-line.is-cited')).toHaveText(FIRST);
  await expect(page.locator('.transcript-line.is-cited')).toBeFocused();

  // Renamed on the meeting's own page, which Rust does not announce.
  await page.getByRole('button', { name: 'Rename', exact: true }).click();
  await page.getByRole('textbox', { name: 'Title' }).fill('Quayside, visit');
  await page.keyboard.press('Enter');
  await expect(
    page.getByRole('heading', { level: 1, name: 'Quayside, visit' }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Back to tray' }).click();
  await expect(rows(page).nth(0)).toContainText('Quayside, visit');
  await expect(rows(page).nth(0).getByRole('button').first()).toBeFocused();
  await expect(said(page)).toHaveCount(0);
});

test('an edit of the notes in Meetings takes only the line it changed', async ({
  page,
}) => {
  const notes = '## Decisions\n\n- Pay the deposit on Monday.\n- Hire a van.';
  await open(page, [
    meeting('Lantern stall', Date.UTC(2026, 6, 1, 9), { meetingNotes: notes }),
  ]);
  await search(page, 'deposit');
  await add(page, 'Lantern stall');
  await search(page, 'van');
  await add(page, 'Lantern stall');
  await expect(texts(page)).toHaveText([
    'Pay the deposit on Monday.',
    'Hire a van.',
  ]);
  await rows(page).nth(0).getByRole('button').first().click();
  await expect(page.locator('.is-cited-note-line')).toHaveText(
    'Pay the deposit on Monday.',
  );
  await page.getByRole('button', { name: 'Edit meeting notes' }).click();
  await page
    .getByRole('textbox', { name: /meeting notes/i })
    .fill('## Decisions\n\n- Pay nothing yet.\n- Bring rope.\n- Hire a van.');
  await page.getByRole('button', { name: 'Save edit' }).click();
  await expect(page.getByText('Pay nothing yet.')).toBeVisible();
  await page.getByRole('button', { name: 'Back to tray' }).click();
  await expect(texts(page)).toHaveText(['Hire a van.']);
  await expect(said(page)).toHaveText(
    'A line left the tray because it changed in its meeting.',
  );
});

test('a result that is out of date adds nothing', async ({ page }) => {
  await open(page);
  await search(page, 'deposit');
  await expect(action(page, APRIL)).toBeVisible();
  await page.evaluate(
    (april) =>
      window.historyTest.changeLine(april, 20, { text: 'No deposit.' }, true),
    APRIL,
  );
  await action(page, APRIL).click();
  await expect(page.getByRole('alert')).toHaveText(
    `“${APRIL}” changed after this search, so the line was not added. These results are up to date.`,
  );
  await expect(tray(page)).toHaveCount(0);
  await pause(page);
  await add(page, APRIL);
  await expect(texts(page)).toHaveText(['No deposit.']);
});

test('a line that changed just before it is opened leaves instead', async ({
  page,
}) => {
  await open(page);
  await addThree(page);
  await page.evaluate(
    (april) =>
      window.historyTest.changeLine(april, 20, { text: 'Changed.' }, true),
    APRIL,
  );
  await rows(page).nth(0).getByRole('button').first().click();
  await expect(texts(page)).toHaveText([SECOND, THIRD]);
  await expect(said(page)).toHaveText(
    'A line left the tray because it changed in its meeting.',
  );
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('one press adds one line: double clicks, slow reads and repeated keys', async ({
  page,
}) => {
  await open(page);
  await search(page, 'deposit');
  await action(page, JUNE).dblclick();
  await expect(rows(page)).toHaveCount(1);
  await pause(page);
  await expect(action(page, JUNE)).toHaveText('Take off tray');

  // The second click comes long after the first, but is the same double click.
  await page.evaluate(() => window.historyTest.holdNextOpen());
  await action(page, APRIL).click();
  await expect
    .poll(() => page.evaluate(() => window.historyTest.openHeld()))
    .toBe(true);
  await pause(page);
  await action(page, APRIL).click({ clickCount: 2 });
  await page.evaluate(() => window.historyTest.releaseOpen());
  await expect(texts(page)).toHaveText([FIRST, THIRD]);
  await pause(page);
  await expect(texts(page)).toHaveText([FIRST, THIRD]);

  await action(page, MAY).focus();
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await page.keyboard.press('Enter');
  await expect(texts(page)).toHaveText(WORDS);
  await pause(page);
  await expect(texts(page)).toHaveText(WORDS);
  await expect(action(page, MAY)).toBeFocused();

  // Taking one off puts the next under the pointer; it stays.
  await rows(page).nth(0).getByRole('button').last().dblclick();
  await pause(page);
  await expect(texts(page)).toHaveText([SECOND, THIRD]);
  await rows(page).nth(0).getByRole('button').last().focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Enter');
  await pause(page);
  await expect(texts(page)).toHaveText([THIRD]);
  await expect(rows(page).nth(0).getByRole('button').last()).toBeFocused();
});

test('a held arrow key still scrolls from the buttons of the tray', async ({
  page,
}) => {
  await open(page);
  await search(page, 'deposit');
  await add(page, APRIL);
  await page.evaluate(() => {
    window.addEventListener('keydown', (event) => {
      if (event.repeat && event.defaultPrevented)
        document.body.dataset.stopped = event.key;
    });
  });
  for (const button of [
    action(page, APRIL),
    rows(page)
      .first()
      .getByRole('button', { name: /^Take off tray/ }),
  ]) {
    await button.focus();
    await page.keyboard.down('ArrowDown');
    await page.keyboard.down('ArrowDown');
    await page.keyboard.up('ArrowDown');
    await expect(button).toBeFocused();
  }
  await expect(page.locator('body')).not.toHaveAttribute('data-stopped');
});

test('the same line is one line, whatever search found it, and its result takes it off', async ({
  page,
}) => {
  await open(page);
  await search(page, 'deposit');
  await add(page, JUNE);
  await search(page, 'last invoice');
  await expect(action(page, JUNE)).toHaveText('Take off tray');
  await action(page, JUNE).click();
  await expect(action(page, JUNE)).toHaveText('Add to tray');
  await expect(tray(page)).toHaveCount(0);
  // Names of a meeting, folder or person are not lines.
  await search(page, 'quayside');
  await expect(found(page, JUNE)).toBeVisible();
  await expect(action(page, JUNE)).toHaveCount(0);
  await search(page, 'oona');
  await expect(found(page, APRIL)).toBeVisible();
  await expect(action(page, APRIL)).toHaveCount(0);
});

for (const width of [390, 1320])
  test(`the tray says when it is full, and one action empties it, at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    const titles = Array.from(
      { length: 13 },
      (_, index) => `Fictional call ${String(index + 1).padStart(2, '0')}`,
    );
    await open(
      page,
      titles.map((title, index) =>
        meeting(title, Date.UTC(2026, 0, 1 + index, 9), {
          transcript: [
            { atMs: 5_000, label: 'you', text: `Deposit note ${index + 1}.` },
          ],
        }),
      ),
    );
    await search(page, 'deposit');
    for (const title of titles.slice(0, 12)) {
      const button = action(page, title);
      await button.scrollIntoViewIfNeeded();
      const top = (await button.boundingBox())!.y;
      await button.click();
      await expect(button).toHaveText('Take off tray');
      // The pressed line keeps its place while the tray grows above it.
      if ((await page.evaluate(() => window.scrollY)) > 0)
        expect(Math.abs((await button.boundingBox())!.y - top)).toBeLessThan(2);
      await pause(page);
    }
    await expect(rows(page)).toHaveCount(12);
    await expect(tray(page)).toContainText(
      'The tray is full: 12 lines is the most it holds.',
    );
    await action(page, titles[12]).click();
    await expect(found(page, titles[12])).toContainText(
      'The tray holds 12 lines, the most it can. Take one off to add this one.',
    );
    await expect(rows(page)).toHaveCount(12);
    await shot(page, `full-${width}`);
    await pause(page);
    await rows(page).first().getByRole('button').last().click();
    await expect(rows(page)).toHaveCount(11);
    await expect(found(page, titles[12])).not.toContainText('the most it can');

    // Empty tray can scroll to where Take off was just pressed.
    await pause(page);
    await tray(page).getByRole('button', { name: 'Empty tray' }).click();
    await expect(tray(page)).toHaveCount(0);
    await expect(action(page, titles[1])).toHaveText('Add to tray');
    await expect(
      page.getByRole('searchbox', { name: 'Search meetings' }),
    ).toBeFocused();
  });

test('the tray is in memory only: kept between pages, gone after a quit, and its words go nowhere', async ({
  page,
}) => {
  await open(page);
  await addThree(page);
  await page
    .getByRole('button', { name: 'Notebook', exact: true })
    .first()
    .click();
  await meetingsPage(page);
  await expect(texts(page)).toHaveText(WORDS);
  await expect(texts(page).first()).toBeVisible();

  const sent = await page.evaluate(() => window.sentToNative);
  const kept = await page.evaluate(() =>
    JSON.stringify([{ ...localStorage }, { ...sessionStorage }]),
  );
  for (const words of WORDS) {
    expect(sent.filter((entry) => entry.includes(words))).toEqual([]);
    expect(kept).not.toContain(words);
  }
  // Adding and reading again are reads by ID, and nothing else.
  expect(
    [...new Set(sent.map((entry) => JSON.parse(entry)[0] as string))].filter(
      (name) => /tray|save|write|ask|export|choice/.test(name),
    ),
  ).toEqual([]);

  await page.reload();
  await page.waitForFunction(() => !!window.liveTest);
  await meetingsPage(page);
  await search(page, 'deposit');
  await expect(action(page, APRIL)).toHaveText('Add to tray');
  await expect(tray(page)).toHaveCount(0);
});

test('during a live call the tray works as search does', async ({ page }) => {
  await open(page);
  await startLive(page);
  await meetingsPage(page);
  await addThree(page);
  await rows(page).nth(1).getByRole('button').first().click();
  await expect(page.locator('pre .is-found-line')).toHaveText(`- ${SECOND}`);
  await page.getByRole('button', { name: 'Back to tray' }).click();
  await expect(texts(page)).toHaveText(WORDS);
  await shot(page, 'live-1320');
});
