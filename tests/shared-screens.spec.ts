import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type { KeptScreen } from '../src/lib/meetingHistory';
import { doubleClickInPlace, holdKey } from './fixtures/held-keys';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-meeting-qa';
import type {} from './fixtures/native-screens';

// Text from a shared screen, all of it made up. Nothing in the app reads a
// screen: the stand-in is given the text.
const title = 'Fictional library refit';
const screen = (n: number, atMs: number, text: string): KeptScreen => ({
  id: n.toString(16).padStart(32, '0'),
  atMs,
  text,
});
const markup =
  '<img src=x onerror="document.title=\'run\'"> [link](https://example.invalid)';
const three = [
  screen(1, 65_000, 'Options A to C\nPhased | Weekend works | Full closure'),
  screen(2, 245_000, `Timeline: survey 3 March\n${markup}`),
  screen(3, 725_000, `Budget ${'x'.repeat(400)}`),
];
const transcript = [
  { atMs: 1_000, label: 'you', text: 'Shall we look at the plan?' },
  { atMs: 9_000, label: 'them', text: 'The survey date is on the slide.' },
];
type Extra = { screens?: KeptScreen[]; screensSkipped?: boolean };

const section = (page: Page) =>
  page.getByRole('region', { name: /^Text from shared screens/ });
const heading = (page: Page) =>
  section(page).getByRole('heading', { level: 2 });
const rows = (page: Page) => section(page).getByRole('listitem');
const button = (page: Page, name: string | RegExp) =>
  section(page).getByRole('button', { name, exact: typeof name === 'string' });
const removeAt = (page: Page, time: string) =>
  button(page, `Remove screen at ${time}`);
const question = (page: Page) =>
  page.getByRole('textbox', { name: 'Your question' });
const send = (page: Page) =>
  page.getByRole('button', { name: 'Send', exact: true });
const scope = (page: Page) => page.locator('#ask-scope');
/** Past the time in which a second press is taken for the first. */
const pause = (page: Page) => page.waitForTimeout(650);
const removals = (page: Page) =>
  page.evaluate(() =>
    window.screensTest.calls
      .filter(({ command }) => command.startsWith('remove_'))
      .map(({ args }) => (args as { screen: string | null }).screen),
  );
const fits = (page: Page) =>
  page.evaluate(
    () => document.documentElement.scrollWidth <= window.innerWidth,
  );

async function saved(page: Page, extra: Extra = { screens: three }) {
  await page.addInitScript(
    ({ title, transcript, extra }) => {
      const win = window as unknown as Record<string, unknown>;
      win.standInAutoPriorContext = false;
      win.standInMeetings = [
        {
          title,
          startedAtMs: Date.UTC(2026, 4, 15, 14),
          durationMs: 1_925_000,
          sources: 'both',
          notes: '',
          transcript,
          cues: [],
          ...extra,
        },
      ];
    },
    { title, transcript, extra },
  );
  await standIn(page);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await reopen(page);
}
async function reopen(page: Page) {
  await page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: new RegExp('^' + title) })
    .click();
  await expect(
    page.getByRole('heading', { name: /^Transcript/ }),
  ).toBeVisible();
}

async function current(
  page: Page,
  screens: KeptScreen[] = three,
  earlier: KeptScreen[] = [],
) {
  await standIn(page);
  await page.evaluate(async () => {
    await window.liveTest.start();
    await window.liveTest.publish({
      transcript: [1, 2].map((n) => ({
        id: `line-${n}`,
        atMs: n * 1_000,
        speaker: 'Speaker',
        text: `Fictional remark ${n} about the refit.`,
      })),
    });
  });
  if (screens.length || earlier.length)
    await page.evaluate(
      ([screens, earlier]) => window.screensTest.set(screens, earlier),
      [screens, earlier],
    );
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
  await expect(scope(page)).toBeVisible();
}
const answer = (page: Page, citations: string[]) =>
  page.evaluate(
    (citations) =>
      window.qaTest.answer({
        answer: 'The survey is on 3 March. From the screen at 4:05.',
        insufficient: false,
        citations,
      }),
    citations,
  );

for (const width of [390, 1320]) {
  test(`a saved meeting says how many screens it has and shows each as plain text at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await saved(page);
    await expect(heading(page)).toHaveText('Text from shared screens (3)');
    await expect(rows(page)).toHaveCount(0);
    await expect(button(page, 'Remove all…')).toHaveCount(0);
    const show = button(page, 'Show text');
    await expect(show).toHaveAttribute('aria-expanded', 'false');
    await show.press('Enter');
    await expect(rows(page).locator('time')).toHaveText([
      '1:05',
      '4:05',
      '12:05',
    ]);
    // Two lines stay two lines; tags and links stay words.
    expect(await rows(page).nth(1).locator('p').innerText()).toBe(
      three[1].text,
    );
    await expect(section(page).locator('img, a')).toHaveCount(0);
    await expect(section(page)).toContainText('cannot be undone');
    expect(await fits(page)).toBe(true);
    const list = page.locator('.shared-screens-list');
    expect(
      await list.evaluate((node) => node.scrollWidth <= node.clientWidth),
    ).toBe(true);
    const axe = await new AxeBuilder({ page })
      .include('.shared-screens')
      .analyze();
    expect(axe.violations).toEqual([]);
    await pause(page);
    await button(page, 'Hide text').press('Enter');
    await expect(rows(page)).toHaveCount(0);
  });

  test(`the current meeting lists its screens in Ask at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await current(page, three.slice(0, 1), [
      screen(8, 65_000, 'Agenda of the first part'),
    ]);
    await expect(heading(page)).toHaveText('Text from shared screens (2)');
    await button(page, 'Show text').click();
    await expect(
      section(page).getByRole('list', { name: 'Earlier parts' }),
    ).toContainText('Agenda of the first part');
    await expect(
      section(page).getByRole('list', { name: 'This session' }),
    ).toContainText('Phased');
    await expect(removeAt(page, '1:05')).toHaveCount(1);
    await expect(removeAt(page, '1:05, earlier part')).toHaveCount(1);
    // Only this session's go with a question.
    await expect(scope(page)).toContainText('The text of 1 shared screen goes');
    expect(await fits(page)).toBe(true);
    const axe = await new AxeBuilder({ page })
      .include('.shared-screens')
      .analyze();
    expect(axe.violations).toEqual([]);

    // One that is kept later appears without a press.
    await page.evaluate(
      (next) => window.screensTest.set(next),
      three.slice(0, 2),
    );
    await expect(heading(page)).toHaveText('Text from shared screens (2)');
    await expect(rows(page).nth(1)).toContainText('survey 3 March');
    await expect(
      section(page).getByRole('heading', { name: 'Earlier parts' }),
    ).toHaveCount(0);
  });
}

for (const where of ['saved', 'current'] as const) {
  const start = (page: Page) =>
    where === 'saved' ? saved(page) : current(page);

  test(`${where}: removing one from the keyboard goes on to the next, once`, async ({
    page,
  }) => {
    await start(page);
    await button(page, 'Show text').press('Enter');
    await pause(page);
    await removeAt(page, '4:05').focus();
    await holdKey(page);
    await expect(rows(page)).toHaveCount(2);
    await expect(section(page).getByRole('status')).toHaveText(
      'Screen at 4:05 removed.',
    );
    await expect(heading(page)).toHaveText('Text from shared screens (2)');
    await expect(removeAt(page, '12:05')).toBeFocused();
    expect(await removals(page)).toEqual([three[1].id]);
    // The last row goes back to the one before it, and none to the heading.
    await page.keyboard.press('Space');
    await expect(removeAt(page, '1:05')).toBeFocused();
    await pause(page);
    await page.keyboard.press('Space');
    await expect(heading(page)).toHaveText('Text from shared screens (0)');
    await expect(heading(page)).toBeFocused();
    expect(await removals(page)).toHaveLength(3);
  });

  test(`${where}: a double click removes one screen`, async ({ page }) => {
    await start(page);
    await button(page, 'Show text').click();
    await pause(page);
    await doubleClickInPlace(page, removeAt(page, '1:05'));
    await expect(rows(page)).toHaveCount(2);
    await pause(page);
    expect(await removals(page)).toEqual([three[0].id]);
  });

  test(`${where}: removing all asks first, with Cancel under the focus`, async ({
    page,
    browserName,
  }) => {
    await start(page);
    await button(page, 'Show text').press('Enter');
    await pause(page);
    await button(page, 'Remove all…').focus();
    await holdKey(page);
    const ask = section(page).getByRole('group');
    await expect(ask).toHaveAccessibleName(
      'Remove the text of all 3 screens from this meeting? This cannot be undone.',
    );
    await expect(button(page, 'Cancel')).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(ask).toHaveCount(0);
    await expect(button(page, 'Remove all…')).toBeFocused();
    expect(await removals(page)).toEqual([]);
    await pause(page);
    await page.keyboard.press('Enter');
    await expect(button(page, 'Cancel')).toBeFocused();
    // Safari's Tab passes buttons by on a Mac.
    await page.keyboard.press(
      browserName === 'webkit' && process.platform === 'darwin'
        ? 'Alt+Tab'
        : 'Tab',
    );
    await page.keyboard.press('Enter');
    await expect(section(page).getByRole('status')).toHaveText(
      '3 screens removed.',
    );
    await expect(heading(page)).toBeFocused();
    await expect(section(page).getByRole('button')).toHaveCount(0);
    expect(await removals(page)).toEqual([null]);
  });

  test(`${where}: a refused removal says so and leaves the screen`, async ({
    page,
  }) => {
    await start(page);
    await button(page, 'Show text').click();
    const refuse = () =>
      page.evaluate(() =>
        window.screensTest.failNext(
          'The meeting could not be saved. Nothing was changed.',
        ),
      );
    await refuse();
    await removeAt(page, '4:05').press('Enter');
    const alert = section(page).getByRole('alert');
    await expect(alert).toHaveText(
      'Not removed. The meeting could not be saved. Nothing was changed.',
    );
    await expect(removeAt(page, '4:05')).toBeFocused();
    await expect(rows(page)).toHaveCount(3);
    await refuse();
    await pause(page);
    await button(page, 'Remove all…').click();
    await pause(page);
    await button(page, 'Remove all').click();
    await expect(alert).toBeVisible();
    await expect(rows(page)).toHaveCount(3);
    await pause(page);
    await removeAt(page, '4:05').click();
    await expect(alert).toHaveCount(0);
    await expect(rows(page)).toHaveCount(2);
  });

  test(`${where}: focus stays with a person who has gone on`, async ({
    page,
  }) => {
    await start(page);
    await button(page, 'Show text').click();
    await page.evaluate(() => window.screensTest.hold());
    await removeAt(page, '4:05').click();
    await expect(removeAt(page, '1:05')).toHaveAttribute(
      'aria-disabled',
      'true',
    );
    await question(page).click();
    await page.keyboard.type('Whn is it?');
    for (let n = 0; n < 8; n++) await page.keyboard.press('ArrowLeft');
    await page.evaluate(() => window.screensTest.release());
    await expect(rows(page)).toHaveCount(2);
    await expect(question(page)).toBeFocused();
    await page.keyboard.type('e');
    await expect(question(page)).toHaveValue('When is it?');
  });

  test(`${where}: a question that is out when a screen goes is withdrawn, and stays typed`, async ({
    page,
  }) => {
    await start(page);
    await expect(scope(page)).toContainText(
      'The text of 3 shared screens goes with your question.',
    );
    await button(page, 'Show text').click();
    await question(page).fill('When is the survey?');
    await page.evaluate(() => window.qaTest.hold());
    await send(page).click();
    await expect(page.getByText('Waiting for a model answer')).toBeVisible();
    await removeAt(page, '4:05').click();
    await expect(
      page.getByText(
        'You removed a screen, so your question was withdrawn. It may already have been sent and billed.',
      ),
    ).toBeVisible();
    await expect(question(page)).toHaveValue('When is the survey?');
    await expect(page.locator('.ask-error')).toHaveCount(0);
    await expect(scope(page)).toContainText('The text of 2 shared screens');
    // It goes again only when it is sent again.
    const asks = () =>
      page.evaluate(
        () =>
          window.qaTest.calls.filter(
            ({ command }) => command === 'ask_question',
          ).length,
      );
    expect(await asks()).toBe(1);
    await send(page).click();
    await expect(page.locator('.ask-entry')).toHaveCount(1);
    expect(await asks()).toBe(2);
  });

  test(`${where}: a typed question is reviewed again when a screen goes`, async ({
    page,
  }) => {
    await start(page);
    await question(page).fill('When is the survey?');
    await button(page, 'Show text').click();
    await removeAt(page, '1:05').click();
    await expect(scope(page)).toContainText('The text of 2 shared screens');
    await expect(question(page)).toHaveValue('When is the survey?');
    await expect(page.getByText('was withdrawn')).toHaveCount(0);
    await send(page).click();
    await expect(page.locator('.ask-entry')).toHaveCount(1);
  });

  test(`${where}: an answer shows the screen it cites as plain text`, async ({
    page,
  }) => {
    await start(page);
    await answer(page, [
      where === 'saved' ? 'saved-line-1' : 'line-1',
      'screen-2',
    ]);
    await question(page).fill('When is the survey?');
    await send(page).click();
    const sources = page.getByRole('group', { name: 'Answer sources' });
    await expect(
      sources.getByRole('button', { name: /^Transcript 0:0/ }),
    ).toBeVisible();
    const show = sources.getByRole('button', { name: 'Show screen 4:05' });
    // Held, it opens once.
    await show.focus();
    await holdKey(page);
    await expect(sources.locator('blockquote')).toBeVisible();
    expect(await sources.locator('blockquote').innerText()).toBe(three[1].text);
    await expect(sources.locator('img, a')).toHaveCount(0);
    await sources.getByRole('button', { name: 'Hide screen 4:05' }).click();
    await expect(sources.locator('blockquote')).toHaveCount(0);
  });

  test(`${where}: 480 long screens open and close without holding up the page`, async ({
    page,
  }) => {
    // As much as a meeting holds: 256 KiB of text.
    const many = Array.from({ length: 480 }, (_, n) =>
      screen(n + 1, n * 15_000, `Slide ${n + 1} ${'shelving '.repeat(50)}`),
    );
    if (where === 'saved') await saved(page, { screens: many });
    else await current(page, many);
    /** The longest the page was held up while `press` took effect. */
    const longest = async (press: () => Promise<void>) => {
      await page.evaluate(() => {
        const seen = { last: performance.now(), longest: 0, on: true };
        Object.assign(window, { seen });
        const tick = () => {
          const now = performance.now();
          seen.longest = Math.max(seen.longest, now - seen.last);
          seen.last = now;
          if (seen.on) setTimeout(tick);
        };
        tick();
      });
      await press();
      return page.evaluate(() => {
        const { seen } = window as unknown as {
          seen: { longest: number; on: boolean };
        };
        seen.on = false;
        return seen.longest;
      });
    };
    const opened = await longest(async () => {
      await button(page, 'Show text').click();
      await expect(rows(page)).toHaveCount(480);
    });
    await pause(page);
    const removed = await longest(async () => {
      await removeAt(page, '0:15').click();
      await expect(rows(page)).toHaveCount(479);
    });
    const typed = await longest(async () => {
      await question(page).pressSequentially('When is it?');
    });
    test.info().annotations.push({
      type: 'held up (ms)',
      description: [opened, removed, typed].map(Math.round).join(', '),
    });
    console.log(where, 'held up (ms)', opened, removed, typed);
    expect(Math.max(opened, removed, typed)).toBeLessThan(1_000);
    // The page itself stays short enough to scroll past.
    const height = await page
      .locator('.shared-screens-list')
      .evaluate((node) => node.clientHeight);
    expect(height).toBeLessThanOrEqual(560);
  });
}

for (const width of [390, 1320])
  test(`a screen with a picture asks before it goes, one without does not, at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    const picture = { width: 1600, height: 900, bytes: 180_000 };
    await saved(page, {
      screens: [three[0], { ...three[1], picture }, { ...three[2], picture }],
    });
    await button(page, 'Show text').click();
    await pause(page);
    const ask = section(page).getByRole('group');
    // A double click opens the question and answers nothing.
    await doubleClickInPlace(page, removeAt(page, '4:05'));
    await expect(ask).toHaveAccessibleName(
      'Remove this picture and its text from the meeting? This cannot be undone.',
    );
    await expect(rows(page).nth(1).getByRole('group')).toHaveCount(1);
    await expect(button(page, 'Cancel')).toBeFocused();
    await expect(removeAt(page, '4:05')).toHaveCount(0);
    expect(await fits(page)).toBe(true);
    const axe = await new AxeBuilder({ page })
      .include('.shared-screens')
      .analyze();
    expect(axe.violations).toEqual([]);
    await pause(page);
    expect(await removals(page)).toEqual([]);
    // Cancel and Escape both leave it, with the focus back on its button.
    await button(page, 'Cancel').click();
    await expect(ask).toHaveCount(0);
    await expect(removeAt(page, '4:05')).toBeFocused();
    await pause(page);
    await page.keyboard.press('Enter');
    await page.keyboard.press('Escape');
    await expect(ask).toHaveCount(0);
    await expect(removeAt(page, '4:05')).toBeFocused();
    expect(await removals(page)).toEqual([]);

    // One without a picture goes at once, also while another asks.
    await pause(page);
    await removeAt(page, '12:05').click();
    await expect(ask).toHaveCount(1);
    await pause(page);
    await removeAt(page, '1:05').click();
    await expect(rows(page)).toHaveCount(2);
    await expect(ask).toHaveCount(0);
    expect(await removals(page)).toEqual([three[0].id]);

    // A refusal says so and keeps it; the next yes removes it, once.
    await pause(page);
    await page.evaluate(() =>
      window.screensTest.failNext('The meeting could not be saved.'),
    );
    await removeAt(page, '4:05').click();
    await pause(page);
    await button(page, 'Remove').click();
    await expect(section(page).getByRole('alert')).toHaveText(
      'Not removed. The meeting could not be saved.',
    );
    await expect(ask).toHaveCount(0);
    await expect(removeAt(page, '4:05')).toBeFocused();
    await pause(page);
    await removeAt(page, '4:05').click();
    await pause(page);
    await doubleClickInPlace(page, button(page, 'Remove'));
    await expect(section(page).getByRole('status')).toHaveText(
      'Screen at 4:05 removed.',
    );
    await expect(rows(page)).toHaveCount(1);
    await expect(removeAt(page, '12:05')).toBeFocused();
    expect(await removals(page)).toEqual([
      three[0].id,
      three[1].id,
      three[1].id,
    ]);
  });

test('a meeting changed elsewhere is read again, and nothing is removed', async ({
  page,
}) => {
  await saved(page);
  await button(page, 'Show text').click();
  const now = 'The survey date moved, someone says elsewhere.';
  await page.evaluate(
    ([title, text]) => window.historyTest.changeLine(title, 1, { text }, true),
    [title, now],
  );
  await removeAt(page, '4:05').press('Enter');
  await expect(section(page).getByRole('alert')).toHaveText(
    'Not removed: this meeting changed since the page was read. It is shown now as it is saved.',
  );
  await expect(rows(page)).toHaveCount(3);
  await expect(
    page.locator('.transcript-line', { hasText: now }),
  ).toBeVisible();
  await expect(removeAt(page, '4:05')).toBeFocused();
  await pause(page);
  await page.keyboard.press('Enter');
  await expect(rows(page)).toHaveCount(2);
});

test('text that can’t be shown can still be removed', async ({ page }) => {
  await saved(page, { screensSkipped: true });
  await expect(heading(page)).toHaveText('Text from shared screens (0)');
  await expect(section(page)).toContainText(
    'Some text can’t be shown: it is damaged or over the limit.',
  );
  await expect(button(page, 'Show text')).toHaveCount(0);
  // Opening the meeting changed nothing.
  expect(await removals(page)).toEqual([]);
  await button(page, 'Remove all…').press('Enter');
  await expect(section(page).getByRole('group')).toHaveAccessibleName(
    'Remove the text that can’t be shown from this meeting? This cannot be undone.',
  );
  await pause(page);
  await button(page, 'Remove all').press('Enter');
  await expect(section(page).getByRole('status')).toHaveText('Text removed.');
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await reopen(page);
  await expect(section(page)).toHaveCount(0);
});

test('beside screens that are shown, the rest is named once they are open', async ({
  page,
}) => {
  await saved(page, { screens: three, screensSkipped: true });
  await expect(section(page)).not.toContainText('can’t be shown');
  await button(page, 'Show text').click();
  await expect(section(page)).toContainText('Some text can’t be shown');
});

test('Ask says how many older screens there was no room for', async ({
  page,
}) => {
  await standIn(page);
  await page.evaluate(() => window.screensTest.room(2));
  await page.evaluate(async (screens) => {
    await window.liveTest.start();
    await window.liveTest.say('A fictional line about the refit.');
    await window.screensTest.set(screens);
  }, three);
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
  await expect(scope(page)).toContainText(
    'The text of 2 shared screens goes with your question. 1 older one is left out for room.',
  );
  // It is part of what Send says.
  await question(page).fill('When?');
  await expect(send(page)).toHaveAccessibleDescription(
    /The text of 2 shared screens goes/,
  );
  await page.evaluate(() => window.screensTest.room(0));
  await page.getByRole('button', { name: 'Use latest transcript' }).click();
  await expect(scope(page)).toContainText(
    'The text of 3 shared screens is left out for room.',
  );
});

test('a cited screen that has been removed says so and shows nothing', async ({
  page,
}) => {
  await current(page);
  await answer(page, ['screen-2']);
  await question(page).fill('When is the survey?');
  await send(page).click();
  const sources = page.getByRole('group', { name: 'Answer sources' });
  await sources.getByRole('button', { name: 'Show screen 4:05' }).click();
  await expect(sources.locator('blockquote')).toBeVisible();
  await button(page, 'Show text').click();
  await removeAt(page, '4:05').click();
  await expect(
    sources.getByRole('button', { name: 'Screen 4:05 · no longer kept' }),
  ).toBeDisabled();
  await expect(sources.locator('blockquote')).toHaveCount(0);
});

test('screens that could not be read can be read again', async ({ page }) => {
  await current(page, []);
  await page.evaluate(async (screens) => {
    window.screensTest.failReads('Notebook unavailable.');
    await window.screensTest.set(screens);
  }, three);
  await expect(section(page).getByRole('alert')).toHaveText(
    'Text from shared screens could not be read.',
  );
  await page.evaluate(() => window.screensTest.failReads(''));
  await button(page, 'Try again').click();
  await expect(heading(page)).toHaveText('Text from shared screens (3)');
});

test('the keyboard goes on to the screens that Try again read', async ({
  page,
}) => {
  await current(page, []);
  await page.evaluate(async (screens) => {
    window.screensTest.failReads('Notebook unavailable.');
    await window.screensTest.set(screens);
  }, three);
  const again = button(page, 'Try again');
  await again.press('Enter');
  await expect(again).toBeFocused();
  await page.evaluate(() => window.screensTest.failReads(''));
  await pause(page);
  await page.keyboard.press('Enter');
  await expect(heading(page)).toHaveText('Text from shared screens (3)');
  await expect(heading(page)).toBeFocused();
});

test('an ended session still shows and removes its screens', async ({
  page,
}) => {
  await current(page);
  await page.evaluate(() => window.liveTest.publish({ status: 'ended' }));
  await button(page, 'Show text').click();
  await removeAt(page, '12:05').click();
  await expect(rows(page)).toHaveCount(2);
});

test('without screens neither page says or asks anything about them', async ({
  page,
}) => {
  await current(page, []);
  await page.evaluate(() =>
    window.qaTest.answer({
      answer: 'A remark about the refit.',
      insufficient: false,
      citations: ['line-1'],
    }),
  );
  await question(page).fill('What was said?');
  await send(page).click();
  await expect(page.locator('.ask-entry')).toHaveCount(1);
  await expect(page.locator('#ask-panel > *')).toHaveCount(1);
  await expect(page.locator('#ask-panel')).not.toContainText(/screen/i);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.evaluate(
    ([title, transcript]) =>
      window.historyTest.add({
        title,
        startedAtMs: Date.UTC(2026, 4, 15, 14),
        durationMs: 60_000,
        sources: 'both',
        notes: '',
        transcript,
        cues: [],
      } as never),
    [title, transcript] as const,
  );
  await page.getByRole('searchbox').first().fill('refit');
  await reopen(page);
  await expect(scope(page)).toBeVisible();
  await expect(section(page)).toHaveCount(0);
  await expect(page.locator('.history')).not.toContainText(/screen/i);
  expect(await page.evaluate(() => window.screensTest.calls)).toEqual([]);
});
