// A marked line kept as a commitment: the Marks section of a saved meeting,
// Meetings → Commitments, the in-call checklist and the page after Stop.
// Fictional meetings only; no capture, provider or network request.
import { readFileSync } from 'node:fs';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import {
  COMMITMENT_EXISTS_MESSAGE,
  LINE_COMMITMENT_TWIN_MESSAGE,
  type KeptMeeting,
} from '../src/lib/meetingHistory';
import { heldArrowIsLeftAlone, holdKey } from './fixtures/held-keys';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-microphone';

const TITLE = 'Fictional allotment committee';
const OTHER = 'Fictional seed swap';
const DEPOSIT = 'I will refund the Larch Lane deposit by the 14th.';
const METER = 'Let me check the water meter reading on Sunday.';
const SHED =
  'If the shed roof is not fixed before the frost we should move the tools into the hall, ask the council for the spare tarpaulin, and tell everyone on the list where the keys are kept.';
const CHANGED = 'Words that were never marked or kept.';
const filler = (count: number, from: number) =>
  Array.from({ length: count }, (_, index) => ({
    atMs: from + index * 9_000,
    label: 'them' as const,
    speakerId: index % 2,
    text: `Fictional remark ${index + 1} about the compost bays.`,
  }));
type Line = KeptMeeting['transcript'][number];
const LINES: Line[] = [
  { atMs: 4_000, label: 'them', speakerId: 0, text: DEPOSIT, marked: true },
  ...filler(3, 60_000),
  { atMs: 724_000, label: 'you', text: METER, marked: true },
  { atMs: 725_000, label: 'you', text: 'A likely echo.', echo: true },
  { atMs: 1_292_000, label: 'them', speakerId: 1, text: SHED, marked: true },
];
/** Where each marked line sits in `LINES`. */
const AT = { deposit: 0, meter: 4, shed: 6 };
const TWINS: Line[] = [
  { atMs: 4_000, text: DEPOSIT, marked: true },
  { atMs: 4_000, text: DEPOSIT, marked: true },
  { atMs: 9_000, text: METER, marked: true },
];

const meeting = (
  title: string,
  transcript: Line[],
  startedAtMs: number,
): Omit<KeptMeeting, 'id' | 'revision'> => ({
  title,
  startedAtMs,
  durationMs: 1_925_000,
  sources: 'both',
  notes: '',
  speakerNames: { 0: 'Priya', 1: 'Sasha' },
  transcript,
  cues: [],
});

async function open(page: Page, lines = LINES) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.addInitScript(
    (saved) => {
      const win = window as unknown as Record<string, unknown>;
      win.standInAutoPriorContext = false;
      win.standInMeetings = saved;
    },
    [
      meeting(TITLE, lines, Date.UTC(2026, 4, 15, 14)),
      meeting(
        OTHER,
        [{ atMs: 2_000, text: 'Bring spare envelopes.' }],
        Date.UTC(2026, 4, 8, 14),
      ),
    ],
  );
  await standIn(page);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await openMeeting(page);
}

const openMeeting = (page: Page) =>
  page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: new RegExp('^' + TITLE) })
    .click();
/** Leaves the meeting and opens it again, as the person would. */
async function again(page: Page) {
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await openMeeting(page);
  // Opening a meeting ignores a second click where its row was, for as long
  // as a double click takes. No person presses the next control that soon.
  await page.waitForTimeout(SETTLED_MS);
}
const section = (page: Page) => page.getByRole('region', { name: /^Marks \(/ });
const rowAt = (page: Page, index: number) =>
  section(page).locator(`[data-mark-index="${index}"]`);
const action = (page: Page, time: string) =>
  section(page).getByRole('button', {
    name: `Keep as commitment: line at ${time}`,
  });
const form = (page: Page) =>
  section(page).getByRole('form', { name: /^Keep the line at/ });
const who = (page: Page) => form(page).getByRole('textbox', { name: 'Owner' });
const due = (page: Page) =>
  form(page).getByRole('textbox', { name: 'Due (optional)' });
// By its kind: it reads "Keeping…" while the write is on its way.
const save = (page: Page) => form(page).locator('button[type="submit"]');
/** The saved transcript's line at this place, where a jump puts focus. */
const transcriptLine = (page: Page, index: number) =>
  page.locator(`[id$="-saved-line-${index}"]`);
const said = (page: Page) => section(page).getByRole('status');
const undo = (page: Page) =>
  section(page).getByRole('button', { name: 'Undo' });
const lost = (page: Page) => section(page).locator('.saved-marks-lost');
const stored = (page: Page) =>
  page.evaluate((title) => window.historyTest.lineCommitments(title), TITLE);
const sent = (page: Page, command: string) =>
  page.evaluate(
    (name) =>
      window.historyTest.calls.filter((call) => call.command === name).length,
    command,
  );
const tab = (page: Page) => page.getByRole('tab', { name: /Commitments/ });
/** From an open meeting to Meetings → Commitments. */
async function toCommitments(page: Page) {
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await tab(page).click();
}
/** Longer than the time in which a press is taken for the one before it. */
const SETTLED_MS = 650;
const card = (page: Page, text: string) =>
  page.locator('.commitment-card', { hasText: text });
const fits = (page: Page) =>
  page.evaluate(
    () => document.documentElement.scrollWidth <= window.innerWidth,
  );

async function keep(page: Page, time: string, owner: string, when = '') {
  await action(page, time).click();
  await who(page).fill(owner);
  if (when) await due(page).fill(when);
  await save(page).click();
  await expect(said(page)).toContainText(`Kept as a commitment for ${owner}.`);
  // For as long as a double click takes, a click where Keep commitment was
  // does nothing. No person presses the next control that soon.
  await page.waitForTimeout(SETTLED_MS);
}

/** Changes a saved line as an update of the meeting would. */
const changeLine = (
  page: Page,
  index: number,
  change: Partial<Line>,
  quiet = false,
) =>
  page.evaluate(
    ([title, at, to, silent]) =>
      window.historyTest.changeLine(
        title as string,
        at as number,
        to as Partial<Line>,
        silent as boolean,
      ),
    [TITLE, index, change, quiet] as const,
  );

test('the page and Rust say the same thing about lines with the same time and words', () => {
  const rust = readFileSync('src-tauri/src/meeting_history.rs', 'utf8');
  expect(rust).toContain(`"${LINE_COMMITMENT_TWIN_MESSAGE}"`);
  expect(rust).toContain(`"${COMMITMENT_EXISTS_MESSAGE}"`);
});

for (const width of [390, 1320]) {
  test(`a marked line is kept as a commitment and listed with its line at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page);
    // Before the person acts, a mark is only a mark.
    await expect(section(page).getByRole('listitem')).toHaveCount(3);
    await expect(section(page)).not.toContainText('Commitment');
    await expect(action(page, '0:04')).toBeVisible();
    await expect(action(page, '12:04')).toBeVisible();
    await expect(action(page, '21:32')).toBeVisible();
    const height = async (index: number) =>
      (await rowAt(page, index).locator('.saved-mark-row').boundingBox())!
        .height;
    const before = await height(AT.meter);

    await action(page, '12:04').click();
    await expect(who(page)).toBeFocused();
    await expect(form(page)).toContainText(
      'You are keeping this line as a commitment. TalkQTE has not checked what the line means.',
    );
    expect(await fits(page)).toBe(true);
    await who(page).fill('Priya');
    await due(page).fill('Sunday');
    await save(page).click();

    await expect(form(page)).toHaveCount(0);
    await expect(rowAt(page, AT.meter)).toContainText(
      'Commitment · Priya · Open',
    );
    await expect(action(page, '12:04')).toHaveCount(0);
    await expect(said(page)).toHaveText(
      'Kept as a commitment for Priya. It is listed in Commitments. Undo',
    );
    await expect(
      rowAt(page, AT.meter).locator('.saved-mark-line'),
    ).toBeFocused();
    // The row is as tall with its tag as it was with its action.
    expect(await height(AT.meter)).toBe(before);
    expect(await height(AT.deposit)).toBe(before);
    expect(await stored(page)).toMatchObject([
      {
        atMs: 724_000,
        line: AT.meter,
        correction: { owner: 'Priya', due: 'Sunday' },
        status: 'open',
      },
    ]);
    expect(await fits(page)).toBe(true);
    await page.waitForTimeout(SETTLED_MS);
    // A name as long as the field allows gives way to the row.
    await keep(page, '0:04', 'Priya Raman-Okonkwo of the allotment committee');
    await expect(rowAt(page, AT.deposit)).toContainText('· Open');
    expect(await fits(page)).toBe(true);
    expect(await height(AT.deposit)).toBe(before);
    for (const button of await section(page).getByRole('button').all()) {
      const box = (await button.boundingBox())!;
      expect(box.height, await button.innerText()).toBeGreaterThanOrEqual(44);
    }
    const scan = await new AxeBuilder({ page })
      .include('.saved-marks')
      .analyze();
    expect(scan.violations).toEqual([]);

    // It is an ordinary commitment from here: listed, counted, and its
    // words are the line's, labelled as such.
    await toCommitments(page);
    await expect(tab(page)).toContainText('2');
    const kept = card(page, METER);
    await expect(kept).toContainText('Marked line');
    await expect(kept).not.toContainText('Quoted from notes');
    await expect(kept).toContainText('Priya');
    await expect(kept).toContainText('Sunday');
    expect(await fits(page)).toBe(true);
    await kept.getByRole('button', { name: 'Transcript 12:04' }).click();
    await expect(transcriptLine(page, AT.meter)).toBeFocused();
    await expect(transcriptLine(page, AT.meter)).toContainText(METER);
  });
}

test('a mark alone never makes a commitment', async ({ page }) => {
  await open(page);
  await section(page)
    .getByRole('button', { name: 'Remove mark at 0:04' })
    .click();
  await undo(page).click();
  await action(page, '0:04').click();
  await who(page).fill('Priya');
  await form(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(action(page, '0:04')).toBeFocused();
  await again(page);
  await expect(section(page)).not.toContainText('Commitment');
  expect(await stored(page)).toEqual([]);
  expect(await sent(page, 'keep_line_commitment')).toBe(0);
  await toCommitments(page);
  await expect(page.getByText('No open commitments')).toBeVisible();
});

test('works from the keyboard, with focus where the next step is', async ({
  page,
  browserName,
}) => {
  await open(page);
  // WebKit does not focus a button on a click.
  await action(page, '0:04').focus();
  await page.keyboard.press('Enter');
  await expect(who(page)).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(form(page)).toHaveCount(0);
  await expect(action(page, '0:04')).toBeFocused();

  await page.keyboard.press('Enter');
  await expect(who(page)).toBeFocused();
  // Nothing typed: it says so and stays.
  await page.keyboard.press('Enter');
  await expect(form(page)).toContainText('Type who this is for.');
  await expect(who(page)).toHaveAttribute('aria-invalid', 'true');
  await expect(who(page)).toBeFocused();
  await who(page).fill('   ');
  await page.keyboard.press('Enter');
  await expect(form(page)).toContainText('Type who this is for.');
  expect(await sent(page, 'keep_line_commitment')).toBe(0);

  await who(page).fill('Priya');
  await expect(who(page)).not.toHaveAttribute('aria-invalid', 'true');
  // macOS WebKit moves between text fields and buttons with Option.
  const alt =
    browserName === 'webkit' && process.platform === 'darwin' ? 'Alt+' : '';
  await page.keyboard.press(`${alt}Tab`);
  await expect(due(page)).toBeFocused();
  await page.keyboard.type('the 14th');
  await page.keyboard.press('Enter');
  await expect(said(page)).toContainText('Kept as a commitment for Priya.');
  await expect(
    rowAt(page, AT.deposit).locator('.saved-mark-line'),
  ).toBeFocused();
  expect(await stored(page)).toMatchObject([
    { correction: { owner: 'Priya', due: 'the 14th' } },
  ]);

  // Undo is one press away, and gives the line its action back.
  await page.waitForTimeout(SETTLED_MS);
  await undo(page).focus();
  await page.keyboard.press('Enter');
  await expect(said(page)).toHaveText('Commitment for Priya removed.');
  await expect(action(page, '0:04')).toBeFocused();
  expect(await stored(page)).toEqual([]);
});

test('one intent makes one commitment: a double click, a held Enter, a slow write and a second form', async ({
  page,
}) => {
  await open(page);
  // A double click on the action opens one form and keeps nothing.
  await action(page, '0:04').dblclick();
  await expect(form(page)).toHaveCount(1);
  await expect(who(page)).toBeFocused();
  expect(await sent(page, 'keep_line_commitment')).toBe(0);
  // Pressed again with something typed: the form is the same one.
  await who(page).fill('Pri');
  await due(page).focus();
  await action(page, '0:04').click();
  await expect(who(page)).toBeFocused();
  await expect(who(page)).toHaveValue('Pri');

  // A double click on Keep commitment whose second click comes after the
  // write: the form has gone, and the next row's line is under the pointer.
  // It is not opened.
  await who(page).fill('Priya');
  const press = await save(page).boundingBox();
  const at = [press!.x + press!.width / 2, press!.y + press!.height / 2];
  await page.mouse.click(at[0], at[1]);
  await expect(said(page)).toContainText('Kept as a commitment for Priya.');
  await expect(form(page)).toHaveCount(0);
  const under = await page.evaluate(([x, y]) => {
    const line = document
      .elementFromPoint(x, y)
      ?.closest('button.saved-mark-line');
    return Number(
      line?.closest<HTMLElement>('[data-mark-index]')?.dataset.markIndex ?? -1,
    );
  }, at);
  expect(under).toBeGreaterThan(AT.deposit);
  await page.mouse.click(at[0], at[1]);
  await page.waitForTimeout(200);
  await expect(
    page.getByRole('button', { name: 'Back to meetings' }),
  ).toBeVisible();
  await expect(transcriptLine(page, under)).not.toBeFocused();
  await expect(section(page).getByRole('listitem')).toHaveCount(3);
  expect(await stored(page)).toHaveLength(1);
  // Once a double click is over, the same place is pressed and it opens.
  await page.waitForTimeout(SETTLED_MS);
  await page.mouse.click(at[0], at[1]);
  await expect(transcriptLine(page, under)).toBeFocused();

  // A slow write: more presses, and another row's action, do nothing.
  await action(page, '12:04').click();
  await who(page).fill('Sasha');
  await page.evaluate(() => window.historyTest.holdNextKeep());
  await who(page).press('Enter');
  await expect
    .poll(() => page.evaluate(() => window.historyTest.keepHeld()))
    .toBe(true);
  await expect(save(page)).toHaveAttribute('aria-disabled', 'true');
  await who(page).press('Enter');
  await save(page).click({ force: true });
  await action(page, '21:32').click({ force: true });
  await expect(form(page)).toHaveCount(1);
  const asked = await sent(page, 'keep_line_commitment');
  await page.evaluate(() => window.historyTest.releaseKeep());
  await expect(said(page)).toContainText('Kept as a commitment for Sasha.');
  expect(asked).toBe(2);
  expect(await stored(page)).toHaveLength(2);

  // Enter held down: one commitment, and the line it lands on is not opened.
  await action(page, '21:32').click();
  await who(page).fill('Robin');
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await expect(said(page)).toContainText('Kept as a commitment for Robin.');
  await page.keyboard.down('Enter');
  await expect(rowAt(page, AT.shed).locator('.saved-mark-line')).toBeFocused();
  await expect(transcriptLine(page, AT.shed)).not.toBeFocused();
  // Still held when a fresh press would be taken as meant: a repeat is not.
  await page.waitForTimeout(SETTLED_MS);
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await page.waitForTimeout(200);
  await expect(rowAt(page, AT.shed).locator('.saved-mark-line')).toBeFocused();
  await expect(transcriptLine(page, AT.shed)).not.toBeFocused();
  expect(await stored(page)).toHaveLength(3);

  // Enter let go and pressed again at once: too soon to have been meant for
  // the line that took focus.
  await undo(page).click();
  await expect(action(page, '21:32')).toBeFocused();
  await page.waitForTimeout(SETTLED_MS);
  await action(page, '21:32').click();
  await who(page).fill('Robin');
  await page.keyboard.press('Enter');
  await expect(said(page)).toContainText('Kept as a commitment for Robin.');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(200);
  await expect(rowAt(page, AT.shed).locator('.saved-mark-line')).toBeFocused();
  await expect(transcriptLine(page, AT.shed)).not.toBeFocused();
  // Once that time is over the same key opens the line.
  await page.waitForTimeout(SETTLED_MS);
  await page.keyboard.press('Enter');
  await expect(transcriptLine(page, AT.shed)).toBeFocused();

  // A second form closes the first.
  await undo(page).click();
  await expect(action(page, '21:32')).toBeFocused();
  await page.evaluate(() =>
    window.historyTest.changeLine('Fictional allotment committee', 1, {
      marked: true,
    }),
  );
  await again(page);
  await action(page, '21:32').click();
  await action(page, '1:00').click();
  await expect(form(page)).toHaveCount(1);
  await expect(form(page)).toHaveAccessibleName(
    'Keep the line at 1:00 as a commitment',
  );
});

test('a held arrow key still scrolls from the buttons of Marks', async ({
  page,
}) => {
  await open(page);
  await heldArrowIsLeftAlone(page, [
    action(page, '0:04'),
    section(page).locator('.saved-mark-line').first(),
  ]);
});

test('a read that began before a commitment was kept does not take its tag away', async ({
  page,
}) => {
  await open(page);
  await expect(action(page, '0:04')).toBeVisible();
  // The page reads the meeting again for a reason of its own (a mark it
  // could not remove, since a line was changed without a word to it), and
  // the read of the commitments that follows is slow.
  await changeLine(page, 1, { text: 'Fictional remark, reworded.' }, true);
  await page.evaluate(() => window.historyTest.holdNextCommitments());
  await section(page)
    .getByRole('button', { name: 'Remove mark at 21:32' })
    .click();
  await expect(section(page).getByRole('alert')).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => window.historyTest.commitmentsHeld()))
    .toBe(true);
  await keep(page, '0:04', 'Priya');
  await expect(rowAt(page, AT.deposit)).toContainText(
    'Commitment · Priya · Open',
  );
  await page.evaluate(() => window.historyTest.releaseCommitments());
  // Long enough for the old answer to have been shown.
  await page.waitForTimeout(300);
  await expect(rowAt(page, AT.deposit)).toContainText(
    'Commitment · Priya · Open',
  );
  await expect(action(page, '0:04')).toHaveCount(0);
  await expect(undo(page)).toBeVisible();
});

test('a line that changed since the page was read is not kept, and the page shows it as it is saved', async ({
  page,
}) => {
  await open(page);
  // As another window would: this page is not told.
  await changeLine(page, AT.deposit, { text: CHANGED }, true);
  await action(page, '0:04').click();
  await who(page).fill('Priya');
  await save(page).click();
  await expect(section(page).getByRole('alert')).toHaveText(
    'That line changed since this page was read, so nothing was kept and what you typed is gone. The page now shows the meeting as it is saved.',
  );
  await expect(form(page)).toHaveCount(0);
  await expect(section(page).getByRole('heading')).toBeFocused();
  await expect(rowAt(page, AT.deposit)).toContainText(CHANGED);
  await expect(section(page)).not.toContainText(DEPOSIT);
  expect(await stored(page)).toEqual([]);
  // The line as it is now can be kept.
  await keep(page, '0:04', 'Priya');
  await expect(section(page).getByRole('alert')).toHaveCount(0);
  expect(await stored(page)).toHaveLength(1);
});

test('a write that fails, the limit and a second for the same line each say what to do', async ({
  page,
}) => {
  await open(page);
  const failed = 'The meeting could not be saved. Nothing was changed.';
  await page.evaluate((text) => window.historyTest.failNextKeep(text), failed);
  await action(page, '0:04').click();
  await who(page).fill('Priya');
  await save(page).click();
  await expect(form(page).getByRole('alert')).toHaveText(failed);
  await expect(who(page)).toBeFocused();
  await expect(who(page)).toHaveValue('Priya');
  expect(await stored(page)).toEqual([]);

  // Kept elsewhere meanwhile: no second one, and no word about notes.
  await page.evaluate(
    ([title, index]) =>
      window.historyTest.keepLineElsewhere(
        title as string,
        index as number,
        'Sasha',
      ),
    [TITLE, AT.deposit] as const,
  );
  await save(page).click();
  await expect(said(page)).toHaveText(
    'This line already has a commitment for Sasha. It is listed in Commitments.',
  );
  await expect(form(page)).toHaveCount(0);
  await expect(rowAt(page, AT.deposit)).toContainText(
    'Commitment · Sasha · Open',
  );
  await expect(section(page)).not.toContainText('action item');
  expect(await stored(page)).toHaveLength(1);

  await page.evaluate(
    (title) => window.historyTest.fillCommitments(title, 199),
    TITLE,
  );
  await action(page, '12:04').click();
  await who(page).fill('Priya');
  await save(page).click();
  await expect(form(page).getByRole('alert')).toHaveText(
    'You can confirm up to 200 commitments per meeting. Remove one to confirm another.',
  );
  await expect(who(page)).toBeFocused();
  expect(await stored(page)).toHaveLength(1);
});

test('lines with the same time and words share one commitment, and the refusal says where the other is', async ({
  page,
}) => {
  await open(page, TWINS);
  const first = section(page)
    .getByRole('button', { name: 'Keep as commitment: line at 0:04' })
    .first();
  await first.click();
  await who(page).fill('Priya');
  await save(page).click();
  await expect(rowAt(page, 0)).toContainText('Commitment · Priya · Open');

  // The other line: the one in the way is found, so it is in Commitments.
  await action(page, '0:04').click();
  await who(page).fill('Sasha');
  await save(page).click();
  await expect(form(page).getByRole('alert')).toHaveText(
    `${LINE_COMMITMENT_TWIN_MESSAGE} It is for Priya, under Open in Meetings → Commitments.`,
  );
  await expect(who(page)).toBeFocused();
  expect(await stored(page)).toHaveLength(1);

  // A line arrives above them: the first is no longer found, and is not in
  // Commitments. It still blocks, and this page is where it can be removed.
  await page.evaluate(
    (title) =>
      window.historyTest.insertLine(title, 0, {
        atMs: 1_000,
        text: 'Fictional welcome.',
      }),
    TITLE,
  );
  await again(page);
  await expect(lost(page)).toHaveCount(1);
  await expect(lost(page)).toContainText(
    'A commitment for Priya was made from a line that is no longer in this transcript as you marked it, so its words are not shown. It is left out of Commitments. Removing it cannot be undone.',
  );
  await first.click();
  await who(page).fill('Sasha');
  await save(page).click();
  await expect(form(page).getByRole('alert')).toHaveText(
    `${LINE_COMMITMENT_TWIN_MESSAGE} It is the commitment below whose line is no longer found.`,
  );
  await lost(page)
    .getByRole('button', { name: 'Remove commitment for Priya' })
    .click();
  await expect(lost(page)).toHaveCount(0);
  await first.click();
  await who(page).fill('Sasha');
  await save(page).click();
  await expect(said(page)).toContainText('Kept as a commitment for Sasha.');
  expect(await stored(page)).toMatchObject([
    { correction: { owner: 'Sasha' } },
  ]);
});

test('removing a mark keeps its commitment and says so, with Undo', async ({
  page,
}) => {
  await open(page);
  await keep(page, '0:04', 'Priya');
  await section(page)
    .getByRole('button', { name: 'Remove mark at 0:04' })
    .click();
  await expect(said(page)).toHaveText(
    'Mark at 0:04 removed. Its commitment stays in Commitments. Undo',
  );
  await expect(undo(page)).toBeFocused();
  await expect(section(page).getByRole('listitem')).toHaveCount(2);
  expect(await stored(page)).toHaveLength(1);
  // A mark without a commitment says only that it went.
  await undo(page).click();
  await expect(rowAt(page, AT.deposit)).toContainText(
    'Commitment · Priya · Open',
  );
  await section(page)
    .getByRole('button', { name: 'Remove mark at 12:04' })
    .click();
  await expect(said(page)).toHaveText('Mark at 12:04 removed. Undo');

  await section(page)
    .getByRole('button', { name: 'Remove mark at 0:04' })
    .click();
  await toCommitments(page);
  await expect(card(page, DEPOSIT)).toContainText('Priya');
});

test('in Commitments it is corrected and closed like any other, and its person cannot be emptied', async ({
  page,
}) => {
  await open(page);
  await keep(page, '0:04', 'Priya', 'the 14th');
  await toCommitments(page);
  const kept = card(page, DEPOSIT);
  await kept.getByRole('button', { name: 'Edit', exact: true }).click();
  const edit = kept.getByRole('form', { name: 'Edit commitment' });
  const person = edit.getByRole('textbox', { name: 'Owner' });
  await expect(person).toBeFocused();
  await expect(person).toHaveValue('Priya');
  await person.fill('');
  await edit.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(edit).toContainText('Type who this is for.');
  await expect(person).toBeFocused();
  await expect(person).toHaveAttribute('aria-invalid', 'true');
  expect(await sent(page, 'update_meeting_commitment')).toBe(0);
  expect(await stored(page)).toMatchObject([
    { correction: { owner: 'Priya' } },
  ]);

  await person.fill('Priya Raman');
  await edit
    .getByRole('textbox', { name: 'Your wording (optional)' })
    .fill('Refund the Larch Lane deposit');
  await edit.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(kept).toContainText('Your wording');
  await expect(kept).toContainText('Refund the Larch Lane deposit');
  await expect(kept).toContainText('Marked line');
  await expect(kept).toContainText(DEPOSIT);
  await expect(kept).not.toContainText('Your correction');

  await kept.getByRole('button', { name: 'Close', exact: true }).click();
  await expect(page.getByText('No open commitments')).toBeVisible();
  await page.getByRole('button', { name: 'Closed', exact: true }).click();
  await expect(card(page, DEPOSIT)).toContainText('Closed');
  // The saved meeting shows the tag only, with what it is now.
  await page.getByRole('tab', { name: 'All meetings' }).click();
  await openMeeting(page);
  await expect(rowAt(page, AT.deposit)).toContainText(
    'Commitment · Priya Raman · Closed',
  );
});

for (const [name, change] of [
  ['edited', { text: CHANGED }],
  ['marked as an echo', { echo: true }],
] as const) {
  test(`a commitment whose line was ${name} shows none of the old words and can only be removed`, async ({
    page,
  }) => {
    await open(page);
    await keep(page, '0:04', 'Priya', 'the 14th');
    await keep(page, '12:04', 'Sasha');
    await toCommitments(page);
    const kept = card(page, DEPOSIT);
    await kept.getByRole('button', { name: 'Edit', exact: true }).click();
    await kept
      .getByRole('textbox', { name: 'Your wording (optional)' })
      .fill('Refund the deposit');
    await kept.getByRole('button', { name: 'Save', exact: true }).click();
    await expect(kept).toContainText('Refund the deposit');

    // The list is on screen when the line changes, and its next read is
    // slow. The line's words are held back at once; what the person typed
    // is theirs and stays.
    await page.evaluate(() => window.historyTest.holdNextCommitments());
    await changeLine(page, AT.deposit, change);
    await expect
      .poll(() => page.evaluate(() => window.historyTest.commitmentsHeld()))
      .toBe(true);
    await expect(page.getByText(DEPOSIT, { exact: true })).toBeHidden();
    await expect(page.getByText(METER, { exact: true })).toBeHidden();
    await expect(page.getByText('Refund the deposit')).toBeVisible();
    // Not hidden only: the words are in no name or description either.
    const bringMeter = page
      .locator('.commitment-card', { hasText: 'Sasha' })
      .getByRole('checkbox', { name: 'Bring to next call' });
    await expect(bringMeter).toHaveAccessibleDescription('');
    await expect(
      page
        .locator('.commitment-card', { hasText: 'Refund the deposit' })
        .getByRole('checkbox', { name: 'Bring to next call' }),
    ).toHaveAccessibleDescription('Refund the deposit');
    expect(await page.locator('.commitments-view').innerHTML()).not.toContain(
      'Larch Lane',
    );
    expect(await page.locator('.commitments-view').innerHTML()).not.toContain(
      'water meter',
    );
    await page.evaluate(() => window.historyTest.releaseCommitments());
    await expect(bringMeter).toHaveAccessibleDescription(METER);
    // It has left Commitments and the count; the other is as it was.
    await expect(page.locator('.commitment-card')).toHaveCount(1);
    await expect(page.getByText(METER, { exact: true })).toBeVisible();
    await expect(tab(page)).toContainText('1');
    await expect(page.locator('body')).not.toContainText(
      'I will refund the Larch Lane deposit',
    );

    // It stays in its meeting, with the reason and what the person typed.
    await page.getByRole('tab', { name: 'All meetings' }).click();
    await openMeeting(page);
    await expect(lost(page)).toHaveText(
      /^A commitment for Priya was made from a line that is no longer in this transcript as you marked it, so its words are not shown\. It is left out of Commitments\. Removing it cannot be undone\.Your wording: Refund the deposit · Due the 14thRemove commitment$/,
    );
    await expect(section(page)).not.toContainText(
      'I will refund the Larch Lane deposit',
    );
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(await page.evaluate(() => window.innerWidth));
    const scan = await new AxeBuilder({ page })
      .include('.saved-marks')
      .analyze();
    expect(scan.violations).toEqual([]);

    await lost(page)
      .getByRole('button', { name: 'Remove commitment for Priya' })
      .click();
    await expect(said(page)).toHaveText('Commitment for Priya removed.');
    await expect(lost(page)).toHaveCount(0);
    await expect(section(page).getByRole('heading')).toBeFocused();
    expect(await stored(page)).toMatchObject([
      { correction: { owner: 'Sasha' } },
    ]);
  });
}

test('two commitments whose lines are gone are not both removed by one double click or a held key', async ({
  page,
}) => {
  await open(page);
  await keep(page, '0:04', 'Priya');
  await keep(page, '12:04', 'Sasha');
  await keep(page, '21:32', 'Robin');
  for (const index of [AT.deposit, AT.meter, AT.shed])
    await changeLine(page, index, { text: `${CHANGED} ${index}` });
  await again(page);
  await expect(lost(page)).toHaveCount(3);
  await lost(page)
    .getByRole('button', { name: 'Remove commitment for Priya' })
    .dblclick();
  await expect(said(page)).toHaveText('Commitment for Priya removed.');
  await expect(lost(page)).toHaveCount(2);
  const next = lost(page).getByRole('button', {
    name: 'Remove commitment for Sasha',
  });
  await expect(next).toBeFocused();
  // Longer than the time in which a second press is taken for the first.
  await page.waitForTimeout(SETTLED_MS);
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await expect(said(page)).toHaveText('Commitment for Sasha removed.');
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await expect(lost(page)).toHaveCount(1);
  expect(await stored(page)).toMatchObject([
    { correction: { owner: 'Robin' } },
  ]);
});

test('when the commitments cannot be read the marks stay and no action is offered', async ({
  page,
}) => {
  await open(page);
  await expect(action(page, '0:04')).toBeVisible();
  await page.evaluate(() => window.historyTest.failCommitments(true));
  await again(page);
  await expect(section(page)).toContainText(
    'Commitments made from these lines could not be read, so none can be kept here now.',
  );
  await expect(section(page).getByRole('listitem')).toHaveCount(3);
  await expect(
    section(page).getByRole('button', { name: /^Keep as commitment/ }),
  ).toHaveCount(0);
  await page.evaluate(() => window.historyTest.failCommitments(false));
  await again(page);
  await expect(action(page, '0:04')).toBeVisible();
});

test('in Commitments a read that fails after a line changed leaves none of its words, seen or described', async ({
  page,
}) => {
  await open(page);
  await keep(page, '0:04', 'Priya');
  await toCommitments(page);
  const kept = page.locator('.commitment-card', { hasText: 'Priya' });
  const bringIt = kept.getByRole('checkbox', { name: 'Bring to next call' });
  await expect(bringIt).toHaveAccessibleDescription(DEPOSIT);
  await page.evaluate(() => window.historyTest.failCommitments(true));
  await changeLine(page, AT.deposit, { text: CHANGED });
  await expect(page.getByText('Commitments could not be read.')).toBeVisible();
  await expect(kept).toContainText(
    'Not shown until the list has been read again.',
  );
  await expect(bringIt).toHaveAccessibleDescription('');
  expect(await page.locator('.commitments-view').innerHTML()).not.toContain(
    'Larch Lane',
  );
  // The next read that answers takes it out of the list.
  await page.evaluate(() => window.historyTest.failCommitments(false));
  await page.evaluate(
    (title) =>
      window.historyTest.insertLine(title, 0, {
        atMs: 1_000,
        text: 'Fictional welcome.',
      }),
    OTHER,
  );
  await expect(page.locator('.commitment-card')).toHaveCount(0);
});

test('a line that changes while its meeting is open shows no tag and no action until both reads answer', async ({
  page,
}) => {
  await open(page);
  await keep(page, '0:04', 'Priya');
  await keep(page, '12:04', 'Sasha');
  const tags = section(page).locator('.saved-mark-kept');
  const actions = section(page).getByRole('button', {
    name: /^Keep as commitment/,
  });
  await expect(tags).toHaveCount(2);
  // The line changes elsewhere, and both reads are slow.
  await page.evaluate(() => {
    window.historyTest.holdNextOpen();
    window.historyTest.holdNextCommitments();
  });
  await changeLine(page, AT.deposit, { text: CHANGED });
  await expect
    .poll(() => page.evaluate(() => window.historyTest.openHeld()))
    .toBe(true);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.commitmentsHeld()))
    .toBe(true);
  // No row says it is a commitment, and none offers to become one.
  await expect(tags).toHaveCount(0);
  await expect(actions).toHaveCount(0);
  await expect(section(page)).not.toContainText('Commitment ·');
  await expect(lost(page)).toHaveCount(0);
  // The commitments alone are not enough: the lines are not read yet.
  await page.evaluate(() => window.historyTest.releaseCommitments());
  await page.waitForTimeout(300);
  await expect(tags).toHaveCount(0);
  await expect(actions).toHaveCount(0);
  await page.evaluate(() => window.historyTest.releaseOpen());
  // Both answered: the line as it is saved, with its action; the commitment
  // from its old words among those whose line is not found; the other as
  // it was.
  await expect(rowAt(page, AT.deposit)).toContainText(CHANGED);
  await expect(action(page, '0:04')).toBeVisible();
  await expect(lost(page)).toHaveCount(1);
  await expect(lost(page)).toContainText('A commitment for Priya');
  await expect(rowAt(page, AT.meter)).toContainText(
    'Commitment · Sasha · Open',
  );
  await expect(tags).toHaveCount(1);
  await expect(section(page)).not.toContainText('Larch Lane');

  // The meeting cannot be read again: nothing here can be checked.
  await page.evaluate(() => window.historyTest.failNext('Fictional failure.'));
  await changeLine(page, AT.meter, { text: `${CHANGED} Again.` });
  await expect(section(page)).toContainText(
    'Commitments made from these lines could not be read, so none can be kept here now.',
  );
  await expect(tags).toHaveCount(0);
  await expect(actions).toHaveCount(0);
});

test('an open form goes when its line changes, and says that what was typed is gone', async ({
  page,
}) => {
  await open(page);
  await action(page, '0:04').click();
  await who(page).fill('Priya');
  await changeLine(page, AT.deposit, { text: CHANGED });
  await expect(section(page).getByRole('alert')).toHaveText(
    'That line changed while you were typing, so its form was closed and what you typed is gone. The page now shows the meeting as it is saved.',
  );
  await expect(form(page)).toHaveCount(0);
  await expect(section(page).getByRole('heading')).toBeFocused();
  await expect(rowAt(page, AT.deposit)).toContainText(CHANGED);
  // A form on a line that did not change stays, with what was typed.
  await action(page, '12:04').click();
  await who(page).fill('Sasha');
  await changeLine(page, AT.deposit, { text: `${CHANGED} Again.` });
  await expect(rowAt(page, AT.deposit)).toContainText('Again.');
  await expect(who(page)).toHaveValue('Sasha');
  await expect(section(page).getByRole('alert')).toHaveCount(0);
});

const FORM_CLOSED =
  'That line changed while you were typing, so its form was closed and what you typed is gone. The page now shows the meeting as it is saved.';
const heading = (page: Page) => section(page).getByRole('heading');
const removeMeter = (page: Page) =>
  section(page).getByRole('button', { name: 'Remove mark at 12:04' });
/** The form's line changes, and both reads of the page are slow. */
async function changeUnderForm(page: Page) {
  await page.evaluate(() => {
    window.historyTest.holdNextOpen();
    window.historyTest.holdNextCommitments();
  });
  await changeLine(page, AT.deposit, { text: CHANGED });
  await expect
    .poll(() => page.evaluate(() => window.historyTest.openHeld()))
    .toBe(true);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.commitmentsHeld()))
    .toBe(true);
}
/** The meeting answers and is drawn; the commitments answer after it. */
async function meetingThenCommitments(page: Page) {
  await page.evaluate(() => window.historyTest.releaseOpen());
  await expect(rowAt(page, AT.deposit)).toContainText(CHANGED);
  await expect(form(page)).toHaveCount(0);
  await page.evaluate(() => window.historyTest.releaseCommitments());
  await expect(section(page).getByRole('alert')).toHaveText(FORM_CLOSED);
}

test('focus goes to the Marks heading when the meeting is drawn before the commitments answer', async ({
  page,
}) => {
  await open(page);
  await action(page, '0:04').click();
  await who(page).fill('Priya');
  await expect(who(page)).toBeFocused();
  await changeUnderForm(page);
  // Nothing has answered: the form is as it was.
  await expect(who(page)).toHaveValue('Priya');
  await expect(who(page)).toBeFocused();
  // The meeting alone: the form is gone, and the focus with it. It is on
  // the heading from then on, not lost until the commitments answer.
  await page.evaluate(() => window.historyTest.releaseOpen());
  await expect(rowAt(page, AT.deposit)).toContainText(CHANGED);
  await expect(form(page)).toHaveCount(0);
  await expect(heading(page)).toBeFocused();
  await page.evaluate(() => window.historyTest.releaseCommitments());
  await expect(section(page).getByRole('alert')).toHaveText(FORM_CLOSED);
  await expect(heading(page)).toBeFocused();
  await expect(action(page, '0:04')).toBeVisible();
  await expect(heading(page)).toBeFocused();
});

test('focus goes to the Marks heading when the commitments answer before the meeting', async ({
  page,
}) => {
  await open(page);
  await action(page, '0:04').click();
  await who(page).fill('Priya');
  await changeUnderForm(page);
  // The commitments alone, drawn: the lines are not read yet, so the form
  // is as it was.
  await page.evaluate(() => window.historyTest.releaseCommitments());
  await page.waitForTimeout(300);
  await expect(who(page)).toHaveValue('Priya');
  await expect(who(page)).toBeFocused();
  await page.evaluate(() => window.historyTest.releaseOpen());
  await expect(section(page).getByRole('alert')).toHaveText(FORM_CLOSED);
  await expect(form(page)).toHaveCount(0);
  await expect(rowAt(page, AT.deposit)).toContainText(CHANGED);
  await expect(heading(page)).toBeFocused();
});

test('focus the person moved while the reads were out stays where they put it', async ({
  page,
}) => {
  await open(page);
  await action(page, '0:04').click();
  await who(page).fill('Priya');
  await changeUnderForm(page);
  // The person leaves the form for another row's control meanwhile.
  await removeMeter(page).focus();
  await meetingThenCommitments(page);
  await expect(removeMeter(page)).toBeFocused();
  await expect(action(page, '0:04')).toBeVisible();
  await expect(removeMeter(page)).toBeFocused();
});

test('focus that was not in the form when its line changed is not moved', async ({
  page,
}) => {
  await open(page);
  // On a control outside the form before the line changes.
  await action(page, '0:04').click();
  await who(page).fill('Priya');
  await removeMeter(page).focus();
  await changeUnderForm(page);
  await meetingThenCommitments(page);
  await expect(removeMeter(page)).toBeFocused();

  // Put down on no control at all: the heading does not take it.
  await action(page, '21:32').click();
  await who(page).fill('Sasha');
  // For two seconds after the form opens, focus that falls to the body is
  // put back in its field by the next draw. This is later than that.
  await page.waitForTimeout(2_100);
  await page.evaluate(() => (document.activeElement as HTMLElement).blur());
  await page.evaluate(() => {
    window.historyTest.holdNextOpen();
    window.historyTest.holdNextCommitments();
  });
  await changeLine(page, AT.shed, { text: `${CHANGED} Too.` });
  await expect
    .poll(() => page.evaluate(() => window.historyTest.commitmentsHeld()))
    .toBe(true);
  await page.evaluate(() => window.historyTest.releaseOpen());
  await expect(rowAt(page, AT.shed)).toContainText('Too.');
  await expect(form(page)).toHaveCount(0);
  await page.evaluate(() => window.historyTest.releaseCommitments());
  await expect(action(page, '21:32')).toBeVisible();
  await expect(section(page).getByRole('alert')).toHaveText(FORM_CLOSED);
  await expect
    .poll(() => page.evaluate(() => document.activeElement === document.body))
    .toBe(true);
});

test('when only this page reads the meeting again, a tag and a form do not move to the changed words', async ({
  page,
}) => {
  await open(page);
  await keep(page, '0:04', 'Priya');
  await action(page, '21:32').click();
  await who(page).fill('Robin');
  // Two lines change with nothing said to the page. A mark it then tries to
  // remove is refused, and the meeting is read again for that alone. The
  // commitments are read after it, slowly.
  await changeLine(page, AT.deposit, { text: CHANGED }, true);
  await changeLine(page, AT.shed, { text: `${CHANGED} Too.` }, true);
  await page.evaluate(() => window.historyTest.holdNextCommitments());
  await section(page)
    .getByRole('button', { name: 'Remove mark at 12:04' })
    .click();
  await expect(rowAt(page, AT.deposit)).toContainText(CHANGED);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.commitmentsHeld()))
    .toBe(true);
  // The commitment was made from other words: no tag beside these.
  await expect(rowAt(page, AT.deposit)).not.toContainText('Commitment ·');
  // And what was typed for other words is not offered for these.
  await expect(form(page)).toHaveCount(0);
  await page.evaluate(() => window.historyTest.releaseCommitments());
  await expect(lost(page)).toHaveCount(1);
  await expect(rowAt(page, AT.deposit)).not.toContainText('Commitment ·');
});

test('the refusals for a second commitment say which, where and what cannot be undone', async ({
  page,
}) => {
  await open(page, [
    ...TWINS,
    { atMs: 20_000, text: SHED, marked: true },
    { atMs: 30_000, text: 'Fictional line about the gate.', marked: true },
  ]);
  const first = section(page)
    .getByRole('button', { name: 'Keep as commitment: line at 0:04' })
    .first();
  await first.click();
  await who(page).fill('Priya');
  await save(page).click();
  await expect(rowAt(page, 0)).toContainText('Commitment · Priya · Open');
  await page.waitForTimeout(SETTLED_MS);
  // Closed: the message says under which filter it is listed.
  await toCommitments(page);
  await card(page, DEPOSIT)
    .getByRole('button', { name: 'Close', exact: true })
    .click();
  await expect(page.getByText('No open commitments')).toBeVisible();
  await page.getByRole('tab', { name: 'All meetings' }).click();
  await openMeeting(page);
  await page.waitForTimeout(SETTLED_MS);
  await action(page, '0:04').click();
  await who(page).fill('Sasha');
  await save(page).click();
  await expect(form(page).getByRole('alert')).toHaveText(
    `${LINE_COMMITMENT_TWIN_MESSAGE} It is for Priya, under Closed in Meetings → Commitments.`,
  );
  await page.keyboard.press('Escape');

  // Two whose lines are no longer found: it cannot say which is in the way.
  await keep(page, '0:20', 'Robin');
  await page.evaluate(
    (title) =>
      window.historyTest.insertLine(title, 0, {
        atMs: 1_000,
        text: 'Fictional welcome.',
      }),
    TITLE,
  );
  await expect(lost(page)).toHaveCount(1);
  await changeLine(page, 4, { text: CHANGED });
  await expect(lost(page)).toHaveCount(2);
  await first.click();
  await who(page).fill('Sasha');
  await save(page).click();
  await expect(form(page).getByRole('alert')).toHaveText(
    `${LINE_COMMITMENT_TWIN_MESSAGE} It is one of the 2 commitments below whose line is no longer found. TalkQTE cannot tell which.`,
  );
  await expect(lost(page).first()).toContainText(
    'Removing it cannot be undone.',
  );
  await page.keyboard.press('Escape');

  // The same line kept elsewhere, and the list cannot be read to say for
  // whom: the page's own words, with none about notes.
  await page.evaluate(
    ([title, index]) =>
      window.historyTest.keepLineElsewhere(
        title as string,
        index as number,
        'Sasha',
      ),
    [TITLE, 5] as const,
  );
  await action(page, '0:30').click();
  await who(page).fill('Robin');
  await page.evaluate(() => window.historyTest.failCommitments(true));
  await save(page).click();
  await expect(form(page).getByRole('alert')).toHaveText(
    'This line already has a commitment. Open the meeting again to see it.',
  );
  await expect(section(page)).not.toContainText('action item');
});

test('a meeting with no marks says when its commitments could not be read', async ({
  page,
}) => {
  await open(page, [{ atMs: 2_000, text: 'Fictional line with no mark.' }]);
  await expect(
    page.getByRole('button', { name: 'Back to meetings' }),
  ).toBeVisible();
  await expect(section(page)).toHaveCount(0);
  await page.evaluate(() => window.historyTest.failCommitments(true));
  await again(page);
  await expect(section(page)).toContainText(
    'Commitments made from this meeting’s marked lines could not be read, so none is shown here now.',
  );
});

const checklist = (page: Page) =>
  page.getByRole('region', { name: 'Loose ends' });

async function bring(page: Page, text: string) {
  await toCommitments(page);
  await card(page, text)
    .getByRole('checkbox', { name: /^Bring to (this|next) call$/ })
    .check();
  await page
    .getByRole('button', { name: 'Open Loose ends in notebook (1)' })
    .click();
}

for (const width of [390, 1320]) {
  test(`in a call its checklist row opens the transcript line, and leaves when the line changes, at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page);
    await keep(page, '12:04', 'Priya', 'Sunday');
    await bring(page, METER);
    await startLive(page);
    const row = checklist(page).locator('.loose-ends-item');
    await expect(row).toHaveCount(1);
    await expect(row).toContainText(METER);
    await expect(row).toContainText('Priya');
    expect(await fits(page)).toBe(true);
    const scan = await new AxeBuilder({ page })
      .include('.loose-ends-panel')
      .analyze();
    expect(scan.violations).toEqual([]);

    const source = checklist(page).getByRole('button', {
      name: `Transcript 12:04, ${TITLE}`,
    });
    await source.click();
    await expect(transcriptLine(page, AT.meter)).toBeFocused();
    await expect(transcriptLine(page, AT.meter)).toContainText(METER);
    await page
      .getByRole('button', { name: 'Back to call', exact: true })
      .click();
    await expect(source).toBeFocused();

    // The line changes while the row is on screen, and the read is slow:
    // its words are held back at once, then the row leaves.
    await page.evaluate(() => window.historyTest.holdNextCommitments());
    await changeLine(page, AT.meter, { text: CHANGED });
    await expect
      .poll(() => page.evaluate(() => window.historyTest.commitmentsHeld()))
      .toBe(true);
    await expect(
      checklist(page).getByText(METER, { exact: true }),
    ).toBeHidden();
    await expect(
      checklist(page).getByRole('button', { name: /^Remove loose end/ }),
    ).toHaveAccessibleName('Remove loose end: a commitment');
    await page.evaluate(() => window.historyTest.releaseCommitments());
    await expect(row).toHaveCount(0);
    await expect(checklist(page).getByRole('alert')).toContainText(
      'A commitment left this list. Its line changed, so its words are no longer shown. It is in its meeting, where it can be removed.',
    );
    await expect(page.locator('body')).not.toContainText(METER);
  });
}

for (const how of ['Update saved meeting', 'Save & return home'] as const) {
  test(`after Stop, ${how} tells the page that saved history changed without the page's help`, async ({
    page,
  }) => {
    await open(page);
    await keep(page, '12:04', 'Priya');
    await bring(page, METER);
    await startLive(page);
    await page.evaluate(() =>
      window.liveTest.publish({
        transcript: [
          { id: 'w-0', atMs: 61_000, speaker: 'You', text: 'Fictional hello.' },
        ],
        elapsedMs: 70_000,
      }),
    );
    await page
      .getByRole('button', { name: 'Stop live session', exact: true })
      .click();
    await page
      .getByRole('button', { name: /^End (and save|meeting)$/ })
      .click();
    const unticked = page.getByRole('region', { name: 'Not ticked' });
    await expect(unticked.getByText(METER, { exact: true })).toBeVisible();

    // The line changes with nothing said, as part of what the update is
    // about to write. Only the update's own signal can tell the page.
    await changeLine(page, AT.meter, { echo: true }, true);
    await page
      .getByRole('textbox', { name: 'Meeting notes' })
      .fill('Fictional note added after Stop.');
    const update = page.getByRole('button', { name: 'Update saved meeting' });
    await expect(update).toBeVisible();
    await expect(unticked.getByText(METER, { exact: true })).toBeVisible();
    if (how === 'Update saved meeting') await update.click();
    else {
      // Returning home fails after the save was written: the page stays,
      // and it must still learn that the saved meeting changed.
      await page.evaluate(() =>
        window.preparedTest.refuse('Fictional refusal to return home.'),
      );
      await page
        .getByRole('navigation', { name: 'Main navigation' })
        .getByRole('button', { name: 'Notebook', exact: true })
        .click();
      await page
        .locator('#return-home-confirm')
        .getByRole('button', { name: how })
        .click();
    }
    await expect(unticked.getByRole('status')).toContainText(
      'A commitment left this list. Its line changed, so its words are no longer shown.',
    );
    await expect(unticked.locator('.wrap-up-unticked')).toHaveCount(0);
    await expect(page.locator('body')).not.toContainText(METER);
    expect(await sent(page, 'update_kept_session_meeting')).toBe(1);
  });
}

test('after Stop a row made from a marked line leaves when its line changes, with no old words left', async ({
  page,
}) => {
  await open(page);
  await keep(page, '12:04', 'Priya');
  await bring(page, METER);
  await startLive(page);
  await page.evaluate(() =>
    window.liveTest.publish({
      transcript: [
        { id: 'w-0', atMs: 61_000, speaker: 'You', text: 'Fictional hello.' },
      ],
      elapsedMs: 70_000,
    }),
  );
  await expect(checklist(page).locator('.loose-ends-item')).toHaveCount(1);
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .click();
  await page.getByRole('button', { name: /^End (and save|meeting)$/ }).click();
  const unticked = page.getByRole('region', { name: 'Not ticked' });
  await expect(unticked.getByText(METER, { exact: true })).toBeVisible();

  await page.evaluate(() => window.historyTest.holdNextCommitments());
  await changeLine(page, AT.meter, { echo: true });
  await expect
    .poll(() => page.evaluate(() => window.historyTest.commitmentsHeld()))
    .toBe(true);
  await expect(unticked.getByText(METER, { exact: true })).toBeHidden();
  await expect(
    unticked.getByRole('button', { name: /^Bring to next call/ }),
  ).toHaveAccessibleName('Bring to next call');
  await page.evaluate(() => window.historyTest.releaseCommitments());
  await expect(unticked.getByRole('status')).toContainText(
    'A commitment left this list. Its line changed, so its words are no longer shown.',
  );
  await expect(unticked.locator('.wrap-up-unticked')).toHaveCount(0);
  await expect(page.locator('body')).not.toContainText(METER);
});

test('Enter held on Keep as commitment opens the form and does not send it empty', async ({
  page,
}) => {
  await open(page);
  await action(page, '12:04').focus();
  await holdKey(page);
  await expect(who(page)).toBeFocused();
  await expect(form(page)).not.toContainText('Type who this is for.');
  // A held Space still types.
  await holdKey(page, 'Space');
  expect((await who(page).inputValue()).length).toBeGreaterThan(1);
});

test('a long series name and a long person fit at 390 px', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  await open(page);
  const name =
    'Fictional allotment committee with the seed library, the water board and the hall volunteers';
  await page.evaluate(
    async ([series, first, second]) => {
      const saved = window.historyTest.meetings();
      const members = [first, second].map((title) => {
        const { id, revision } = saved.find((m) => m.title === title)!;
        return { id, revision };
      });
      await (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (name: string, args: unknown) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__.invoke('create_meeting_series', {
        name: series,
        members,
      });
    },
    [name, TITLE, OTHER] as const,
  );
  await keep(
    page,
    '12:04',
    'Wilhelmina Featherstonehaugh-Cholmondeley of the committee',
  );
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  // Leaves the page and returns, so that the list has the new series.
  await page
    .getByRole('button', { name: 'Notebook', exact: true })
    .first()
    .click();
  await page
    .getByRole('button', { name: 'Meetings', exact: true })
    .first()
    .click();
  await openMeeting(page);
  const series = page.getByRole('button', { name: `Since last time: ${name}` });
  await expect(series).toBeVisible();
  expect(await fits(page)).toBe(true);
  await series.click();
  const label = page.locator('.commitment-meta-label').first();
  await expect(label).toHaveText('Owner');
  // One line, not a letter to a line.
  expect((await label.boundingBox())!.height).toBeLessThan(30);
  expect(await fits(page)).toBe(true);
  await page.getByRole('button', { name: /^Transcript 12:04/ }).click();
  await expect(
    page.getByRole('button', { name: `Back to ${name}` }),
  ).toBeVisible();
  expect(await fits(page)).toBe(true);
});
