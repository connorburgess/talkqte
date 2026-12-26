// Two entries from linked meetings, kept as a pair in Since last time.
// Fictional meetings only; no capture, provider or network request.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { overflowWhenResized } from './fixtures/painted-overflow';
import { holdKey } from './fixtures/held-keys';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const ALDER = 'Hold the fair in Alder Hall.';
const DOORS = 'Open the doors at six.';
const LANTERNS = 'Rowan books the lanterns.';
const QUAYSIDE = 'Hold the fair in the Quayside Rooms.';
const KEYS = 'Who collects the stage keys?';
const CHANGED = 'That entry changed since this page was read. Choose it again.';
const GONE =
  'This line is no longer in the saved notes as you paired it, so nothing is shown.';

const WEEK_1 = [
  '## Decisions',
  `- ${ALDER}`,
  `- ${DOORS}`,
  '',
  '## Action items',
  `- ${LANTERNS}`,
].join('\n');
const WEEK_3 = [
  '## Decisions',
  `- ${QUAYSIDE}`,
  '',
  '## Open questions',
  `- ${KEYS}`,
].join('\n');

const DAY = 86_400_000;
const FIRST = Date.UTC(2026, 11, 1, 10);

type Week = 1 | 2 | 3;
const title = (week: Week) => `Lantern fair, week ${week}`;

/** Runs a command as the app would, from outside the page on show. */
const run = <T>(page: Page, command: string, args: unknown) =>
  page.evaluate(
    ([name, input]) =>
      (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (name: string, args: unknown) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__.invoke(name, input),
    [command, args] as const,
  ) as Promise<T>;

const saved = (page: Page, week: Week) =>
  page.evaluate(
    (name) =>
      window.historyTest.meetings().find((meeting) => meeting.title === name)!,
    title(week),
  );

async function seed(page: Page, notes: Partial<Record<Week, string>>) {
  const members = await page.evaluate(
    (weeks) =>
      weeks.map((week) => ({
        id: window.historyTest.add({
          title: week.title,
          startedAtMs: week.startedAtMs,
          durationMs: 1_800_000,
          sources: 'microphone',
          notes: '',
          meetingNotes: week.notes,
          cues: [],
          transcript: [{ atMs: 4_000, text: 'Shall we begin with the fair?' }],
        }),
        revision: 1,
      })),
    Object.entries(notes).map(([week, text]) => ({
      title: title(Number(week) as Week),
      startedAtMs: FIRST + (Number(week) - 1) * 7 * DAY,
      notes: text,
    })),
  );
  await run(page, 'create_meeting_series', {
    name: 'Lantern fair planning',
    members,
  });
}

const openSeries = async (page: Page) => {
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('button', { name: /^Lantern fair planning/ }).click();
  // The page puts focus here when its first read arrives.
  await expect(button(page, 'Back to meetings')).toBeFocused();
};

async function open(
  page: Page,
  notes: Partial<Record<Week, string>> = { 1: WEEK_1, 3: WEEK_3 },
) {
  await standIn(page);
  await seed(page, notes);
  await openSeries(page);
}

const start = (page: Page) =>
  page.getByRole('button', { name: 'Pair two entries', exact: true });
const button = (page: Page, name: string) =>
  page.getByRole('button', { name, exact: true });
const pairs = (page: Page) =>
  page.getByRole('region', { name: /^Entries you paired/ });
const pair = (page: Page) =>
  pairs(page).getByRole('group', { name: /^Pair: / });
const sides = (page: Page) => pairs(page).locator('.series-pair-side');
const bar = (page: Page) => page.locator('.series-pairing-bar');
/** Past the time in which a second press in one place is a double click. */
const settled = (page: Page) => page.waitForTimeout(550);

async function choose(page: Page, first: string, second: string) {
  await start(page).click();
  await button(page, `Choose: ${first}`).click();
  // The page scrolls to the second entry, which can put it where the first
  // press was, and a press in the same place within the settle time is a
  // double click and is dropped. A person does not scroll and press that
  // fast, so the helper waits it out.
  await settled(page);
  await button(page, `Pair with this: ${second}`).click();
}

test('two chosen entries stay side by side with both sources and no claim', async ({
  page,
}) => {
  await open(page);
  // Nothing is suggested, and the rows are as quiet as before.
  await expect(pairs(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: /^Choose/ })).toHaveCount(0);

  await start(page).click();
  await expect(bar(page)).toContainText('Choose an entry from one meeting.');
  // The later entry may be chosen first.
  await button(page, `Choose: ${QUAYSIDE}`).click();
  await expect(bar(page)).toContainText(
    `Now choose an entry from another meeting.First: “${QUAYSIDE}” · ${title(3)}`,
  );
  // The same meeting has nothing to pair it with.
  await expect(
    page.getByRole('button', { name: `Pair with this: ${KEYS}` }),
  ).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: /^Pair with this/ }),
  ).toHaveCount(3);
  // The choice can be taken back, by a press that is not a double click.
  await settled(page);
  await button(page, `Chosen: ${QUAYSIDE} Press again to clear.`).click();
  await expect(bar(page)).toContainText('Choose an entry from one meeting.');
  await settled(page);
  await button(page, `Choose: ${QUAYSIDE}`).click();
  await button(page, `Pair with this: ${ALDER}`).click();

  await expect(pairs(page).getByRole('heading')).toHaveText(
    'Entries you paired (1)',
  );
  await expect(pair(page)).toBeFocused();
  await expect(page.getByText('Paired.', { exact: true })).toBeAttached();
  await expect(bar(page)).toHaveCount(0);
  await expect(sides(page).nth(0)).toContainText(
    new RegExp(`^Earlier · Decision${ALDER}${title(1)}Tue`),
  );
  await expect(sides(page).nth(1)).toContainText(
    new RegExp(`^Later · Decision${QUAYSIDE}${title(3)}Tue`),
  );
  await expect(pairs(page)).toContainText(
    'You chose these. TalkQTE hasn’t checked whether anything changed.',
  );
  await expect(pairs(page)).not.toContainText(
    /replaced|resolved|updated|superseded|→|\bnow\b|\bthen\b|\bold\b|\bnew\b/i,
  );

  // Each source opens its exact line, and the pair is there on return.
  for (const [week, text, line] of [
    [1, ALDER, 2],
    [3, QUAYSIDE, 2],
  ] as const) {
    await sides(page)
      .filter({ hasText: text })
      .getByRole('button', { name: `Saved note · line ${line}` })
      .click();
    await expect(
      page.getByRole('heading', { level: 1, name: title(week) }),
    ).toBeVisible();
    await expect(page.locator('.is-cited-note-line')).toContainText(text);
    await button(page, 'Back to Lantern fair planning').click();
    await expect(pair(page)).toBeVisible();
  }
});

test('a pair is made, removed and brought back by keyboard alone', async ({
  page,
}) => {
  await open(page);
  await start(page).focus();
  await page.keyboard.press('Enter');
  const prompt = page.getByText('Choose an entry from one meeting.', {
    exact: true,
  });
  await expect(prompt).toBeFocused();

  // Escape and Cancel both return to where it began.
  await page.keyboard.press('Escape');
  await expect(start(page)).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(prompt).toBeFocused();
  await settled(page);
  await button(page, `Choose: ${QUAYSIDE}`).focus();
  await page.keyboard.press('Enter');
  const chosen = button(page, `Chosen: ${QUAYSIDE} Press again to clear.`);
  await expect(chosen).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(start(page)).toBeFocused();
  await expect(bar(page)).toHaveCount(0);
  await page.keyboard.press('Enter');
  await expect(prompt).toBeFocused();
  await settled(page);
  await button(page, 'Cancel').press('Enter');
  await expect(start(page)).toBeFocused();

  await settled(page);
  await page.keyboard.press('Enter');
  await expect(prompt).toBeFocused();
  await settled(page);
  await button(page, `Choose: ${QUAYSIDE}`).press('Enter');
  await settled(page);
  await button(page, `Pair with this: ${LANTERNS}`).press('Space');
  await expect(pair(page)).toBeFocused();
  await expect(sides(page).nth(0)).toContainText('Earlier · Action item');

  await settled(page);
  await page.getByRole('button', { name: /^Remove pair/ }).press('Enter');
  await expect(button(page, 'Undo')).toBeFocused();
  await expect(pairs(page)).toContainText('Entries you paired (0)');
  await expect(pairs(page)).toContainText('Pair removed.');
  await expect(pair(page)).toHaveCount(0);
  await settled(page);
  await page.keyboard.press('Enter');
  await expect(pair(page)).toBeFocused();
  await expect(pairs(page)).toContainText('Entries you paired (1)');
  await expect(button(page, 'Undo')).toHaveCount(0);
});

test('Escape cancels after a click, where the installed app leaves focus on the page', async ({
  page,
}) => {
  await open(page);
  await start(page).click();
  await button(page, `Choose: ${ALDER}`).click();
  await page.evaluate(() => (document.activeElement as HTMLElement).blur());
  await page.keyboard.press('Escape');
  await expect(bar(page)).toHaveCount(0);
  await expect(start(page)).toBeFocused();
});

test('an edited line leaves its side blank until the pair is removed', async ({
  page,
}) => {
  await open(page);
  await choose(page, ALDER, QUAYSIDE);
  await expect(pair(page)).toHaveCount(1);
  const { id } = await saved(page, 1);
  const edit = async (notes: string | null) => {
    await run(page, 'edit_kept_meeting_notes', {
      id,
      revision: (await saved(page, 1)).revision,
      edit: notes,
    });
    await button(page, 'Back to meetings').click();
    await page.getByRole('button', { name: /^Lantern fair planning/ }).click();
  };

  // The line moved, and the pair follows it.
  await edit(WEEK_1.replace(`- ${ALDER}`, `- Print the posters.\n- ${ALDER}`));
  await expect(sides(page).nth(0)).toContainText(ALDER);
  await expect(sides(page).nth(0)).toContainText('Saved note · line 3');

  // Another entry is now where it was, and is not shown in its place.
  await edit(WEEK_1.replace(ALDER, 'Hold the fair outdoors.'));
  await expect(sides(page).nth(0)).toContainText(GONE);
  await expect(sides(page).nth(0)).not.toContainText('outdoors');
  await expect(sides(page).nth(0)).not.toContainText('Alder');
  await expect(sides(page).nth(1)).toContainText(QUAYSIDE);
  await button(page, `Open notes of ${title(1)}`).click();
  await expect(
    page.getByRole('heading', { level: 1, name: title(1) }),
  ).toBeVisible();
  await button(page, 'Back to Lantern fair planning').click();

  await edit(null);
  await expect(sides(page).nth(0)).toContainText(ALDER);
  await edit('Only a recap.');
  // One meeting has nothing to choose, but the pair can still be removed.
  await expect(start(page)).toHaveCount(0);
  await page.getByRole('button', { name: /^Remove pair/ }).click();
  await expect(pairs(page)).toContainText('Pair removed.');
  await expect(page.locator('.series-pair-removed')).toBeFocused();
  await expect(button(page, 'Undo')).toHaveCount(0);
});

test('an entry that changed while choosing is refused, and the page is read again', async ({
  page,
}) => {
  await open(page);
  await start(page).click();
  await button(page, `Choose: ${ALDER}`).click();
  await run(page, 'edit_kept_meeting_notes', {
    id: (await saved(page, 3)).id,
    revision: 1,
    edit: '## Decisions\n- Hold the fair outdoors.',
  });
  await button(page, `Pair with this: ${QUAYSIDE}`).click();
  await expect(page.getByRole('alert')).toHaveText(CHANGED);
  await expect(bar(page)).toHaveCount(0);
  await expect(start(page)).toBeFocused();
  await expect(page.locator('.series-view')).toContainText(
    'Hold the fair outdoors.',
  );
  await expect(page.locator('.series-view')).not.toContainText(QUAYSIDE);

  // The message goes when the person begins again.
  await choose(page, ALDER, 'Hold the fair outdoors.');
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(pair(page)).toBeFocused();
});

test('a refusal that leaves nothing to pair keeps keyboard focus on the message', async ({
  page,
}) => {
  await open(page);
  await start(page).click();
  await button(page, `Choose: ${ALDER}`).click();
  await run(page, 'edit_kept_meeting_notes', {
    id: (await saved(page, 3)).id,
    revision: 1,
    edit: 'Only a recap.',
  });
  await button(page, `Pair with this: ${QUAYSIDE}`).press('Enter');
  await expect(page.getByRole('alert')).toHaveText(CHANGED);
  await expect(start(page)).toHaveCount(0);
  await expect(page.getByRole('alert')).toBeFocused();
});

/** Two presses in one place, 180 ms apart, whatever is there by then. */
/** Two clicks the browser counts as one double click, as it does for a
 * person. With `late`, the page is too busy to handle the second in time. */
async function doubleClick(
  page: Page,
  target: ReturnType<typeof button>,
  late?: () => Promise<void>,
) {
  await target.scrollIntoViewIfNeeded();
  const box = (await target.boundingBox())!;
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.click(x, y);
  await page.waitForTimeout(180);
  if (late) {
    await late();
    await page.evaluate(() => {
      const end = performance.now() + 700;
      while (performance.now() < end);
    });
  }
  await page.mouse.down({ clickCount: 2 });
  await page.mouse.up({ clickCount: 2 });
  // Long enough for a wrong second press to show.
  await page.waitForTimeout(250);
}

for (const [width, height] of [
  [1320, 880],
  [390, 780],
]) {
  test(`a double click does one thing at ${width} px`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await open(page);
    const remove = page.getByRole('button', { name: /^Remove pair/ });

    // Starting does not cancel, and choosing does not clear the choice.
    await doubleClick(page, start(page));
    await expect(bar(page)).toContainText('Choose an entry from one meeting.');
    await doubleClick(page, button(page, `Choose: ${ALDER}`));
    await expect(bar(page)).toContainText(`First: “${ALDER}”`);
    // Later, the same button clears it.
    await settled(page);
    await button(page, `Chosen: ${ALDER} Press again to clear.`).click();
    await expect(bar(page)).not.toContainText(ALDER);
    await button(page, 'Cancel').click();

    for (const [count, [first, second]] of [
      [ALDER, QUAYSIDE],
      [DOORS, QUAYSIDE],
      [LANTERNS, QUAYSIDE],
      [ALDER, KEYS],
      [DOORS, KEYS],
    ].entries()) {
      await settled(page);
      await choose(page, first, second);
      await expect(pair(page)).toHaveCount(count + 1);
    }

    // With pairs listed, starting still does not land on Cancel.
    await settled(page);
    await doubleClick(page, start(page));
    await expect(bar(page)).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(pair(page)).toHaveCount(5);

    // One press removes one pair, from the top, the middle and the end, and
    // opens nothing. Undo brings it back.
    for (const [at, left] of [
      [1, 4],
      [1, 3],
      [0, 2],
      [1, 1],
      [0, 0],
    ]) {
      await settled(page);
      await doubleClick(page, remove.nth(at));
      await expect(pairs(page)).toContainText(`Entries you paired (${left})`);
      await expect(pair(page)).toHaveCount(left);
      await expect(button(page, 'Undo')).toBeVisible();
    }
    await doubleClick(page, button(page, 'Undo'));
    await expect(pair(page)).toHaveCount(1);
    await settled(page);
    await remove.click();
    await expect(pair(page)).toHaveCount(0);
  });
}

test('a double click does one thing however late the page handles its second click', async ({
  page,
}) => {
  await open(page);
  await doubleClick(page, start(page), () => expect(bar(page)).toBeVisible());
  await expect(bar(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await choose(page, ALDER, QUAYSIDE);
  await expect(pair(page)).toHaveCount(1);
  await settled(page);
  await choose(page, DOORS, KEYS);
  await expect(pair(page)).toHaveCount(2);
  await settled(page);
  await doubleClick(
    page,
    page.getByRole('button', { name: /^Remove pair/ }).first(),
    () => expect(pair(page)).toHaveCount(1),
  );
  await expect(pair(page)).toHaveCount(1);
  await expect(button(page, 'Undo')).toBeVisible();
});

test('two clicks the browser counts apart are one within half a second, and two after it', async ({
  page,
}) => {
  await open(page);
  await start(page).scrollIntoViewIfNeeded();
  // A clock that stands still, so a slow machine cannot run it out.
  await page.evaluate(() => {
    const still = performance.now();
    let on = 0;
    performance.now = () => still + on;
    Object.assign(window, { later: () => (on += 501) });
  });
  const box = (await start(page).boundingBox())!;
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.click(x, y);
  await expect(bar(page)).toBeVisible();
  const cancel = (await button(page, 'Cancel').boundingBox())!;
  const at = [cancel.x + cancel.width / 2, cancel.y + cancel.height / 2];
  await page.mouse.click(x, y);
  await expect(bar(page)).toBeVisible();
  // Cancel, then what is there now: the second counts only later.
  await page.mouse.click(at[0], at[1]);
  await expect(bar(page)).toHaveCount(0);
  await page.mouse.click(x, y);
  await expect(bar(page)).toBeVisible();
  await button(page, `Choose: ${ALDER}`).click();
  const chosen = button(page, `Chosen: ${ALDER} Press again to clear.`);
  await chosen.click();
  await expect(chosen).toBeVisible();
  await page.evaluate(() => (window as unknown as { later(): void }).later());
  await chosen.click();
  await expect(chosen).toHaveCount(0);
});

test('after a double press, Escape and a press elsewhere count at once', async ({
  page,
}) => {
  await open(page);
  await start(page).focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('Escape');
  await expect(bar(page)).toHaveCount(0);
  await expect(start(page)).toBeFocused();
  await page.keyboard.press('Enter');
  await button(page, `Choose: ${ALDER}`).click();
  await button(page, 'Cancel').click();
  await expect(bar(page)).toHaveCount(0);

  // Focus moves to Undo, and the second press of a double press is not Undo.
  await choose(page, ALDER, QUAYSIDE);
  await page.getByRole('button', { name: /^Remove pair/ }).focus();
  await page.keyboard.press('Enter');
  await expect(button(page, 'Undo')).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(pair(page)).toHaveCount(0);
  await settled(page);
  await page.keyboard.press('Enter');
  await expect(pair(page)).toHaveCount(1);
});

test('a pair that could not be saved or removed says so and changes nothing', async ({
  page,
}) => {
  await open(page);
  const problem = 'Your pairs could not be saved. Nothing was changed.';
  await page.evaluate((text) => window.historyTest.failNextPair(text), problem);
  await choose(page, ALDER, QUAYSIDE);
  await expect(page.getByRole('alert')).toHaveText(problem);
  await expect(pair(page)).toHaveCount(0);
  await choose(page, ALDER, QUAYSIDE);
  await expect(pair(page)).toHaveCount(1);
  await page.evaluate((text) => window.historyTest.failNextPair(text), problem);
  await page.getByRole('button', { name: /^Remove pair/ }).click();
  await expect(page.getByRole('alert')).toHaveText(problem);
  await expect(pair(page)).toHaveCount(1);
});

test('unlinking a meeting says which pairs went with it', async ({ page }) => {
  await open(page, { 1: WEEK_1, 2: `## Decisions\n- ${DOORS}`, 3: WEEK_3 });
  await choose(page, ALDER, QUAYSIDE);
  await expect(pair(page)).toHaveCount(1);
  await choose(page, KEYS, LANTERNS);
  await expect(pair(page)).toHaveCount(2);

  await button(page, `Unlink ${title(2)}`).click();
  await expect(
    page.getByText('Unlinked from series. The meeting was not changed.'),
  ).toBeVisible();
  await expect(pair(page)).toHaveCount(2);
  await button(page, `Unlink ${title(1)}`).click();
  await expect(
    page.getByText(
      'Series dissolved after unlinking. Its pairs were removed. The meeting was not changed.',
    ),
  ).toBeVisible();
});

test('unlinking one of three keeps the pairs that did not use it', async ({
  page,
}) => {
  await open(page, { 1: WEEK_1, 2: '## Decisions\n- Ask Rowan.', 3: WEEK_3 });
  await choose(page, ALDER, 'Ask Rowan.');
  await expect(pair(page)).toHaveCount(1);
  await choose(page, 'Ask Rowan.', QUAYSIDE);
  await expect(pair(page)).toHaveCount(2);
  // The pair with the newest later meeting comes first.
  await expect(pair(page).first()).toContainText(QUAYSIDE);

  await page
    .getByRole('button', { name: /^Remove pair/ })
    .last()
    .click();
  await expect(button(page, 'Undo')).toBeFocused();
  // Making another pair does not take Undo away.
  await choose(page, DOORS, KEYS);
  await expect(pair(page)).toHaveCount(2);
  await button(page, 'Undo').click();
  await expect(pair(page)).toHaveCount(3);
  await expect(button(page, 'Undo')).toHaveCount(0);
  await page
    .getByRole('button', { name: /^Remove pair/ })
    .nth(1)
    .click();
  await expect(pair(page)).toHaveCount(2);
  await button(page, `Unlink ${title(1)}`).click();
  await expect(
    page.getByText(
      'Unlinked from series. 1 pair that used it was removed. The meeting was not changed.',
    ),
  ).toBeVisible();
  await expect(pair(page)).toHaveCount(1);
  await expect(pairs(page)).not.toContainText(ALDER);
});

for (const [state, prepare] of [
  [
    'while choosing',
    async (page: Page) => {
      await start(page).click();
      await button(page, `Choose: ${ALDER}`).click();
    },
  ],
  [
    'while Undo is offered',
    async (page: Page) => {
      await choose(page, ALDER, QUAYSIDE);
      await page.getByRole('button', { name: /^Remove pair/ }).click();
      await expect(button(page, 'Undo')).toBeVisible();
    },
  ],
] as const) {
  test(`deleting a source ${state} takes every word with it`, async ({
    page,
  }) => {
    await open(page, { 1: WEEK_1, 2: `## Decisions\n- ${DOORS}`, 3: WEEK_3 });
    await prepare(page);
    const { id } = await saved(page, 1);
    await page.evaluate((gone) => window.historyTest.deleteExternal(gone), id);
    await expect(page.getByRole('alert')).toContainText(
      'A source could not be verified after deletion. Open the series again.',
    );
    await expect(page.locator('.series-view')).not.toContainText('Alder');

    await page
      .getByRole('alert')
      .getByRole('button', { name: 'Back to meetings' })
      .click();
    await page.getByRole('button', { name: /^Lantern fair planning/ }).click();
    await expect(start(page)).toBeVisible();
    await expect(bar(page)).toHaveCount(0);
    await expect(button(page, 'Undo')).toHaveCount(0);
    await expect(page.locator('.series-view')).not.toContainText('Alder');
  });
}

test('pairing during a call leaves the call and its Loose ends as they were', async ({
  page,
}) => {
  await open(page);
  await page
    .getByRole('checkbox', { name: `Bring to next call: ${KEYS}` })
    .check();
  await startLive(page);
  await button(page, 'Notebook').click();
  const ends = page.getByRole('region', { name: 'Loose ends' });
  await ends.getByRole('checkbox', { name: KEYS }).check();
  const calls = await page.evaluate(() => window.microphoneTest.calls.length);

  await openSeries(page);
  await choose(page, ALDER, KEYS);
  await expect(pair(page)).toHaveCount(1);
  await expect(sides(page).nth(1)).toContainText('Later · Open question');

  const asked = await page.evaluate(
    (from) => window.microphoneTest.calls.slice(from),
    calls,
  );
  expect(
    asked.filter((name) => /^(stop|end|start|pause|set_|send)/.test(name)),
  ).toEqual([]);
  await button(page, 'Notebook').click();
  await expect(ends.getByRole('checkbox', { name: KEYS })).toBeChecked();
  await expect(ends).toContainText('1/1 covered');
  await expect(page.locator('body')).not.toContainText('Entries you paired');
  await expect(page.locator('body')).not.toContainText(ALDER);
});

test('nothing to pair without entries in two meetings', async ({ page }) => {
  await open(page, { 1: WEEK_1, 3: 'Only a recap.' });
  await expect(start(page)).toHaveCount(0);
  await expect(pairs(page)).toHaveCount(0);
});

for (const [width, height] of [
  [1320, 880],
  [390, 780],
]) {
  test(`fits ${width} px, stays reachable and passes axe`, async ({
    page,
    browserName,
  }) => {
    await page.setViewportSize({ width, height });
    const long = Array.from(
      { length: 12 },
      (_, n) =>
        `- Lantern stall ${n + 1} moves nearer to the harbour steps, unless it rains.`,
    );
    await open(page, {
      1: [WEEK_1, ...long].join('\n'),
      3: [WEEK_3, ...long].join('\n'),
    });
    const axe = async () =>
      expect(
        (await new AxeBuilder({ page }).include('.series-view').analyze())
          .violations,
      ).toEqual([]);
    const tall = async (target: ReturnType<typeof button>) => {
      if (width === 390)
        expect((await target.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    };
    await tall(start(page));
    await start(page).click();
    const first = page.getByRole('button', { name: /^Choose: Lantern/ }).last();
    await tall(first);
    await first.click();
    await axe();
    // Tab in both directions: the bar never covers what has focus.
    const moved = () =>
      page.evaluate(() => {
        const seen = ((window as { seen?: Set<Element> }).seen ??= new Set());
        const moved = !seen.has(document.activeElement!);
        seen.add(document.activeElement!);
        return {
          moved,
          button: document.activeElement!.closest('.series-meetings') !== null,
        };
      });
    const uncovered = () =>
      page.evaluate(() => {
        const focused = document.activeElement!.getBoundingClientRect();
        const bar = document
          .querySelector('.series-pairing-bar')!
          .getBoundingClientRect();
        return {
          clear: focused.top >= bar.bottom && focused.bottom <= innerHeight,
          stuck: bar.top >= 0 && bar.bottom <= innerHeight,
        };
      });
    const mac = process.platform === 'darwin';
    const alt = browserName === 'webkit' && mac ? 'Alt+' : '';
    const walks: [string, RegExp][] = [[`${alt}Tab`, /^Pair with this: /]];
    // On Linux, WebKit in CI leaves focus where it is on Shift+Tab here.
    if (browserName !== 'webkit' || mac)
      walks.push([`${alt}Shift+Tab`, /^Chosen: /]);
    for (const [key, from] of walks) {
      // WebKit does not focus a button on a click.
      await page.getByRole('button', { name: from }).first().focus();
      await page.evaluate(() =>
        Object.assign(window, { seen: new Set([document.activeElement]) }),
      );
      for (let step = 0; step < 24; step += 1) {
        await page.keyboard.press(key);
        expect(await moved(), `${key} ${step}`).toEqual({
          moved: true,
          button: true,
        });
        // The page may scroll the focused button into place a moment after
        // the key, as WebKit in CI did once; it has to end up uncovered.
        await expect
          .poll(uncovered, { message: `${key} ${step}` })
          .toEqual({ clear: true, stuck: true });
      }
    }
    await page
      .getByRole('button', { name: /^Pair with this/ })
      .first()
      .click();
    await expect(pair(page)).toBeFocused();
    await axe();
    const [earlier, later] = [
      (await sides(page).nth(0).boundingBox())!,
      (await sides(page).nth(1).boundingBox())!,
    ];
    if (width === 390) {
      expect(later.y).toBeGreaterThanOrEqual(earlier.y + earlier.height);
    } else {
      expect(later.y).toBe(earlier.y);
      expect(later.width).toBe(earlier.width);
    }
    await tall(page.getByRole('button', { name: /^Remove pair/ }));
    await tall(sides(page).nth(0).getByRole('button'));
    const overflow = await overflowWhenResized(page, { width, height });
    expect(overflow.settled).toBeLessThanOrEqual(1);
    await page.getByRole('button', { name: /^Remove pair/ }).click();
    await tall(button(page, 'Undo'));
    await axe();
  });
}

test('Enter held on Remove pair does not bring the pair back', async ({
  page,
}) => {
  await open(page);
  await choose(page, ALDER, QUAYSIDE);
  await settled(page);
  await pair(page)
    .getByRole('button', { name: /^Remove pair/ })
    .focus();
  await holdKey(page);
  await expect(pair(page)).toHaveCount(0);
  await expect(button(page, 'Undo')).toBeFocused();
});

test('Unlink leaves focus on the meeting now in its place', async ({
  page,
}) => {
  await open(page, { 1: WEEK_1, 2: WEEK_1, 3: WEEK_3 });
  const heading = (week: Week) =>
    page.getByRole('heading', { level: 2, name: title(week), exact: true });
  await button(page, `Unlink ${title(3)}`).focus();
  await holdKey(page);
  await expect(page.locator('.series-meeting-card')).toHaveCount(2);
  await expect(heading(2)).toBeFocused();
});
