// A confirmed commitment brought into a call's private Loose ends checklist.
// Fictional meetings only; no capture, provider or network request.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type { KeptMeeting } from '../src/lib/meetingHistory';
import { doubleClickInPlace, holdKey } from './fixtures/held-keys';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const PRICING = 'Send revised crate pricing sheet before Thursday.';
const CORRECTED = 'Send the updated Q3 crate pricing to procurement';
const PALLETS = 'Share pallet specs with the harbor warehouse team.';
const PERMIT = 'Confirm harbor permit renewal window.';

const note = (lineNumber: number, text: string) => ({
  kind: 'note' as const,
  lineNumber,
  sectionHeading: 'Action items',
  lineText: `- ${text}`,
});
const confirmed = (
  actionId: string,
  lineNumber: number,
  text: string,
  correction?: { owner?: string; due?: string; text?: string },
) => ({
  actionId,
  notesRevision: 1,
  sources: [note(lineNumber, text)],
  quotedText: text,
  ...(correction ? { correction } : {}),
  status: 'open' as const,
  confirmedAtMs: 1_750_400_000_000,
  updatedAtMs: 1_750_400_000_000,
});

const MEETINGS: Omit<KeptMeeting, 'id' | 'revision'>[] = [
  {
    title: 'Meridian supplier call',
    startedAtMs: 1_750_300_000_000,
    durationMs: 1_800_000,
    sources: 'microphone',
    notes: '',
    meetingNotes: [
      '## Decisions',
      '- Lock in the summer crate pallet sizes.',
      '',
      '## Action items',
      `- ${PRICING}`,
    ].join('\n'),
    notesRevision: 1,
    commitments: [
      confirmed('a1', 5, PRICING, {
        owner: 'Alex Chen',
        due: 'Thu 14 May',
        text: CORRECTED,
      }),
    ],
    cues: [],
    transcript: [{ atMs: 8_000, text: 'I will send the revised pricing.' }],
  },
  {
    title: 'Harbor planning call',
    startedAtMs: 1_750_200_000_000,
    durationMs: 1_500_000,
    sources: 'microphone',
    notes: '',
    meetingNotes: ['## Action items', `- ${PALLETS}`, `- ${PERMIT}`].join('\n'),
    notesRevision: 1,
    commitments: [
      confirmed('b1', 2, PALLETS, { owner: 'Alex' }),
      confirmed('b2', 3, PERMIT),
    ],
    cues: [],
    transcript: [{ atMs: 12_000, text: 'Let us confirm the permit window.' }],
  },
];

async function open(page: Page) {
  await page.addInitScript((saved) => {
    (window as typeof window & { standInMeetings?: unknown }).standInMeetings =
      saved;
  }, MEETINGS);
  await standIn(page);
}

const card = (page: Page, text: string) =>
  page.locator('.commitment-card', { hasText: text });
const panel = (page: Page) => page.getByRole('region', { name: 'Loose ends' });
const rows = (page: Page) => panel(page).locator('.loose-ends-item');

async function choose(page: Page, ...texts: string[]) {
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('tab', { name: /Commitments/ }).click();
  for (const text of texts)
    await card(page, text)
      .getByRole('checkbox', { name: /^Bring to (this|next) call$/ })
      .check();
}

async function chooseAndReturn(page: Page, ...texts: string[]) {
  await choose(page, ...texts);
  await page
    .getByRole('button', {
      name: `Open Loose ends in notebook (${texts.length})`,
    })
    .click();
}

const transcript = (count: number) =>
  Array.from({ length: count }, (_, i) => ({
    id: `r-${i}`,
    atMs: (i + 1) * 12_000,
    speaker: i % 2 ? 'You' : 'Speaker 1',
    text: `Fictional rota line ${i}: who covers the north gate on day ${i + 1}, and who has the spare keys.`,
  }));

const removeSource = (page: Page, title: string) =>
  page.evaluate(
    (name) =>
      window.historyTest.deleteExternal(
        window.historyTest.meetings().find((m) => m.title === name)!.id,
      ),
    title,
  );

test('a chosen commitment is listed with its person, date, quote and meeting, and similar names stay apart', async ({
  page,
}) => {
  await open(page);
  await chooseAndReturn(page, PRICING, PALLETS);

  await expect(panel(page)).toContainText('Private · your next live session');
  await expect(rows(page)).toHaveCount(2);
  await expect(
    panel(page).getByRole('heading', { name: 'Loose ends' }),
  ).toBeFocused();
  const chen = rows(page).filter({ hasText: CORRECTED });
  await expect(
    chen.getByRole('checkbox', {
      name: `${CORRECTED} Owner Alex Chen Due Thu 14 May`,
    }),
  ).not.toBeChecked();
  await expect(chen.locator('.loose-ends-quote')).toHaveText(
    `Quoted from notes ${PRICING}`,
  );
  await expect(chen).toContainText('Meridian supplier call');

  // Nothing is invented: no date here, and no quote repeating the wording.
  const alex = rows(page).filter({ hasText: PALLETS });
  await expect(
    alex.getByRole('checkbox', { name: `${PALLETS} Owner Alex`, exact: true }),
  ).toBeVisible();
  await expect(alex.locator('.loose-ends-quote')).toHaveCount(0);
  await expect(alex).toContainText('Harbor planning call');
});

test('ticking covers it for this call only, and Stop empties the list for the next one', async ({
  page,
}) => {
  await open(page);
  await startLive(page);
  await choose(page, PALLETS);
  await expect(card(page, PALLETS)).toContainText('Bring to this call');
  await page.getByRole('button', { name: /^Open Loose ends/ }).click();
  const before = await page.evaluate(() => window.historyTest.meetings());

  await expect(panel(page)).toContainText('A tick doesn’t close a commitment.');
  await panel(page).getByRole('checkbox').check();
  await expect(panel(page)).toContainText('1/1 covered');
  // Speech and a cue change nothing.
  await panel(page).getByRole('checkbox').uncheck();
  await page.evaluate(
    (text) => window.liveTest.say(text, 'Who shares the pallet specs?'),
    PALLETS,
  );
  await expect(panel(page).getByRole('checkbox')).not.toBeChecked();
  await panel(page).getByRole('checkbox').check();
  expect(await page.evaluate(() => window.historyTest.meetings())).toEqual(
    before,
  );

  await page.evaluate(() =>
    window.liveTest.publish({ status: 'ended', cue: null }),
  );
  await expect(panel(page)).toHaveCount(0);
  await startLive(page);
  await expect(page.getByRole('tab', { name: /Transcript/ })).toBeVisible();
  await expect(panel(page)).toHaveCount(0);
});

for (const width of [390, 1320]) {
  test(`opening the exact line and coming back leaves the call, the ticks and the reading position alone at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 800 });
    await open(page);
    await startLive(page);
    await chooseAndReturn(page, PRICING, PALLETS);
    await rows(page).filter({ hasText: PALLETS }).getByRole('checkbox').check();
    await page.getByRole('tab', { name: /Transcript/ }).click();
    await page.evaluate(
      (lines) => window.liveTest.publish({ transcript: lines }),
      transcript(40),
    );
    const box = page.locator('#transcript-panel');
    await expect(box).toContainText('Fictional rota line 39');
    await box.evaluate((el) => {
      el.scrollTop = 400;
    });
    await expect(page.locator('.transcript-jump-latest')).toBeVisible();
    const top = () => box.evaluate((el) => Math.round(el.scrollTop));
    const page_ = () => page.evaluate(() => Math.round(window.scrollY));
    const source = page.getByRole('button', {
      name: 'Saved note · line 5, Meridian supplier call',
    });
    await source.scrollIntoViewIfNeeded();
    const was = { top: await top(), page: await page_() };
    const calls = await page.evaluate(() => window.microphoneTest.calls.length);

    await source.click();
    const line = page.locator('[data-note-line="5"].is-cited-note-line');
    await expect(line).toBeFocused();
    await expect(line).toContainText(PRICING);
    // The call goes on, and a line arrives meanwhile.
    await page.evaluate(
      (lines) => window.liveTest.publish({ transcript: lines }),
      transcript(41),
    );
    const back = page.getByRole('button', {
      name: 'Back to call',
      exact: true,
    });
    await expect(back).toBeInViewport({ ratio: 1 });
    await back.click();

    await expect(source).toBeFocused();
    await expect(panel(page)).toContainText('1/2 covered');
    await expect(page.getByRole('tab', { name: /Transcript/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(Math.abs((await top()) - was.top)).toBeLessThanOrEqual(1);
    expect(Math.abs((await page_()) - was.page)).toBeLessThanOrEqual(1);
    await expect(page.locator('.transcript-jump-latest-count')).toHaveText(
      '1 new',
    );
    const during = await page.evaluate(
      (from) => window.microphoneTest.calls.slice(from),
      calls,
    );
    // Leaving the saved meeting closes that meeting's own Ask, not the call's.
    expect(
      during.filter(
        (name) =>
          name !== 'cancel_question' && /stop|pause|cancel|start/.test(name),
      ),
    ).toEqual([]);
  });
}

test('someone following the latest line is still following it after a look at the source', async ({
  page,
}) => {
  await open(page);
  await startLive(page);
  await chooseAndReturn(page, PRICING);
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await page.evaluate(
    (lines) => window.liveTest.publish({ transcript: lines }),
    transcript(40),
  );
  await expect(page.locator('#transcript-panel')).toContainText('line 39');
  await expect(page.locator('.transcript-jump-latest')).toHaveCount(0);
  await page.getByRole('button', { name: /^Saved note · line 5/ }).click();
  await page.evaluate(
    (lines) => window.liveTest.publish({ transcript: lines }),
    transcript(42),
  );
  await page.getByRole('button', { name: 'Back to call', exact: true }).click();
  await expect(page.locator('#transcript-panel')).toContainText('line 41');
  await expect
    .poll(() =>
      page
        .locator('#transcript-panel')
        .evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight),
    )
    .toBeLessThanOrEqual(48);
  await expect(page.locator('.transcript-jump-latest')).toHaveCount(0);
});

test('edited notes, closing and deletion each take only that commitment and say so without quoting it', async ({
  page,
}) => {
  await open(page);
  await chooseAndReturn(page, PRICING, PALLETS, PERMIT);
  await expect(rows(page)).toHaveCount(3);
  const alert = panel(page).getByRole('alert');

  // Closed in Meetings, a separate act.
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('tab', { name: /Commitments/ }).click();
  await card(page, PERMIT).getByRole('button', { name: 'Close' }).click();
  await expect(card(page, PERMIT)).toHaveCount(0);
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await expect(alert).toContainText(
    'A commitment left this list. It was closed.',
  );
  await expect(rows(page)).toHaveCount(2);

  // The notes behind one change.
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .locator('button.history-item', { hasText: 'Meridian supplier call' })
    .click();
  await page.getByRole('button', { name: 'Edit meeting notes' }).click();
  await page
    .getByLabel('Edit saved meeting notes')
    .fill('## Action items\n- Send pricing on Friday.');
  await page.getByRole('button', { name: 'Save edit' }).click();
  await expect(page.getByText('Needs reconfirmation (1)')).toBeVisible();
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await expect(alert).toContainText(
    'Its notes changed, so it needs confirming again.',
  );
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page)).toContainText(PALLETS);

  // Its meeting is deleted while the list is on screen.
  await removeSource(page, 'Harbor planning call');
  await expect(alert).toContainText('It or its meeting was deleted.');
  await expect(rows(page)).toHaveCount(0);
  await expect(panel(page)).not.toContainText(/pallet|Harbor|Alex/);

  await startLive(page);
  await expect(rows(page)).toHaveCount(0);
});

test('a session starts with nothing on show until each source has been read again', async ({
  page,
}) => {
  await open(page);
  await chooseAndReturn(page, PRICING);
  await expect(panel(page).getByText(CORRECTED)).toBeVisible();

  // Closed where no change is announced, so only the check at start can tell.
  await page.evaluate(async () => {
    window.historyTest.setAvailability('unavailable');
    window.historyTest.holdNextCommitments();
    await window.liveTest.start();
  });
  await page.waitForFunction(() => window.historyTest.commitmentsHeld());
  await expect(panel(page)).toContainText('Checking…');
  await expect(panel(page).getByText(CORRECTED)).toBeHidden();
  await expect(panel(page).getByRole('checkbox')).toHaveCount(0);

  await page.evaluate(() => window.historyTest.releaseCommitments());
  await expect(panel(page).getByRole('alert')).toContainText(
    'Loose ends couldn’t be read, so none are shown.',
  );
  await expect(rows(page)).toHaveCount(0);
});

test('a slow check never brings back a removed commitment or takes a later choice', async ({
  page,
}) => {
  await open(page);
  await chooseAndReturn(page, PRICING);
  await expect(rows(page)).toHaveCount(1);
  await page.evaluate(() => window.historyTest.holdNextCommitments());
  await removeSource(page, 'Meridian supplier call');
  await page.waitForFunction(() => window.historyTest.commitmentsHeld());
  await panel(page)
    .getByRole('button', { name: /^Remove loose end/ })
    .click();
  await chooseAndReturn(page, PALLETS);
  await expect(rows(page)).toContainText(PALLETS);
  await page.evaluate(async () => {
    window.historyTest.releaseCommitments();
    await new Promise((done) =>
      requestAnimationFrame(() => requestAnimationFrame(done)),
    );
  });
  await expect(rows(page)).toHaveCount(1);
  await expect(panel(page).getByRole('alert')).toHaveCount(0);
});

test('a corrected name reaches the list and keeps the tick', async ({
  page,
}) => {
  await open(page);
  await startLive(page);
  await chooseAndReturn(page, PALLETS);
  await panel(page).getByRole('checkbox').check();
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('tab', { name: /Commitments/ }).click();
  await card(page, PALLETS)
    .getByRole('button', { name: 'Edit', exact: true })
    .click();
  await page.getByLabel('Owner (optional)').fill('Alexa Moreno');
  await page.getByRole('button', { name: 'Save correction' }).click();
  await expect(card(page, PALLETS)).toContainText('Alexa Moreno');
  await expect(
    card(page, PALLETS).getByRole('checkbox', { name: 'Bring to this call' }),
  ).toBeChecked();
  await page.getByRole('button', { name: /^Open Loose ends/ }).click();
  await expect(rows(page)).toContainText('Alexa Moreno');
  await expect(panel(page).getByRole('checkbox')).toBeChecked();
});

test('nothing chosen reaches a command, the saved call, an export or the companion', async ({
  page,
}) => {
  await open(page);
  await startLive(page);
  await chooseAndReturn(page, PRICING);
  await panel(page).getByRole('checkbox').check();
  await page.evaluate(() => window.liveTest.say('The gate rota is done.'));

  const sent = await page.evaluate(() => ({
    history: window.historyTest.calls,
    names: window.microphoneTest.calls,
    stored: JSON.stringify([{ ...localStorage }, { ...sessionStorage }]),
  }));
  // The only history commands that carry a commitment change or read one.
  expect(JSON.stringify(sent.history)).not.toContain(CORRECTED);
  expect(sent.stored).not.toContain('crate pricing');
  expect(
    sent.names.filter((name) =>
      /set_notes|set_focus|set_prior|send_meeting_question|checklist/.test(
        name,
      ),
    ),
  ).toEqual([]);

  const [companion] = await Promise.all([
    page.context().newPage(),
    page.evaluate(() =>
      window.liveTest.publish({ status: 'ended', cue: null }),
    ),
  ]);
  await expect(panel(page)).toHaveCount(0);
  await page.getByRole('button', { name: 'Export Markdown…' }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await expect(page.getByRole('dialog')).not.toContainText(/crate pricing/);
  await standIn(companion, '/?window=cue');
  await expect(companion.getByText('Loose ends')).toHaveCount(0);
});

test('works from the keyboard', async ({ page }) => {
  await open(page);
  await startLive(page);
  await choose(page);
  const bring = card(page, PRICING).getByRole('checkbox');
  await expect(bring).toHaveAccessibleDescription(CORRECTED);
  await bring.focus();
  await page.keyboard.press('Space');
  await expect(bring).toBeChecked();
  await page.getByRole('button', { name: /^Open Loose ends/ }).focus();
  await page.keyboard.press('Enter');
  await expect(
    panel(page).getByRole('heading', { name: 'Loose ends' }),
  ).toBeFocused();
  await panel(page).getByRole('checkbox').focus();
  await page.keyboard.press('Space');
  await expect(panel(page)).toContainText('1/1 covered');
  await panel(page)
    .getByRole('button', { name: /^Saved note/ })
    .focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('[data-note-line="5"]')).toBeFocused();
  await page.getByRole('button', { name: 'Back to call' }).focus();
  await page.keyboard.press('Enter');
  await expect(
    panel(page).getByRole('button', { name: /^Saved note/ }),
  ).toBeFocused();
});

for (const width of [390, 1320]) {
  test(`fits and passes the accessibility scan at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await open(page);
    await startLive(page);
    await choose(page, PRICING, PALLETS, PERMIT);
    const fits = async (scope: string) => {
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth - innerWidth,
        ),
      ).toBeLessThanOrEqual(0);
      const { violations } = await new AxeBuilder({ page })
        .include(scope)
        .analyze();
      expect(violations).toEqual([]);
    };
    await fits('.commitments-view');
    await page.getByRole('button', { name: /^Open Loose ends/ }).click();
    await rows(page).first().getByRole('checkbox').check();
    await fits('.loose-ends-panel');
    await removeSource(page, 'Harbor planning call');
    await expect(panel(page).getByRole('alert')).toContainText(
      '2 commitments left this list.',
    );
    await fits('.loose-ends-panel');
  });
}

const removeRow = (page: Page, text: string) =>
  panel(page).getByRole('button', { name: `Remove loose end: ${text}` });

test('focus goes to the next row when one is removed, and out of the list with the last', async ({
  page,
}) => {
  await open(page);
  await startLive(page);
  await chooseAndReturn(page, PRICING, PALLETS, PERMIT);
  await removeRow(page, PALLETS).focus();
  await holdKey(page);
  await expect(rows(page)).toHaveCount(2);
  await expect(removeRow(page, PERMIT)).toBeFocused();
  // The last row's neighbour is the one before it.
  await page.keyboard.press('Enter');
  await expect(rows(page)).toHaveCount(1);
  await expect(removeRow(page, CORRECTED)).toBeFocused();
  // Too soon to have been meant for this row.
  await page.keyboard.press('Enter');
  await page.waitForTimeout(650);
  await expect(rows(page)).toHaveCount(1);
  await page.keyboard.press('Enter');
  await expect(panel(page)).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Notebook', exact: true }).first(),
  ).toBeFocused();
});

test('a double click removes one row, and Clear and Dismiss leave focus on the page', async ({
  page,
}) => {
  await open(page);
  await startLive(page);
  await chooseAndReturn(page, PRICING, PALLETS, PERMIT);
  await doubleClickInPlace(page, removeRow(page, PALLETS));
  await page.waitForTimeout(650);
  await expect(rows(page)).toHaveCount(2);

  await removeSource(page, 'Meridian supplier call');
  await expect(panel(page).getByRole('alert')).toBeVisible();
  await panel(page).getByRole('button', { name: 'Dismiss' }).press('Enter');
  await expect(panel(page).getByRole('alert')).toHaveCount(0);
  await expect(
    panel(page).getByRole('heading', { name: 'Loose ends' }),
  ).toBeFocused();

  await panel(page).getByRole('button', { name: 'Clear' }).press('Enter');
  await expect(panel(page)).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Notebook', exact: true }).first(),
  ).toBeFocused();
});

test('the checklist stands clear of the line under the cues', async ({
  page,
}) => {
  await open(page);
  await startLive(page);
  await chooseAndReturn(page, PRICING);
  const above = (await page.locator('.companion-footnote').boundingBox())!;
  const box = (await panel(page).boundingBox())!;
  expect(box.y - (above.y + above.height)).toBeGreaterThanOrEqual(24);
});

for (const width of [390, 1320])
  test(`at ${width} px a loose end shows its meeting's date alone, on one line, and one line of help`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page);
    await startLive(page);
    await chooseAndReturn(page, PRICING);
    await expect(rows(page).locator('.loose-ends-source')).toHaveText(
      /^Meridian supplier call · Jun (18|19), 2025$/,
    );
    const lines = (selector: string) =>
      panel(page)
        .locator(selector)
        .evaluate((element) => {
          const range = document.createRange();
          range.selectNodeContents(element);
          return new Set(
            [...range.getClientRects()].map(({ top }) => Math.round(top)),
          ).size;
        });
    expect(await lines('.loose-ends-day')).toBe(1);
    expect(await lines('.loose-ends-help')).toBe(1);
  });
