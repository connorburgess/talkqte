// Undo after removing a commitment, in Meetings → Commitments and in a saved
// meeting's Confirm commitments. Fictional meetings only.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { doubleClickInPlace, holdKey } from './fixtures/held-keys';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const TITLE = 'Fictional orchard call';
const DEPOSIT = 'I will refund the Larch Lane deposit by the 14th.';
const NOT_SAVED = 'The meeting could not be saved. Nothing was changed.';
/** Longer than the time in which a press is taken for the one before it. */
const SETTLED_MS = 650;
const settle = (page: Page) => page.waitForTimeout(SETTLED_MS);

/** Four commitments: an open one, a corrected one, a closed one and one from
 * a marked line. */
async function open(page: Page) {
  await page.addInitScript(
    ({ title, deposit }) => {
      const win = window as unknown as Record<string, unknown>;
      const actions = ['Prune.', 'Water.', 'Mulch.'];
      win.standInAutoPriorContext = false;
      win.standInMeetings = [
        {
          title,
          startedAtMs: 1_750_300_000_000,
          durationMs: 1_800_000,
          sources: 'both',
          notes: '',
          meetingNotes: `## Action items\n${actions.map((a) => `- ${a}`).join('\n')}`,
          notesRevision: 1,
          commitments: actions.map((text, index) => ({
            actionId: `o${index}`,
            notesRevision: 1,
            sources: [
              {
                kind: 'note',
                lineNumber: index + 2,
                sectionHeading: 'Action items',
                lineText: `- ${text}`,
              },
            ],
            quotedText: text,
            ...(index === 1
              ? {
                  correction: {
                    owner: 'Rowan',
                    due: 'Thursday',
                    text: 'Water twice.',
                  },
                }
              : {}),
            status: index === 2 ? 'closed' : 'open',
            confirmedAtMs: 1_750_400_000_000 - index,
            updatedAtMs: 1_750_400_100_000 - index,
            ...(index === 2 ? { closedAtMs: 1_750_400_100_000 } : {}),
          })),
          cues: [],
          transcript: [{ atMs: 8_000, text: deposit, marked: true }],
        },
      ];
      win.standInLineCommitments = [{ title, index: 0, owner: 'Priya' }];
    },
    { title: TITLE, deposit: DEPOSIT },
  );
  await standIn(page);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
}

const tab = (page: Page) => page.getByRole('tab', { name: /Commitments/ });
const openMeeting = (page: Page) =>
  page.locator('button.history-item', { hasText: TITLE }).click();
async function toCommitments(page: Page, filter = 'All') {
  await tab(page).click();
  await page.getByRole('button', { name: filter, exact: true }).click();
  await expect(cards(page).first()).toBeVisible();
}
const cards = (page: Page) => page.locator('.commitment-card');
const card = (page: Page, text: string) =>
  cards(page).filter({ hasText: text });
const panel = (page: Page) => page.locator('.meeting-commitments');
const rows = (page: Page) => panel(page).locator('.commitment-row');
const row = (page: Page, text: string) => rows(page).filter({ hasText: text });
const press = (
  within: ReturnType<typeof card>,
  name: 'Remove' | 'Close' | 'Reopen' | 'Confirm',
) => within.getByRole('button', { name, exact: true });
const undo = (page: Page) => page.getByRole('button', { name: 'Undo' });
const said = (page: Page) =>
  page.getByRole('status').filter({ has: undo(page) });
const stored = (page: Page) =>
  page.evaluate((title) => window.historyTest.storedCommitments(title), TITLE);
const order = (page: Page) =>
  cards(page).evaluateAll((all) =>
    all.map(
      (one) => one.querySelector('.commitment-primary-text')!.textContent,
    ),
  );
const failNext = (page: Page, message: string) =>
  page.evaluate((text) => window.historyTest.failNext(text), message);
const sent = (page: Page, command: string) =>
  page.evaluate(
    (name) =>
      window.historyTest.calls
        .filter((call) => call.command === name)
        .map((call) => call.args),
    command,
  );
async function editNotes(page: Page, notes: string) {
  await page.getByRole('button', { name: 'Edit meeting notes' }).click();
  await page.getByLabel('Edit saved meeting notes').fill(notes);
  await page.getByRole('button', { name: 'Save edit' }).click();
  // Saving hands the focus to the notes a moment later.
  await expect(
    page.getByRole('heading', { name: 'Meeting notes', exact: true }),
  ).toBeFocused();
}

for (const [name, text, message] of [
  ['an open', 'Prune.', 'Commitment removed.'],
  ['a corrected', 'Water twice.', 'Commitment for Rowan removed.'],
  ['a closed', 'Mulch.', 'Commitment removed.'],
  ['a marked-line', DEPOSIT, 'Commitment for Priya removed.'],
])
  test(`in Commitments ${name} commitment comes back as it was`, async ({
    page,
  }) => {
    await open(page);
    await toCommitments(page);
    const before = [await stored(page), await order(page)];
    const badge = await tab(page).textContent();
    await press(card(page, text), 'Remove').press('Enter');
    await expect(cards(page)).toHaveCount(3);
    await expect(undo(page)).toBeFocused();
    await expect(undo(page)).toHaveAccessibleDescription(message);
    await expect(said(page)).toHaveText(`${message} Undo`);
    await expect(tab(page)).toHaveText(
      name === 'a closed' ? badge! : 'Commitments2',
    );

    await settle(page);
    await page.keyboard.press('Enter');
    await expect(card(page, text)).toBeFocused();
    await expect(undo(page)).toHaveCount(0);
    expect([await stored(page), await order(page)]).toEqual(before);
    await expect(tab(page)).toHaveText(badge!);
    // Only what names it is sent.
    const [{ id, ...rest }] = (await sent(
      page,
      'undo_remove_meeting_commitment',
    )) as { id: object }[];
    expect(rest).toEqual({});
    expect(Object.keys(id).sort()).toEqual([
      'actionId',
      'meetingId',
      'notesRevision',
    ]);
  });

test('in a saved meeting both lists give the commitment back in its place', async ({
  page,
}) => {
  await open(page);
  await openMeeting(page);
  const before = await stored(page);
  await press(row(page, 'Water twice.'), 'Remove').press('Enter');
  await expect(undo(page)).toBeFocused();
  await expect(said(page)).toHaveText('Commitment for Rowan removed. Undo');
  await expect(row(page, 'Water.')).toContainText('Unconfirmed');
  await settle(page);
  await page.keyboard.press('Enter');
  await expect(row(page, 'Water twice.')).toBeFocused();
  await expect(undo(page)).toHaveCount(0);
  expect(await stored(page)).toEqual(before);

  // All three need confirming again, and no action item is left.
  await editNotes(page, '## Decisions\n- Prune in March.');
  await expect(rows(page)).toHaveCount(3);
  await press(row(page, 'Water twice.'), 'Remove').click();
  await expect(rows(page)).toHaveCount(2);
  await settle(page);
  await undo(page).click();
  await expect(rows(page).nth(1)).toContainText('Water twice.');
  await expect(rows(page).nth(1)).toBeFocused();
  expect(await stored(page)).toEqual(before);

  // The last one of the section can be brought back too.
  for (const left of [2, 1, 0]) {
    await settle(page);
    await press(rows(page).first(), 'Remove').click();
    await expect(rows(page)).toHaveCount(left);
  }
  await expect(undo(page)).toBeFocused();
  await settle(page);
  await undo(page).click();
  await expect(rows(page)).toHaveCount(1);
  await expect(row(page, 'Mulch.')).toBeFocused();
});

test('Undo is for the last removal and ends when the page is left', async ({
  page,
}) => {
  await open(page);
  await toCommitments(page);
  await press(card(page, 'Prune.'), 'Remove').click();
  await expect(said(page)).toHaveText('Commitment removed. Undo');
  await settle(page);
  // Another action leaves it.
  await press(card(page, DEPOSIT), 'Close').click();
  await expect(card(page, DEPOSIT)).toContainText('Closed');
  await expect(undo(page)).toHaveCount(1);
  await press(card(page, 'Water twice.'), 'Remove').click();
  await expect(said(page)).toHaveText('Commitment for Rowan removed. Undo');
  await expect(undo(page)).toHaveCount(1);

  await page.getByRole('tab').first().click();
  await toCommitments(page);
  await expect(undo(page)).toHaveCount(0);

  await page.getByRole('tab').first().click();
  await openMeeting(page);
  await press(row(page, 'Mulch.'), 'Remove').click();
  await expect(undo(page)).toBeFocused();
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await openMeeting(page);
  await expect(rows(page)).toHaveCount(3);
  await expect(undo(page)).toHaveCount(0);
});

test('a removal in Marks ends Undo in Confirm commitments', async ({
  page,
}) => {
  await open(page);
  await openMeeting(page);
  const marks = page.getByRole('region', { name: /^Marks \(/ });
  await page.evaluate(
    (title) =>
      window.historyTest.changeLine(title, 0, { text: 'Other words.' }),
    TITLE,
  );
  const lost = marks.getByRole('button', {
    name: 'Remove commitment for Priya',
  });
  await expect(lost).toBeVisible();
  await press(row(page, 'Mulch.'), 'Remove').click();
  await expect(undo(page)).toBeFocused();
  await settle(page);
  await lost.click();
  await expect(marks.getByRole('status')).toHaveText(
    'Commitment for Priya removed.',
  );
  await expect(undo(page)).toHaveCount(0);
});

test('confirming the same line again ends Undo', async ({ page }) => {
  await open(page);
  await openMeeting(page);
  await press(row(page, 'Mulch.'), 'Remove').click();
  await expect(undo(page)).toBeFocused();
  await settle(page);
  await press(row(page, 'Mulch.'), 'Confirm').click();
  await expect(row(page, 'Mulch.')).toContainText('Open');
  await expect(undo(page)).toHaveCount(0);
});

for (const where of ['Commitments', 'Confirm commitments'] as const) {
  const start = async (page: Page) => {
    await open(page);
    if (where === 'Commitments') await toCommitments(page);
    else await openMeeting(page);
  };
  const list = where === 'Commitments' ? cards : rows;

  for (const how of ['double click', 'held Enter', 'double Enter'] as const)
    test(`in ${where} a ${how} on Remove removes one and leaves Undo alone`, async ({
      page,
    }) => {
      await start(page);
      const remove = press(list(page).first(), 'Remove');
      if (how === 'double click') await doubleClickInPlace(page, remove);
      else {
        await remove.focus();
        if (how === 'held Enter') await holdKey(page);
        else {
          await page.keyboard.press('Enter');
          await expect(undo(page)).toBeFocused();
          await page.keyboard.press('Enter');
        }
      }
      await settle(page);
      await expect(undo(page)).toBeFocused();
      expect(await sent(page, 'remove_meeting_commitment')).toHaveLength(1);
      expect(await sent(page, 'undo_remove_meeting_commitment')).toEqual([]);
    });

  test(`in ${where} an Undo that cannot be written stays and works when tried again`, async ({
    page,
  }) => {
    await start(page);
    const before = await stored(page);
    await press(list(page).filter({ hasText: 'Prune.' }), 'Remove').click();
    await expect(undo(page)).toBeFocused();
    const removed = await stored(page);
    await settle(page);
    await failNext(page, NOT_SAVED);
    await page.keyboard.press('Enter');
    await expect(page.getByRole('alert')).toHaveText(NOT_SAVED);
    await expect(undo(page)).toBeFocused();
    expect(await stored(page)).toEqual(removed);

    // A slow write is asked for once and keeps the focus on Undo.
    await page.evaluate(() =>
      window.historyTest.holdNextWrite('undo_remove_meeting_commitment'),
    );
    await page.keyboard.press('Enter');
    await expect
      .poll(() => page.evaluate(() => window.historyTest.writeHeld()))
      .toBe(true);
    await expect(undo(page)).toHaveAttribute('aria-disabled', 'true');
    await expect(undo(page)).toBeFocused();
    await page.keyboard.press('Enter');
    await page.evaluate(() => window.historyTest.releaseWrite());
    await expect(list(page).filter({ hasText: 'Prune.' })).toBeFocused();
    await expect(page.getByRole('alert')).toHaveCount(0);
    expect(await stored(page)).toEqual(before);
    // The one that failed and the slow one.
    expect(await sent(page, 'undo_remove_meeting_commitment')).toHaveLength(2);
  });

  test(`in ${where} Close and Reopen keep the focus through a slow write and a failed one`, async ({
    page,
  }) => {
    await start(page);
    const item = list(page).filter({ hasText: 'Prune.' });
    const hold = () =>
      page.evaluate(() =>
        window.historyTest.holdNextWrite('update_meeting_commitment'),
      );
    const release = () =>
      page.evaluate(() => window.historyTest.releaseWrite());
    for (const [name, then] of [
      ['Close', 'Reopen'],
      ['Reopen', 'Close'],
    ] as const) {
      await hold();
      await press(item, name).press('Enter');
      await expect(press(item, name)).toHaveAttribute('aria-disabled', 'true');
      await expect(press(item, name)).toBeFocused();
      await release();
      await expect(press(item, then)).toHaveAttribute('aria-disabled', 'false');
      await expect(item).toBeFocused();
    }
    await hold();
    await press(item, 'Close').press('Enter');
    await expect(press(item, 'Close')).toHaveAttribute('aria-disabled', 'true');
    await failNext(page, NOT_SAVED);
    await release();
    await expect(page.getByRole('alert')).toHaveText(NOT_SAVED);
    await expect(press(item, 'Close')).toBeFocused();
  });
}

test('a refused Undo says why, changes nothing and is not offered again', async ({
  page,
}) => {
  await open(page);
  const filter = page.getByRole('button', { name: 'All', exact: true });
  const refused = async (text: string, meanwhile: () => Promise<unknown>) => {
    await press(card(page, text), 'Remove').click();
    await expect(undo(page)).toBeFocused();
    await settle(page);
    await meanwhile();
    await undo(page).click();
    await expect(undo(page)).toHaveCount(0);
    await expect(filter).toBeFocused();
  };
  await toCommitments(page);
  await refused(DEPOSIT, () =>
    page.evaluate(
      (title) => window.historyTest.keepLineElsewhere(title, 0, 'Sasha'),
      TITLE,
    ),
  );
  await expect(page.getByRole('alert')).toHaveText(
    'That line has another commitment now, so nothing was changed.',
  );
  await expect(card(page, DEPOSIT)).toContainText('Sasha');

  await refused('Mulch.', () =>
    page.evaluate(
      (title) => window.historyTest.fillCommitments(title, 199),
      TITLE,
    ),
  );
  await expect(page.getByRole('alert')).toHaveText(
    'This meeting already has 200 commitments, so nothing was changed.',
  );

  await refused(DEPOSIT, () =>
    page.evaluate(async () => {
      const [{ id }] = window.historyTest.meetings();
      await window.historyTest.deleteExternal(id);
    }),
  );
  await expect(page.getByRole('alert')).toHaveText(
    'That meeting is no longer saved.',
  );
  await expect(cards(page)).toHaveCount(0);
});

test('Undo after the source changed says where the commitment is', async ({
  page,
}) => {
  await open(page);
  await toCommitments(page);
  const status = page.getByRole('status').filter({ hasText: 'restored' });
  await press(card(page, DEPOSIT), 'Remove').click();
  await expect(undo(page)).toBeFocused();
  await settle(page);
  await page.evaluate(
    (title) =>
      window.historyTest.changeLine(title, 0, { text: 'Other words.' }),
    TITLE,
  );
  await undo(page).click();
  await expect(status).toHaveText(
    'Commitment restored. Its line changed, so it is shown only in its meeting.',
  );
  await expect(status).toBeVisible();
  await expect(cards(page)).toHaveCount(3);
  await expect(
    page.getByRole('button', { name: 'All', exact: true }),
  ).toBeFocused();

  // The filter was changed before Undo.
  await settle(page);
  await press(card(page, 'Prune.'), 'Remove').click();
  await expect(status).toHaveCount(0);
  await settle(page);
  await page.getByRole('button', { name: 'Closed', exact: true }).click();
  await expect(cards(page)).toHaveCount(1);
  await undo(page).click();
  await expect(status).toHaveText(
    'Commitment restored. This filter leaves it out.',
  );
  await page.getByRole('button', { name: 'Open', exact: true }).click();
  await expect(status).toHaveCount(0);
  await expect(card(page, 'Prune.')).toHaveCount(1);
});

test('Undo after the notes changed asks for reconfirmation', async ({
  page,
}) => {
  await open(page);
  await openMeeting(page);
  await press(row(page, 'Prune.'), 'Remove').click();
  await expect(undo(page)).toBeFocused();
  await editNotes(page, '## Action items\n- Prune hard.');
  await expect(rows(page)).toHaveCount(3);
  await undo(page).click();
  const stale = panel(page).getByRole('region', {
    name: 'Needs reconfirmation (3)',
  });
  await expect(stale.getByRole('listitem').first()).toContainText('Prune.');
  await expect(stale.getByRole('listitem').first()).toBeFocused();
});

test('its tick for the next call comes back', async ({ page }) => {
  await open(page);
  await toCommitments(page, 'Open');
  const tick = card(page, 'Prune.').getByRole('checkbox');
  await tick.click();
  await expect(tick).toBeChecked();
  const link = page.getByRole('button', { name: /^Open Loose ends/ });
  await expect(link).toBeVisible();
  await press(card(page, 'Prune.'), 'Remove').click();
  await expect(link).toHaveCount(0);
  await settle(page);
  await undo(page).click();
  await expect(tick).toBeChecked();
  await link.click();
  await expect(page.getByText('left this list')).toHaveCount(0);
  await expect(page.getByText('Prune.').first()).toBeVisible();
});

for (const width of [390, 1320])
  test(`Undo fits and has no accessibility faults at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page);
    for (const view of ['.commitments-view', '.meeting-commitments']) {
      if (view === '.commitments-view') await toCommitments(page);
      else {
        await page.getByRole('tab').first().click();
        await openMeeting(page);
      }
      const remove = page
        .locator(`${view} li`)
        .filter({ hasText: /Water|Mulch/ })
        .getByRole('button', { name: 'Remove', exact: true });
      await remove.first().click();
      await expect(undo(page)).toBeInViewport();
      const box = (await undo(page).boundingBox())!;
      expect(Math.min(box.width, box.height)).toBeGreaterThanOrEqual(44);
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= window.innerWidth,
        ),
      ).toBe(true);
      const { violations } = await new AxeBuilder({ page })
        .include(view)
        .analyze();
      expect(violations).toEqual([]);
      if (process.env.UNDO_SHOTS)
        await page.screenshot({
          path: `${process.env.UNDO_SHOTS}/undo-commitment-${view.slice(1)}-${width}.png`,
        });
    }
  });
