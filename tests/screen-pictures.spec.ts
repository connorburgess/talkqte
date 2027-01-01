import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type { KeptScreen } from '../src/lib/meetingHistory';
import { doubleClickInPlace, holdKey } from './fixtures/held-keys';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-screens';

// Pictures of shared screens in a saved meeting. All are drawn by the stand-in:
// nothing in the app takes one yet.
const title = 'Fictional library refit';
const NO_TEXT = 'No text was read from this picture.';
const screen = (
  n: number,
  atMs: number,
  text: string,
  bytes = 180_000,
): KeptScreen => ({
  id: n.toString(16).padStart(32, '0'),
  atMs,
  text,
  picture:
    n % 5 === 4
      ? { width: 900, height: 1200, bytes }
      : { width: 1600, height: 900, bytes },
});
const id = (n: number) => n.toString(16).padStart(32, '0');
const three = [
  screen(1, 65_000, 'Options A to C\nPhased | Weekend works | Full closure'),
  screen(2, 245_000, 'Timeline: survey 3 March, tender 21 April'),
  screen(3, 725_000, NO_TEXT),
];
const lines = [
  { atMs: 1_000, label: 'you', text: 'Shall we look at the plan?' },
  { atMs: 60_000, label: 'them', text: 'These are the three options.' },
  { atMs: 200_000, label: 'you', text: 'When is the survey?' },
  { atMs: 700_000, label: 'them', text: 'And this is what it costs.' },
  { atMs: 800_000, label: 'you', text: 'Thank you, that is clear.' },
];

async function open(
  page: Page,
  screens: KeptScreen[] = three,
  extra: object = {},
) {
  await page.addInitScript(
    ({ title, lines, screens, extra }) => {
      const win = window as unknown as Record<string, unknown>;
      win.standInAutoPriorContext = false;
      win.standInMeetings = [
        {
          title,
          startedAtMs: Date.UTC(2026, 4, 15, 14),
          durationMs: 1_925_000,
          sources: 'both',
          notes: '',
          transcript: lines,
          cues: [],
          ...(screens.length && { screens }),
          ...extra,
        },
      ];
    },
    { title, lines, screens, extra },
  );
  await standIn(page);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: new RegExp('^' + title) })
    .click();
  await expect(
    page.getByRole('heading', { name: /^Transcript/ }),
  ).toBeVisible();
}
const strip = (page: Page) =>
  page.getByRole('region', { name: /^Shared screens/ });
const inStrip = (page: Page, time: string) =>
  strip(page).getByRole('button', { name: `Shared screen at ${time}` });
const inTranscript = (page: Page) =>
  page.locator('.transcript').getByRole('button', { name: /^Shared screen/ });
const dialog = (page: Page) => page.getByRole('dialog');
const heading = (page: Page) =>
  dialog(page).getByRole('heading', { level: 2, name: /^Shared screen at/ });
const act = (page: Page, name: string) =>
  dialog(page).getByRole('button', { name, exact: true });
/** In the strip and in the transcript alike, once each has come into view. */
const missingOnPage = async (page: Page, missing: number, shown: number) => {
  for (const place of [strip(page), page.locator('.transcript')]) {
    const all = place.locator('.screen-thumb');
    await expect(all).toHaveCount(missing + shown);
    for (const picture of await all.all())
      await picture.evaluate((one) => one.scrollIntoView({ block: 'center' }));
    await expect(all.locator('img')).toHaveCount(shown);
    await expect(all.filter({ hasText: 'Missing' })).toHaveCount(missing);
  }
};
const calls = (page: Page, command: string) =>
  page.evaluate(
    (command) =>
      window.screensTest.calls
        .filter((call) => call.command === command)
        .map(({ args }) => args as { id: string; screen: string }),
    command,
  );
const pause = (page: Page) => page.waitForTimeout(650);
const fits = (page: Page) =>
  page.evaluate(
    () => document.documentElement.scrollWidth <= window.innerWidth,
  );

test('without pictures there is no strip and nothing in the transcript', async ({
  page,
}) => {
  const { picture: _, ...plain } = three[0];
  await open(page, [plain]);
  await expect(
    page.getByRole('heading', { name: 'Text from shared screens (1)' }),
  ).toBeVisible();
  await expect(strip(page)).toHaveCount(0);
  await expect(page.locator('.screen-thumb')).toHaveCount(0);
  expect(await calls(page, 'kept_screen_picture')).toEqual([]);
});

for (const width of [390, 1320]) {
  test(`each picture is in the strip and at its moment at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await open(page);
    await expect(strip(page).getByRole('heading')).toHaveText(
      'Shared screens (3)',
    );
    await expect(strip(page).locator('time')).toHaveText([
      '1:05',
      '4:05',
      '12:05',
    ]);
    // Above the transcript, in the order they were shown.
    const above = await page.evaluate(() => {
      const strip = document.querySelector('.screen-strip')!;
      const transcript = document.querySelector('#saved-meeting-transcript')!;
      return !!(strip.compareDocumentPosition(transcript) & 4);
    });
    expect(above).toBe(true);
    // Each after the words that were being said.
    const order = await page
      .locator('.transcript')
      .evaluate((element) =>
        [...element.children].map((child) =>
          child.matches('.transcript-screens')
            ? `[${child.textContent}]`
            : child.querySelector('.transcript-line')!.textContent,
        ),
      );
    expect(order).toEqual([
      lines[0].text,
      lines[1].text,
      '[1:05]',
      lines[2].text,
      '[4:05]',
      lines[3].text,
      '[12:05]',
      lines[4].text,
    ]);
    // Each is made as it comes near.
    for (const button of await strip(page).getByRole('button').all()) {
      await button.scrollIntoViewIfNeeded();
      await expect(button.locator('img')).toBeVisible();
    }
    for (const image of await strip(page).locator('img').all())
      expect(
        await image.evaluate((img: HTMLImageElement) =>
          img.decode().then(() => img.naturalHeight),
        ),
      ).toBeGreaterThan(90);
    expect(await fits(page)).toBe(true);
    const found = await new AxeBuilder({ page }).analyze();
    expect(found.violations).toEqual([]);
  });
}

test('a search or a speaker shows lines only, and the strip stays', async ({
  page,
}) => {
  await open(page);
  await expect(inTranscript(page)).toHaveCount(3);
  await page
    .getByRole('searchbox', { name: /transcript/i })
    .or(page.getByPlaceholder(/transcript/i))
    .first()
    .fill('survey');
  await expect(inTranscript(page)).toHaveCount(0);
  await expect(strip(page).getByRole('button')).toHaveCount(3);
});

test('a picture in a later part stands in that part', async ({ page }) => {
  await open(page, three, {
    gaps: [{ atMs: 210_000, untilMs: 210_000 }],
  });
  const gapFirst = await page.evaluate(() => {
    const gap = document.querySelector('.transcript-gap')!;
    return [...document.querySelectorAll('.transcript-screens')].map(
      (group) => !!(gap.compareDocumentPosition(group) & 4),
    );
  });
  expect(gapFirst).toEqual([false, true, true]);
});

for (const width of [390, 820, 1320]) {
  test(`a click shows the full picture with its text at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 800 });
    await open(page);
    await inStrip(page, '1:05').click();
    await expect(heading(page)).toHaveText('Shared screen at 1:05');
    await expect(heading(page)).toBeFocused();
    const image = dialog(page).getByRole('img', {
      name: 'Shared screen at 1:05. Its text follows.',
    });
    await expect(image).toBeVisible();
    expect(
      await image.evaluate((img: HTMLImageElement) => img.naturalWidth),
    ).toBe(1600);
    const text = dialog(page).getByRole('region', {
      name: 'Text on this screen',
    });
    await expect(text).toContainText('Phased | Weekend works | Full closure');
    const [picture, words] = [
      (await image.boundingBox())!,
      (await text.boundingBox())!,
    ];
    if (width > 760)
      expect(words.x).toBeGreaterThanOrEqual(picture.x + picture.width);
    else expect(words.y).toBeGreaterThanOrEqual(picture.y + picture.height);
    // Not stretched.
    expect(picture.width / picture.height).toBeCloseTo(16 / 9, 1);
    for (const button of await dialog(page).getByRole('button').all()) {
      const box = (await button.boundingBox())!;
      expect(box.height).toBeGreaterThanOrEqual(44);
      expect(box.x + box.width).toBeLessThanOrEqual(width);
    }
    const found = await new AxeBuilder({ page }).analyze();
    expect(found.violations).toEqual([]);
  });
}

for (const width of [390, 1320])
  test(`the buttons stay where they are from one picture to the next at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    // Every fifth, from the fourth, is a tall one. Texts differ too.
    const all = [
      screen(1, 65_000, 'Budget'),
      screen(4, 130_000, 'Options A to C\n'.repeat(60)),
      screen(6, 195_000, NO_TEXT),
      screen(9, 260_000, 'Survey'),
    ];
    await open(page, all);
    await inStrip(page, '1:05').click();
    const frame = dialog(page).locator('.screen-dialog-picture');
    const buttons = [
      'Previous shared screen',
      'Next shared screen',
      'Remove…',
      'Save picture…',
      'Close shared screen',
    ];
    const places = () =>
      Promise.all(buttons.map((name) => act(page, name).boundingBox()));
    let first: Awaited<ReturnType<typeof places>> | undefined;
    for (const [n, { picture: size }] of all.entries()) {
      if (n) await act(page, 'Next shared screen').click();
      // Also while it opens, not only once it is there.
      const opening = await places();
      const image = dialog(page).getByRole('img');
      await expect(image).toHaveAttribute('width', String(size!.width));
      first ??= await places();
      expect(opening).toEqual(first);
      expect(await places()).toEqual(first);
      // The whole of it, neither cut nor stretched.
      const [outer, inner] = [
        (await frame.boundingBox())!,
        (await image.boundingBox())!,
      ];
      expect(inner.x).toBeGreaterThanOrEqual(outer.x - 0.5);
      expect(inner.y).toBeGreaterThanOrEqual(outer.y - 0.5);
      expect(inner.x + inner.width).toBeLessThanOrEqual(
        outer.x + outer.width + 0.5,
      );
      expect(inner.y + inner.height).toBeLessThanOrEqual(
        outer.y + outer.height + 0.5,
      );
      expect(
        Math.abs(
          (inner.width / inner.height) * (size!.height / size!.width) - 1,
        ),
      ).toBeLessThan(0.03);
    }
    // A long text scrolls beside or under the picture.
    await act(page, 'Previous shared screen').click();
    await act(page, 'Previous shared screen').click();
    await expect(heading(page)).toHaveText('Shared screen at 2:10');
    const text = dialog(page).getByRole('region', {
      name: 'Text on this screen',
    });
    expect(
      await text.evaluate((node) => node.scrollHeight > node.clientHeight),
    ).toBe(true);
    expect(await fits(page)).toBe(true);
  });

test.describe('on a touch screen', () => {
  test.use({ hasTouch: true });
  for (const width of [390, 1320])
    test(`the buttons stay where they are when the page says what happened at ${width}px`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 880 });
      await open(page);
      await inStrip(page, '1:05').tap();
      await expect(dialog(page).getByRole('img')).toBeVisible();
      await pause(page);
      const buttons = [
        'Previous shared screen',
        'Next shared screen',
        'Remove…',
        'Save picture…',
        'Close shared screen',
      ];
      const places = () =>
        Promise.all(buttons.map((name) => act(page, name).boundingBox()));
      const frame = () =>
        dialog(page).locator('.screen-dialog-picture').boundingBox();
      const status = dialog(page).getByRole('status');
      const [first, picture] = [await places(), await frame()];
      await expect(status).toHaveText('1 of 3');

      await act(page, 'Save picture…').tap();
      await expect(status).toHaveText('Picture saved.');
      await expect(status).toBeInViewport({ ratio: 1 });
      expect(await places()).toEqual(first);
      expect(await frame()).toEqual(picture);
      // The line clears on the next picture, and they are still there.
      await pause(page);
      await act(page, 'Next shared screen').tap();
      await expect(status).toHaveText('2 of 3');
      expect(await places()).toEqual(first);

      await pause(page);
      await act(page, 'Remove…').tap();
      await pause(page);
      await act(page, 'Remove').tap();
      await expect(status).toHaveText('Screen at 4:05 removed.');
      await expect(status).toBeInViewport({ ratio: 1 });
      await expect(heading(page)).toHaveText('Shared screen at 12:05');
      expect(await places()).toEqual(first);
      expect(await frame()).toEqual(picture);
      expect(await fits(page)).toBe(true);
    });
});

test('the keyboard goes through the strip, the pictures and back', async ({
  page,
}) => {
  await open(page);
  // One stop for Tab.
  await inStrip(page, '1:05').focus();
  await page.keyboard.press('ArrowRight');
  await expect(inStrip(page, '4:05')).toBeFocused();
  await page.keyboard.press('End');
  await expect(inStrip(page, '12:05')).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect(inStrip(page, '12:05')).toBeFocused();
  await page.keyboard.press('Home');
  await expect(strip(page).locator('button[tabindex="0"]')).toHaveCount(1);
  await expect(inStrip(page, '1:05')).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(heading(page)).toHaveText('Shared screen at 1:05');
  await expect(act(page, 'Previous shared screen')).toHaveAttribute(
    'aria-disabled',
    'true',
  );
  await page.keyboard.press('ArrowLeft');
  await expect(heading(page)).toHaveText('Shared screen at 1:05');
  await page.keyboard.press('ArrowRight');
  await expect(heading(page)).toHaveText('Shared screen at 4:05');
  await expect(dialog(page).getByRole('status')).toHaveText('2 of 3');
  await pause(page);
  await act(page, 'Next shared screen').press('Enter');
  await expect(heading(page)).toHaveText('Shared screen at 12:05');
  await expect(
    dialog(page).getByRole('img', {
      name: 'Shared screen at 12:05. No text was read from it.',
    }),
  ).toBeVisible();
  await expect(act(page, 'Next shared screen')).toHaveAttribute(
    'aria-disabled',
    'true',
  );
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);
  // Where the person got to.
  await expect(inStrip(page, '12:05')).toBeFocused();
  // From the transcript, back to the transcript.
  await inTranscript(page).nth(1).focus();
  await pause(page);
  await page.keyboard.press('Enter');
  await expect(heading(page)).toHaveText('Shared screen at 4:05');
  await act(page, 'Close shared screen').click();
  await expect(inTranscript(page).nth(1)).toBeFocused();
});

for (const [name, opens, closes] of [
  ['the picture', 'Shared screen at 1:05', 'Close shared screen'],
  ['the export', 'Export Markdown…', 'Close export preview'],
  ['the export by Cancel', 'Export Markdown…', 'Cancel'],
] as const)
  test(`a double click that closes ${name} presses nothing on the page behind it`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 880 });
    // The last has no picture, so its row's Remove acts at once.
    const { picture: _, ...plain } = screen(4, 800_000, 'Fictional notes');
    await open(page, [...three, plain]);
    await page.getByRole('button', { name: 'Show text' }).click();
    // The page scrolls, and the next button can land where this one was: a
    // press there this soon would be taken for the second of a double click.
    await pause(page);
    await page.getByRole('button', { name: opens }).first().click();
    const close = act(page, closes);
    await expect(close).toBeVisible();
    await pause(page);
    // That Remove is put exactly behind it.
    await close.scrollIntoViewIfNeeded();
    const box = (await close.boundingBox())!;
    const [x, y] = [box.x + box.width / 2 - 22, box.y + box.height / 2 - 22];
    const behind = page.locator('.shared-screens [data-screen] button').last();
    await behind.evaluate(
      (button, [x, y]) =>
        Object.assign(button.style, {
          position: 'fixed',
          left: `${x}px`,
          top: `${y}px`,
        }),
      [x, y],
    );
    await doubleClickInPlace(page, close);
    await expect(dialog(page)).toHaveCount(0);
    await pause(page);
    expect(await calls(page, 'remove_kept_screens')).toEqual([]);
    // A press of its own there still counts.
    await behind.click();
    await expect
      .poll(async () => (await calls(page, 'remove_kept_screens')).length)
      .toBe(1);
  });

for (const [how, press] of [
  ['held', (page: Page) => holdKey(page)],
  [
    'pressed twice',
    async (page: Page) => {
      await page.keyboard.press('Enter');
      await page.waitForTimeout(150);
      await page.keyboard.press('Enter');
    },
  ],
] as const)
  test(`Enter ${how} on Close does not open the picture again`, async ({
    page,
  }) => {
    await open(page);
    for (const from of [inStrip(page, '4:05'), inTranscript(page).nth(1)]) {
      await from.focus();
      await pause(page);
      await page.keyboard.press('Enter');
      await expect(heading(page)).toBeFocused();
      await pause(page);
      await act(page, 'Close shared screen').focus();
      await press(page);
      await pause(page);
      await expect(dialog(page)).toHaveCount(0);
      await expect(from).toBeFocused();
    }
    // A press of its own opens it.
    await page.keyboard.press('Enter');
    await expect(heading(page)).toBeVisible();
  });

test('Save picture asks for one picture and says how it went', async ({
  page,
}) => {
  await open(page);
  await inStrip(page, '4:05').click();
  await expect(dialog(page).getByRole('img')).toBeVisible();
  await pause(page);
  const status = dialog(page).getByRole('status');
  await act(page, 'Save picture…').click();
  await expect(status).toHaveText('Picture saved.');
  const asked = await calls(page, 'save_kept_screen_picture');
  expect(asked.map((call) => call.screen)).toEqual([id(2)]);
  expect(Object.keys(asked[0]).sort()).toEqual(['id', 'screen']);
  // The person closed the save dialog.
  await page.evaluate(() => window.screensTest.saves(false));
  await act(page, 'Save picture…').click();
  await expect(status).toHaveText('2 of 3');
  const refusal = 'Could not save the file. Choose a writable destination.';
  await page.evaluate((text) => window.screensTest.saves(text), refusal);
  await act(page, 'Save picture…').click();
  await expect(dialog(page).getByRole('alert')).toHaveText(refusal);
});

test('removing one asks first, and goes on to the next', async ({ page }) => {
  await open(page);
  await inStrip(page, '4:05').click();
  await expect(dialog(page).getByRole('img')).toBeVisible();
  await pause(page);
  await act(page, 'Remove…').click();
  await expect(act(page, 'Cancel')).toBeFocused();
  // The arrow keys and Escape do not leave the question by accident.
  await page.keyboard.press('ArrowRight');
  await expect(heading(page)).toHaveText('Shared screen at 4:05');
  await page.keyboard.press('Escape');
  await expect(act(page, 'Remove…')).toBeFocused();
  await pause(page);
  await act(page, 'Remove…').click();
  await pause(page);
  await act(page, 'Remove').click();
  await expect(heading(page)).toHaveText('Shared screen at 12:05');
  await expect(heading(page)).toBeFocused();
  await expect(dialog(page).getByRole('status')).toHaveText(
    'Screen at 4:05 removed.',
  );
  expect(
    (await calls(page, 'remove_kept_screens')).map((call) => call.screen),
  ).toEqual([id(2)]);
  await act(page, 'Close shared screen').click();
  // Back in the strip, though the picture opened there is gone.
  await expect(inStrip(page, '12:05')).toBeFocused();
  await expect(strip(page).locator('time')).toHaveText(['1:05', '12:05']);
  await expect(inTranscript(page)).toHaveCount(2);
  await expect(
    page.getByRole('heading', { name: 'Text from shared screens (2)' }),
  ).toBeVisible();
});

test('removing the last one closes the picture and leaves no strip', async ({
  page,
}) => {
  await open(page, [three[0]]);
  await inTranscript(page).click();
  await expect(dialog(page).getByRole('img')).toBeVisible();
  await pause(page);
  await act(page, 'Remove…').click();
  await pause(page);
  await act(page, 'Remove').click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(strip(page)).toHaveCount(0);
  await expect(
    page.getByRole('heading', { name: /^Transcript/ }),
  ).toBeFocused();
});

test('removing the last one from the strip by keyboard goes to the transcript', async ({
  page,
}) => {
  await open(page, [three[0]]);
  await inStrip(page, '1:05').press('Enter');
  await expect(dialog(page).getByRole('img')).toBeVisible();
  await pause(page);
  await act(page, 'Remove…').press('Enter');
  await pause(page);
  await act(page, 'Remove').press('Enter');
  await expect(dialog(page)).toHaveCount(0);
  await expect(
    page.getByRole('heading', { name: /^Transcript/ }),
  ).toBeFocused();
});

test('a removal that stopped halfway says so and can be finished', async ({
  page,
}) => {
  await open(page);
  await inStrip(page, '1:05').click();
  await expect(dialog(page).getByRole('img')).toBeVisible();
  await pause(page);
  await act(page, 'Remove…').click();
  await pause(page);
  await page.evaluate((lost) => {
    window.screensTest.lose(lost);
    window.screensTest.failNext(
      'The picture was deleted, but the rest could not be. Remove it again.',
    );
  }, id(1));
  await act(page, 'Remove').click();
  await expect(dialog(page).getByRole('alert')).toHaveText(
    'Not removed. The picture was deleted, but the rest could not be. Remove it again.',
  );
  await expect(dialog(page)).toContainText(
    'This picture is no longer on this Mac. You can remove what is left of it.',
  );
  await expect(act(page, 'Remove…')).toBeFocused();
  await missingOnPage(page, 1, 2);
  await pause(page);
  await act(page, 'Remove…').click();
  await pause(page);
  await act(page, 'Remove').click();
  await expect(heading(page)).toHaveText('Shared screen at 4:05');
  await missingOnPage(page, 0, 2);
});

test('Remove all that stopped halfway leaves no deleted picture on the page', async ({
  page,
}) => {
  await open(page);
  await missingOnPage(page, 0, 3);
  await page.getByRole('button', { name: 'Show text' }).click();
  await pause(page);
  await page.getByRole('button', { name: 'Remove all…' }).click();
  await pause(page);
  const refusal =
    'Pictures were deleted, but not everything could be. Remove all again.';
  await page.evaluate(
    ({ lost, refusal }) => {
      window.screensTest.lose(...lost);
      window.screensTest.failNext(refusal);
    },
    { lost: [id(1), id(2)], refusal },
  );
  await page.getByRole('button', { name: 'Remove all', exact: true }).click();
  await expect(page.getByRole('alert')).toHaveText(`Not removed. ${refusal}`);
  await missingOnPage(page, 2, 1);
});

test('a missing picture is said in the strip and explained when opened', async ({
  page,
}) => {
  await page.addInitScript((lost) => {
    const wait = setInterval(() => {
      if (!window.screensTest) return;
      clearInterval(wait);
      window.screensTest.lose(lost);
    });
  }, id(2));
  await open(page);
  const gone = strip(page).getByRole('button', {
    name: 'Shared screen at 4:05, picture missing',
  });
  await expect(gone).toContainText('Missing');
  await gone.click();
  await expect(dialog(page)).toContainText(
    'This picture is no longer on this Mac. You can remove what is left of it.',
  );
  // Its text is still there, and only the picture can't be saved.
  await expect(dialog(page)).toContainText('Timeline: survey 3 March');
  await expect(act(page, 'Save picture…')).toHaveAttribute(
    'aria-disabled',
    'true',
  );
  await expect(act(page, 'Remove…')).toHaveAttribute('aria-disabled', 'false');
  const found = await new AxeBuilder({ page }).analyze();
  expect(found.violations).toEqual([]);
});

test('the strip and the transcript share one read of a picture', async ({
  page,
}) => {
  await open(page, [three[0]]);
  await strip(page).scrollIntoViewIfNeeded();
  await inTranscript(page).scrollIntoViewIfNeeded();
  await expect(strip(page).locator('img')).toHaveCount(1);
  await expect(inTranscript(page).locator('img')).toHaveCount(1);
  expect(await calls(page, 'kept_screen_picture')).toHaveLength(1);
});

test('two hundred pictures are read only as they come near, two at a time', async ({
  page,
}) => {
  const many = Array.from({ length: 200 }, (_, n) =>
    screen(n + 1, 20_000 + n * 9_000, `Fictional slide ${n + 1}`),
  );
  const long = Array.from({ length: 200 }, (_, n) => ({
    atMs: 20_000 + n * 9_000,
    label: n % 2 ? 'you' : 'them',
    text: `Fictional remark ${n + 1} about the refit, said at some length.`,
  }));
  await open(page, many, { transcript: long });
  await expect(strip(page).getByRole('button')).toHaveCount(200);
  await expect(strip(page).locator('img').first()).toBeVisible();
  await expect(strip(page)).toContainText(
    'This meeting has as many pictures as it can hold. Later screens have only their text.',
  );
  await page.waitForTimeout(500);
  const early = (await calls(page, 'kept_screen_picture')).length;
  expect(early).toBeLessThan(40);
  // The far end is made first once the person goes there.
  await strip(page).getByRole('button').first().focus();
  await page.keyboard.press('End');
  await expect(strip(page).locator('li:last-child img')).toBeVisible();
  const later = await calls(page, 'kept_screen_picture');
  expect(later.length).toBeLessThan(80);
  // One read serves both places.
  expect(new Set(later.map((call) => call.screen)).size).toBe(later.length);
  expect(
    await page.evaluate(() => window.screensTest.mostAtOnce()),
  ).toBeLessThanOrEqual(2);
  // Each keeps its place before its picture is there.
  const heights = await strip(page)
    .locator('.screen-thumb-picture')
    .evaluateAll((all) => [
      ...new Set(all.map((one) => one.getBoundingClientRect().height)),
    ]);
  expect(heights).toEqual([96]);
});

test('the limit in bytes is said too, and Remove all names the pictures', async ({
  page,
}) => {
  const heavy = Array.from({ length: 120 }, (_, n) =>
    screen(n + 1, 20_000 + n * 9_000, `Slide ${n + 1}`, 500_000),
  );
  await open(page, heavy.slice(1));
  await expect(strip(page)).not.toContainText('as many pictures as it can');
  const page2 = await page.context().newPage();
  await open(page2, heavy);
  await expect(strip(page2)).toContainText('as many pictures as it can hold');
  const text = page2.getByRole('region', { name: /^Text from shared screens/ });
  await text.getByRole('button', { name: 'Show text' }).click();
  await pause(page2);
  await text.getByRole('button', { name: 'Remove all…' }).click();
  await expect(text).toContainText(
    'Remove the text and pictures of all 120 screens from this meeting?',
  );
});

test('with Reduce Motion nothing moves by itself, and it all works', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page);
  await inStrip(page, '1:05').click();
  await expect(dialog(page).getByRole('img')).toBeVisible();
  const moving = await page.evaluate(
    () =>
      document
        .getAnimations()
        .filter((one) => one.effect && (one.effect as KeyframeEffect).target)
        .length,
  );
  expect(moving).toBe(0);
  await page.keyboard.press('ArrowRight');
  await expect(heading(page)).toHaveText('Shared screen at 4:05');
});
