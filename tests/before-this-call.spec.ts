// Before this call: what is ticked on a series' Since last time page is
// stored as IDs, is still ticked after a quit, and is on the checklist beside
// the next call. Fictional meetings only; no capture, provider or network
// request.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type { KeptMeeting } from '../src/lib/meetingHistory';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-microphone';

// Harbour Fair planning. Each row's words are in the meeting they came from
// and must reach no command and no storage.
const STAGE = 'Who signs off the stage plan?';
const FERRY = 'Is the ferry timetable confirmed?';
const LICENCE = 'Do the lanterns need a licence?';
const TENT = 'Book the first-aid tent.';
const MAP = 'Send the stall map to traders.';
const LANTERNS = 'Fictional: the lanterns arrive on Thursday.';
const GATES = 'Fictional: we still need a first-aider on each gate.';
// Harbour Fair suppliers: similar names, another series.
const BAKER = 'Can the baker deliver by seven?';
const CRATES = 'Order two hundred crates.';
const WORDS = [
  STAGE,
  FERRY,
  LICENCE,
  TENT,
  MAP,
  LANTERNS,
  GATES,
  BAKER,
  CRATES,
];

const PLANNING = 'Harbour Fair planning';
const SUPPLIERS = 'Harbour Fair suppliers';
const P3 = `${PLANNING} · week 3`;
const P2 = `${PLANNING} · week 2`;
const P1 = `${PLANNING} · week 1`;
const S3 = `${SUPPLIERS} · week 3`;
const S2 = `${SUPPLIERS} · week 2`;
const S1 = `${SUPPLIERS} · week 1`;

const P3_NOTES = [
  '## Decisions',
  '- Stalls open at nine.',
  '',
  '## Open questions',
  `- ${STAGE}`,
  `- ${FERRY}`,
  '',
  '## Action items',
  `- ${TENT}`,
  `- ${MAP}`,
].join('\n');

const confirmed = (
  actionId: string,
  lineNumber: number,
  text: string,
  correction?: { owner?: string; due?: string },
) => ({
  actionId,
  notesRevision: 1,
  sources: [
    {
      kind: 'note' as const,
      lineNumber,
      sectionHeading: 'Action items',
      lineText: `- ${text}`,
    },
  ],
  quotedText: text,
  ...(correction ? { correction } : {}),
  status: 'open' as const,
  confirmedAtMs: 1_750_400_000_000,
  updatedAtMs: 1_750_400_000_000,
});

const meeting = (
  title: string,
  startedAtMs: number,
  meetingNotes: string,
  more: Partial<KeptMeeting> = {},
): Omit<KeptMeeting, 'id' | 'revision'> => ({
  title,
  startedAtMs,
  durationMs: 1_800_000,
  sources: 'microphone',
  notes: '',
  meetingNotes,
  notesRevision: 1,
  cues: [],
  transcript: [{ atMs: 4_000, text: 'Fictional: shall we begin?' }],
  ...more,
});

const MEETINGS = [
  meeting(P3, 1_750_300_000_000, P3_NOTES, {
    commitments: [
      confirmed('a1', 9, TENT, { owner: 'Priya', due: 'Fri 20 Jun' }),
      confirmed('a2', 10, MAP),
    ],
    transcript: [
      { atMs: 4_000, text: 'Fictional: shall we begin?' },
      { atMs: 61_000, text: GATES, marked: true },
      { atMs: 130_000, text: 'Fictional: the stage is booked.' },
      { atMs: 724_000, text: LANTERNS, marked: true },
    ],
  }),
  meeting(
    P2,
    1_750_200_000_000,
    ['## Open questions', `- ${LICENCE}`].join('\n'),
  ),
  meeting(
    P1,
    1_750_100_000_000,
    ['## Decisions', '- Hold it in June.'].join('\n'),
  ),
  meeting(
    S3,
    1_750_250_000_000,
    [
      '## Open questions',
      `- ${BAKER}`,
      '',
      '## Action items',
      `- ${CRATES}`,
    ].join('\n'),
    { commitments: [confirmed('s1', 5, CRATES)] },
  ),
  meeting(
    S2,
    1_750_150_000_000,
    ['## Decisions', '- Use one baker.'].join('\n'),
  ),
  meeting(
    S1,
    1_750_050_000_000,
    ['## Decisions', '- Ask three bakers.'].join('\n'),
  ),
];
const SERIES = [
  { name: PLANNING, titles: [P3, P2, P1] },
  { name: SUPPLIERS, titles: [S3, S2, S1] },
];
/** The lanterns line, kept as a commitment for Tomas before launch. */
const LINES = [{ title: P3, index: 3, owner: 'Tomas' }];

declare global {
  interface Window {
    /** Every command the page sent to the native side, with its arguments. */
    sentToNative: string[];
  }
}

/** Records everything the page hands to the native side, as
 * `tests/wrap-up.spec.ts` does. */
async function recordNative(page: Page) {
  await page.evaluate(() => {
    const native = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (
            command: string,
            args?: unknown,
            options?: unknown,
          ) => unknown;
        };
      }
    ).__TAURI_INTERNALS__;
    const invoke = native.invoke;
    window.sentToNative = [];
    native.invoke = async (command, args, options) => {
      window.sentToNative.push(JSON.stringify([command, args ?? null]));
      return invoke(command, args, options);
    };
  });
}

type Saved = typeof MEETINGS;

async function open(page: Page, saved: Saved = MEETINGS) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.addInitScript(
    ({ saved, series, lines }) => {
      Object.assign(window, {
        standInMeetings: saved,
        standInSeries: series,
        standInLineCommitments: lines,
      });
    },
    { saved, series: SERIES, lines: LINES },
  );
  await standIn(page);
  await recordNative(page);
}

/** Quits and opens again: the page's memory is gone, and what the stand-in
 * stored, as the index would be, is read back. */
async function reopen(page: Page) {
  await page.reload();
  await page.waitForFunction(() => !!window.liveTest);
  await recordNative(page);
}

const run = (page: Page, command: string, args: unknown) =>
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
  );

const stored = (page: Page) =>
  page.evaluate(() => window.historyTest.nextCall());
/** The commands sent with this name, each with its arguments. */
const sent = (page: Page, name: string) =>
  page.evaluate(
    (command) =>
      window.sentToNative
        .map((entry) => JSON.parse(entry) as [string, unknown])
        .filter(([sentName]) => sentName === command)
        .map(([, args]) => args),
    name,
  );
const kept = (page: Page, title: string) =>
  page.evaluate(
    (name) => window.historyTest.meetings().find((m) => m.title === name)!,
    title,
  );

// The first is the navigation's; an ended session has a breadcrumb too.
const notebook = (page: Page) =>
  page.getByRole('button', { name: 'Notebook', exact: true }).first().click();
const meetingsPage = (page: Page) =>
  page.getByRole('button', { name: 'Meetings', exact: true }).first().click();
const view = (page: Page) => page.locator('.series-view');
const checklist = (page: Page) =>
  page.getByRole('region', { name: 'Loose ends' });
const rows = (page: Page) => checklist(page).locator('.loose-ends-item');
const alert = (page: Page) => checklist(page).getByRole('alert');
/** What the checklist says left, without its Dismiss button. */
const said = (page: Page) => alert(page).locator('p');
const commitments = (page: Page) =>
  page.getByRole('region', { name: /^Open commitments/ });
const bring = (page: Page, text: string, verb = 'next') =>
  view(page).getByRole('checkbox', { name: `Bring to ${verb} call: ${text}` });
const card = (page: Page, title: string) =>
  page.locator('.series-meeting-card', { hasText: title });

async function openSeries(page: Page, name: string) {
  await meetingsPage(page);
  const back = page.getByRole('button', { name: 'Back to meetings' });
  const item = page.locator('.series-list-item', { hasText: name });
  await expect(back.or(item).first()).toBeVisible();
  if (await back.isVisible()) await back.click();
  await item.click();
  await expect(
    page.getByRole('heading', { level: 1, name, exact: true }),
  ).toBeVisible();
}

/** The five of the planning series: two commitments from notes, one from a
 * marked line and two open questions. */
const FIVE = [TENT, MAP, LANTERNS, STAGE, LICENCE];

async function tickFive(page: Page) {
  await openSeries(page, PLANNING);
  // On a narrow page, scrolling can put the next box where the last press
  // was; there a press within half a second is a double click's second.
  const narrow = page.viewportSize()!.width < 520;
  for (const text of FIVE) {
    await bring(page, text).click();
    await expect(bring(page, text)).toBeChecked();
    if (narrow) await page.waitForTimeout(550);
  }
}

/** The person's own Stop: the notebook asks, and they answer. */
async function stop(page: Page) {
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .click();
  await page.getByRole('button', { name: /^End (and save|meeting)$/ }).click();
  await expect(
    page.getByRole('heading', { name: 'Live session ended' }),
  ).toBeVisible();
}

/** A call with something said, so that Stop has a meeting to save. */
async function call(page: Page) {
  await startLive(page);
  await page.evaluate(() =>
    window.liveTest.publish({
      transcript: [
        { id: 'w-0', atMs: 61_000, speaker: 'You', text: 'Fictional hello.' },
      ],
      elapsedMs: 70_000,
    }),
  );
}

/** Resolves with the number of commands sent once none was for half a second:
 * a call that has just started is still sending its own. */
const sentWhenQuiet = (page: Page) =>
  page.evaluate(async () => {
    let count = -1;
    while (count !== window.sentToNative.length) {
      count = window.sentToNative.length;
      await new Promise((resolve) => setTimeout(resolve, 500));
    }
    return count;
  });

const shot = async (page: Page, name: string) => {
  if (!process.env.BEFORE_CALL_SHOTS) return;
  await page.screenshot({
    path: `${process.env.BEFORE_CALL_SHOTS}/${name}-${test.info().project.name}.png`,
    fullPage: true,
  });
};

const fits = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth - innerWidth);

for (const width of [390, 1320]) {
  test(`the page shows open commitments, question ticks and the last meeting's marks, at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page);
    await openSeries(page, PLANNING);

    // No copy that just sits there: the paragraph under the title is gone.
    await expect(page.locator('.history-detail-head p')).toHaveText([
      'Since last time',
    ]);
    await expect(
      commitments(page).getByRole('heading', { name: 'Open commitments (3)' }),
    ).toBeVisible();
    // One meeting's, newest confirmed first.
    await expect(commitments(page).locator('.series-item-text')).toHaveText([
      LANTERNS,
      TENT,
      MAP,
    ]);
    // Each row: its words, who and when if recorded, its meeting, one link.
    const tent = commitments(page).getByRole('listitem').filter({
      hasText: TENT,
    });
    await expect(tent).toContainText('Owner Priya');
    await expect(tent).toContainText('Due Fri 20 Jun');
    await expect(tent).toContainText(P3);
    await expect(tent.getByRole('button')).toHaveText(['Saved note · line 9']);
    // A commitment made from a marked line is a row like any other.
    const lanterns = commitments(page).getByRole('listitem').filter({
      hasText: LANTERNS,
    });
    await expect(lanterns).toContainText('Owner Tomas');
    await expect(
      lanterns.getByRole('button', { name: `Transcript 12:04, ${P3}` }),
    ).toBeVisible();
    // No correcting or closing here.
    await expect(
      commitments(page).getByRole('button', { name: /Edit|Close|Remove/ }),
    ).toHaveCount(0);

    // Newest first; the first card is the last meeting and holds its marks.
    await expect(page.locator('.series-meeting-card h2')).toHaveText([
      P3,
      P2,
      P1,
    ]);
    await expect(
      page.locator('.history-tag', { hasText: 'Last meeting' }),
    ).toHaveCount(1);
    await expect(card(page, P3).locator('.history-tag')).toHaveText([
      'Last meeting',
    ]);
    const marks = card(page, P3).locator('.saved-marks');
    await expect(
      marks.getByRole('heading', { name: 'Marks (2)' }),
    ).toBeVisible();
    await expect(marks.getByRole('listitem')).toHaveText([
      `1:01 ${GATES}`,
      `12:04 ${LANTERNS}`,
    ]);
    // Read-only: a bare mark has no tick.
    await expect(marks.getByRole('checkbox')).toHaveCount(0);
    await expect(card(page, P2).locator('.saved-marks')).toHaveCount(0);

    expect(await fits(page)).toBeLessThanOrEqual(0);
    const axe = await new AxeBuilder({ page })
      .include('.series-view')
      .analyze();
    expect(axe.violations).toEqual([]);
    if (width === 390)
      for (const target of [
        view(page).locator('.series-item-pick').first(),
        view(page).locator('.series-note-cite').first(),
        marks.getByRole('button').first(),
      ]) {
        const box = (await target.boundingBox())!;
        expect(box.height).toBeGreaterThanOrEqual(44);
        expect(box.width).toBeGreaterThanOrEqual(44);
      }
    await shot(page, `series-read-${width}`);

    await bring(page, TENT).click();
    await bring(page, STAGE).click();
    await expect(bring(page, STAGE)).toBeChecked();
    expect(await fits(page)).toBeLessThanOrEqual(0);
    await shot(page, `series-ticked-${width}`);
  });
}

test('five ticked on one series are still ticked after a quit, and are on the checklist beside the next call, unticked', async ({
  page,
}) => {
  await open(page);
  await tickFive(page);
  await openSeries(page, SUPPLIERS);
  await bring(page, BAKER).click();
  await bring(page, CRATES).click();
  await expect(bring(page, CRATES)).toBeChecked();
  expect(await stored(page)).toHaveLength(7);

  await reopen(page);

  // The same five, read again by Rust, and none of the other series' rows.
  await openSeries(page, PLANNING);
  for (const text of FIVE) await expect(bring(page, text)).toBeChecked();
  await expect(bring(page, FERRY)).not.toBeChecked();
  await expect(view(page).getByRole('checkbox', { checked: true })).toHaveCount(
    5,
  );
  await expect(view(page)).not.toContainText(BAKER);
  await expect(view(page)).not.toContainText(CRATES);
  await expect(view(page)).not.toContainText(SUPPLIERS);

  // On the checklist before a call, each naming its meeting, none ticked.
  await page
    .getByRole('button', { name: 'Open Loose ends in notebook (7)' })
    .click();
  await expect(checklist(page)).toContainText(
    'Private · your next live session',
  );
  await expect(checklist(page)).toContainText('0/7 covered');
  await expect(rows(page)).toHaveCount(7);
  await expect(
    checklist(page).getByRole('checkbox', { checked: true }),
  ).toHaveCount(0);
  await expect(rows(page).filter({ hasText: STAGE })).toContainText(P3);
  await expect(rows(page).filter({ hasText: LICENCE })).toContainText(P2);
  await expect(rows(page).filter({ hasText: BAKER })).toContainText(S3);
  await expect(
    rows(page)
      .filter({ hasText: LANTERNS })
      .getByRole('button', {
        name: `Transcript 12:04, ${P3}`,
      }),
  ).toBeVisible();

  // The next session takes them, after its own read.
  await page.evaluate(() => window.historyTest.holdNextCalls());
  await startLive(page);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.nextCallHeld()))
    .toBe(true);
  await expect(checklist(page)).toContainText('Private · this live session');
  await expect(checklist(page)).toContainText('Checking…');
  await expect(checklist(page).getByText(STAGE)).toBeHidden();
  await expect(checklist(page).getByRole('checkbox')).toHaveCount(0);
  await page.evaluate(() => window.historyTest.releaseNextCall());
  await expect(checklist(page)).toContainText('0/7 covered');
  await expect(checklist(page).getByText(STAGE)).toBeVisible();
});

test('nothing is shown before Rust has answered, at launch and when the checklist opens', async ({
  page,
}) => {
  await open(page);
  await tickFive(page);
  // The first read after a quit is slow. Rows are not offered from what was
  // stored, or from anything the page kept: only a read gives rows.
  await page.addInitScript(() => {
    Object.assign(window, { standInHoldNextCall: true });
  });
  await page.reload();
  await page.waitForFunction(() => !!window.liveTest);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.nextCallHeld()))
    .toBe(true);
  // Nothing the page kept is drawn: there is no checklist yet.
  await expect(checklist(page)).toHaveCount(0);
  await page.evaluate(() => window.historyTest.releaseNextCall());
  await expect(rows(page)).toHaveCount(5);

  // Coming back to the checklist reads again, and shows nothing meanwhile.
  await meetingsPage(page);
  await page.evaluate(() => window.historyTest.holdNextCalls());
  await notebook(page);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.nextCallHeld()))
    .toBe(true);
  await expect(checklist(page)).toContainText('Checking…');
  for (const text of FIVE)
    await expect(checklist(page).getByText(text)).toBeHidden();
  await expect(checklist(page).getByRole('checkbox')).toHaveCount(0);
  await page.evaluate(() => window.historyTest.releaseNextCall());
  await expect(rows(page)).toHaveCount(5);
  await expect(checklist(page).getByText(TENT)).toBeVisible();
});

test('ticks work from the keyboard alone: focus stays on the box and no row moves', async ({
  page,
  browserName,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  // Safari reaches every control with Option+Tab; elsewhere Tab does.
  const tab =
    browserName === 'webkit' && process.platform === 'darwin'
      ? 'Alt+Tab'
      : 'Tab';
  const order = () => commitments(page).getByRole('listitem').allInnerTexts();
  const before = await order();
  const back = page.getByRole('button', { name: 'Back to meetings' });
  await expect(back).toBeFocused();

  // The one confirmed last comes first, then its link.
  await page.keyboard.press(tab);
  await expect(bring(page, LANTERNS)).toBeFocused();
  await page.keyboard.press(tab);
  await expect(
    commitments(page).getByRole('button', { name: `Transcript 12:04, ${P3}` }),
  ).toBeFocused();
  await page.keyboard.press(tab);
  await expect(bring(page, TENT)).toBeFocused();
  await page.keyboard.press('Space');
  await expect(bring(page, TENT)).toBeChecked();
  await expect(bring(page, TENT)).toBeFocused();
  expect(await order()).toEqual(before);

  // Past the row's link to the next box: focus has moved.
  await page.keyboard.press(tab);
  await expect(
    commitments(page).getByRole('button', {
      name: `Open saved note line 9 in ${P3}`,
    }),
  ).toBeFocused();
  await page.keyboard.press(tab);
  await expect(bring(page, MAP)).toBeFocused();
  // Long enough after the first tick that this press is a new one.
  await page.waitForTimeout(650);
  await page.keyboard.press('Space');
  await expect(bring(page, MAP)).toBeChecked();
  await expect(bring(page, MAP)).toBeFocused();

  // A question, and unticking, the same way.
  await bring(page, STAGE).focus();
  await page.waitForTimeout(650);
  await page.keyboard.press('Space');
  await expect(bring(page, STAGE)).toBeChecked();
  await expect(bring(page, STAGE)).toBeFocused();
  await expect(
    page.getByRole('button', { name: 'Open Loose ends in notebook (3)' }),
  ).toBeVisible();
  // Long enough after the tick that this press is a new one.
  await page.waitForTimeout(650);
  await page.keyboard.press('Space');
  await expect(bring(page, STAGE)).not.toBeChecked();
  await expect(bring(page, STAGE)).toBeFocused();
  expect(await stored(page)).toHaveLength(2);
  expect(await order()).toEqual(before);
});

test('one press makes one write: a double click, a key pressed twice, and a slow write', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  const writes = async () => (await sent(page, 'set_next_call_choice')).length;

  await bring(page, TENT).dblclick();
  await expect(bring(page, TENT)).toBeChecked();
  expect(await writes()).toBe(1);

  await bring(page, STAGE).focus();
  await page.keyboard.press('Space');
  await expect(bring(page, STAGE)).toBeChecked();
  // At once, as a key that bounces.
  await page.keyboard.press('Space');
  await expect(bring(page, STAGE)).toBeChecked();
  expect(await writes()).toBe(2);

  // A slow write: the box has not changed, says it is busy and keeps focus.
  await page.waitForTimeout(650);
  await page.evaluate(() => window.historyTest.holdNextChoice());
  await bring(page, MAP).focus();
  await page.keyboard.press('Space');
  await expect
    .poll(() => page.evaluate(() => window.historyTest.choiceHeld()))
    .toBe(true);
  await expect(bring(page, MAP)).not.toBeChecked();
  await expect(bring(page, MAP)).toHaveAttribute('aria-disabled', 'true');
  await expect(bring(page, MAP)).toBeFocused();
  // More presses meanwhile, on this box and on another, write nothing.
  await page.keyboard.press('Space');
  await bring(page, MAP).click({ force: true });
  await bring(page, FERRY).click({ force: true });
  await expect(bring(page, FERRY)).not.toBeChecked();
  expect(await writes()).toBe(3);
  await page.evaluate(() => window.historyTest.releaseChoice());
  await expect(bring(page, MAP)).toBeChecked();
  await expect(bring(page, FERRY)).not.toBeChecked();
  expect(await writes()).toBe(3);
  expect(await stored(page)).toHaveLength(3);
});

test('a refusal reads the page again and says what happened; the 51st choice is refused with its sentence', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  const status = view(page).getByRole('status').first();
  // The page has settled: its opening focus has landed and the marks are
  // read, so neither takes the press below or reads the page again first.
  await expect(
    page.getByRole('button', { name: 'Back to meetings' }),
  ).toBeFocused();
  await expect(card(page, P3).locator('.saved-marks')).toContainText(GATES);

  // The meeting changed where the page was not told.
  await page.evaluate(
    ([title]) => window.historyTest.changeLine(title, 0, {}, true),
    [P3],
  );
  await bring(page, STAGE).focus();
  await page.keyboard.press('Space');
  await expect(status).toHaveText('That changed since this page was read.');
  await expect(bring(page, STAGE)).not.toBeChecked();
  await expect(bring(page, STAGE)).toBeFocused();
  expect(await stored(page)).toHaveLength(0);
  // The marks beside it were read at the older revision: they are read
  // again too, not left out.
  await expect(card(page, P3).locator('.saved-marks')).toContainText(GATES);
  // The page was read again: the same press now succeeds, and the line goes.
  await page.waitForTimeout(650);
  await page.keyboard.press('Space');
  await expect(bring(page, STAGE)).toBeChecked();
  await expect(status).toHaveText('');

  // A write that fails leaves the box as it was.
  await page.waitForTimeout(650);
  await page.evaluate(() =>
    window.historyTest.failNextChoice('That could not be saved. Try again.'),
  );
  await bring(page, FERRY).click();
  await expect(status).toHaveText('That could not be saved. Try again.');
  await expect(bring(page, FERRY)).not.toBeChecked();

  // Fifty are stored; this would be the 51st.
  await page.waitForTimeout(650);
  await page.evaluate(() => window.historyTest.fillNextCall(50));
  expect(await stored(page)).toHaveLength(50);
  await bring(page, FERRY).click();
  await expect(status).toHaveText(
    'The list for your next call is full. Untick something first.',
  );
  await expect(bring(page, FERRY)).not.toBeChecked();
  expect(await sent(page, 'set_next_call_choice')).toHaveLength(4);
});

test('an edited question, a closed commitment and a changed marked line leave with one line each and no old words anywhere', async ({
  page,
}) => {
  await open(page);
  await tickFive(page);
  await page
    .getByRole('button', { name: 'Open Loose ends in notebook (5)' })
    .click();
  await expect(rows(page)).toHaveCount(5);
  const nowhere = async (text: string) => {
    await expect(checklist(page)).not.toContainText(text);
    // Not hidden only: in no name, description or attribute either.
    expect(await checklist(page).innerHTML()).not.toContain(text);
  };

  // The notes behind a question change; Rust does not announce that.
  const p3 = await kept(page, P3);
  await run(page, 'edit_kept_meeting_notes', {
    id: p3.id,
    revision: p3.revision,
    edit: P3_NOTES.replace(STAGE, 'Who approves the stage layout?'),
  });
  await meetingsPage(page);
  await notebook(page);
  // Both commitments from those notes need confirming again, with it.
  await expect(said(page)).toHaveText(
    'An open question left this list. Its notes changed. 2 commitments left this list. Their notes changed, so they need confirming again.',
  );
  await expect(rows(page)).toHaveCount(2);
  for (const text of [STAGE, TENT, MAP]) await nowhere(text);
  await expect(said(page)).not.toContainText(/stage|tent|map|Harbour|week/i);

  // A marked line changes.
  await page.evaluate(
    ([title]) =>
      window.historyTest.changeLine(title, 3, {
        text: 'Fictional: the lanterns are late.',
      }),
    [P3],
  );
  await expect(said(page)).toHaveText(
    'A commitment left this list. Its line changed, so its words are no longer shown. It is in its meeting, where it can be removed.',
  );
  await expect(rows(page)).toHaveCount(1);
  await nowhere(LANTERNS);

  // Told once: reading again says nothing more, and what led to no row was
  // removed once for each telling.
  await checklist(page).getByRole('button', { name: 'Dismiss' }).click();
  await meetingsPage(page);
  await notebook(page);
  await expect(rows(page)).toHaveCount(1);
  await expect(alert(page)).toHaveCount(0);
  expect(await sent(page, 'clear_next_call')).toEqual([
    { goneOnly: true },
    { goneOnly: true },
  ]);
  expect(await stored(page)).toHaveLength(1);
});

test('a commitment closed while TalkQTE was shut is said once when it opens, and not again', async ({
  page,
}) => {
  await open(page);
  await tickFive(page);
  // What changed while it was closed: one commitment closed, one removed.
  await page.addInitScript(() => {
    const saved = (
      window as unknown as {
        standInMeetings: { commitments?: { status: string }[] }[];
      }
    ).standInMeetings;
    const [first] = saved;
    first.commitments![0].status = 'closed';
    first.commitments!.splice(1, 1);
  });
  await reopen(page);

  await expect(said(page)).toHaveText(
    'A commitment left this list. It was closed. A commitment left this list. It or its meeting was deleted.',
  );
  await expect(rows(page)).toHaveCount(3);
  await expect(checklist(page)).not.toContainText(TENT);
  await expect(checklist(page)).not.toContainText(MAP);
  await expect.poll(() => stored(page)).toHaveLength(3);

  await reopen(page);
  await expect(rows(page)).toHaveCount(3);
  await expect(alert(page)).toHaveCount(0);
  expect(await sent(page, 'clear_next_call')).toEqual([]);
});

test('a choice whose meeting cannot be read is said once, kept, and back when it reads again', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, SUPPLIERS);
  await bring(page, BAKER).click();
  await expect(bring(page, BAKER)).toBeChecked();
  await openSeries(page, PLANNING);
  await bring(page, LICENCE).click();
  await expect(bring(page, LICENCE)).toBeChecked();
  await notebook(page);
  await expect(rows(page)).toHaveCount(2);

  await page.evaluate((title) => {
    window.historyTest.setMeetingUnreadable(title, true);
  }, S3);
  await meetingsPage(page);
  await notebook(page);
  await expect(said(page)).toHaveText(
    'A choice is not shown because its meeting couldn’t be read.',
  );
  await expect(rows(page)).toHaveCount(1);
  await expect(checklist(page)).not.toContainText(BAKER);

  // Its series page is refused whole, as Rust refuses it.
  await meetingsPage(page);
  await page.locator('.series-list-item', { hasText: SUPPLIERS }).click();
  await expect(view(page).getByRole('alert')).toContainText(
    'That meeting could not be read.',
  );
  await expect(view(page).getByRole('checkbox')).toHaveCount(0);
  await notebook(page);

  // Counted at every read, said once, and never cleared in a loop.
  await checklist(page).getByRole('button', { name: 'Dismiss' }).click();
  for (let again = 0; again < 3; again++) {
    await meetingsPage(page);
    await notebook(page);
    await expect(rows(page)).toHaveCount(1);
  }
  await expect(alert(page)).toHaveCount(0);
  expect(await sent(page, 'clear_next_call')).toEqual([{ goneOnly: true }]);
  expect(await stored(page)).toHaveLength(2);

  await page.evaluate((title) => {
    window.historyTest.setMeetingUnreadable(title, false);
  }, S3);
  await meetingsPage(page);
  await notebook(page);
  await expect(rows(page)).toHaveCount(2);
  await expect(rows(page).filter({ hasText: BAKER })).toContainText(S3);
});

test('a clear that keeps failing is tried once for what it was told, not in a loop', async ({
  page,
}) => {
  await open(page);
  await tickFive(page);
  await notebook(page);
  await expect(rows(page)).toHaveCount(5);
  await page.evaluate(() => window.historyTest.failClears(true));
  const p3 = await kept(page, P3);
  await run(page, 'update_meeting_commitment', {
    input: {
      id: { meetingId: p3.id, actionId: 'a1', notesRevision: 1 },
      meetingRevision: p3.revision,
      status: 'closed',
    },
  });
  await expect(said(page)).toHaveText(
    'A commitment left this list. It was closed.',
  );
  await expect(rows(page)).toHaveCount(4);
  await checklist(page).getByRole('button', { name: 'Dismiss' }).click();
  // Time for a loop to show itself.
  await page.waitForTimeout(600);
  expect(await sent(page, 'clear_next_call')).toEqual([{ goneOnly: true }]);
  // Still stored, and not said again at the next read.
  expect(await stored(page)).toHaveLength(5);
  await meetingsPage(page);
  await notebook(page);
  await expect(rows(page)).toHaveCount(4);
  await expect(alert(page)).toHaveCount(0);
});

test('a read that began before a write is not shown when it answers', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await bring(page, TENT).click();
  await bring(page, STAGE).click();
  await expect(bring(page, STAGE)).toBeChecked();
  await notebook(page);
  await expect(rows(page)).toHaveCount(2);

  // A slow read begins with both rows stored.
  await page.evaluate(() => window.historyTest.holdNextCall());
  await page.evaluate(() =>
    window.historyTest.changeLine('Harbour Fair planning · week 1', 0, {}),
  );
  await expect
    .poll(() => page.evaluate(() => window.historyTest.nextCallHeld()))
    .toBe(true);
  // One is taken off meanwhile, and that write is read back.
  await checklist(page)
    .getByRole('button', { name: `Remove loose end: ${STAGE}` })
    .click();
  await expect(rows(page)).toHaveCount(1);
  // The slow read answers with what it read before the write.
  await page.evaluate(async () => {
    window.historyTest.releaseNextCall();
    await new Promise((done) =>
      requestAnimationFrame(() => requestAnimationFrame(done)),
    );
  });
  await expect(rows(page)).toHaveCount(1);
  await expect(checklist(page)).not.toContainText(STAGE);
  await expect(alert(page)).toHaveCount(0);
});

test('Stop empties the stored list in a command of its own, and Bring to next call stores one row again', async ({
  page,
}) => {
  await open(page);
  await tickFive(page);
  await notebook(page);
  await call(page);
  await expect(rows(page)).toHaveCount(5);
  // Covered in this call: memory only.
  const before = await sentWhenQuiet(page);
  await checklist(page).getByRole('checkbox', { name: TENT }).check();
  await checklist(page).getByRole('checkbox', { name: STAGE }).check();
  await expect(checklist(page)).toContainText('2/5 covered');
  expect(await sentWhenQuiet(page)).toBe(before);
  expect(await stored(page)).toHaveLength(5);

  await stop(page);
  await expect(checklist(page)).toHaveCount(0);
  await expect.poll(() => stored(page)).toEqual([]);
  // One clear, after the session was stopped; no other command carried it.
  const names = (await page.evaluate(() => window.sentToNative)).map(
    (entry) => (JSON.parse(entry) as [string])[0],
  );
  expect(await sent(page, 'clear_next_call')).toEqual([{ goneOnly: false }]);
  expect(names.indexOf('clear_next_call')).toBeGreaterThan(
    names.indexOf('stop_capture'),
  );

  // What was not ticked is offered once, on this page.
  const unticked = page.getByRole('region', { name: 'Not ticked' });
  await expect(unticked.getByRole('listitem')).toHaveCount(3);
  await expect(unticked).not.toContainText(TENT);
  await expect(unticked).not.toContainText(STAGE);
  await unticked
    .getByRole('button', { name: `Bring to next call: ${LICENCE}` })
    .click();
  await expect(checklist(page)).toContainText(
    'Private · your next live session',
  );
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page)).toContainText(LICENCE);
  await expect(unticked.getByRole('listitem')).toHaveCount(2);
  const [carried, ...others] = await stored(page);
  expect(others).toEqual([]);
  expect(carried).toMatchObject({ kind: 'question', lineNumber: 2 });

  // The rest are gone with the page; the carried one is there after a quit.
  await reopen(page);
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page)).toContainText(LICENCE);
  await expect(page.getByRole('region', { name: 'Not ticked' })).toHaveCount(0);
});

test('a Stop with nothing chosen sends no command for the list', async ({
  page,
}) => {
  await open(page);
  await call(page);
  await stop(page);
  await expect(page.locator('.session-badge.is-saved')).toHaveText('Saved');
  // The read at launch said nothing is stored, and nothing has changed that.
  expect(await sent(page, 'clear_next_call')).toEqual([]);

  // A tick during the next call is stored, and that call's Stop clears it.
  await openSeries(page, PLANNING);
  await bring(page, STAGE).click();
  await expect(bring(page, STAGE)).toBeChecked();
  await notebook(page);
  await call(page);
  await expect(rows(page)).toHaveCount(1);
  await stop(page);
  await expect.poll(() => stored(page)).toEqual([]);
  expect(await sent(page, 'clear_next_call')).toEqual([{ goneOnly: false }]);
});

test('a clear that never answers does not hold the save, and one that fails says nothing and leaves the rows for the next session', async ({
  page,
}) => {
  await open(page);
  await tickFive(page);
  await notebook(page);
  await call(page);
  await expect(rows(page)).toHaveCount(5);
  await checklist(page).getByRole('checkbox', { name: TENT }).check();
  await expect(checklist(page)).toContainText('1/5 covered');
  await page.evaluate(() => {
    window.historyTest.holdClears(true);
    window.historyTest.failClears(true);
  });
  const meetingsBefore = (
    await page.evaluate(() => window.historyTest.meetings())
  ).length;
  await stop(page);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.clearHeld()))
    .toBe(true);
  // The meeting is saved while the clear is still out.
  expect(
    (await page.evaluate(() => window.historyTest.meetings())).length,
  ).toBe(meetingsBefore + 1);
  await expect(page.locator('.session-badge')).not.toHaveText('In memory');
  await expect(checklist(page)).toHaveCount(0);

  // It fails. Nothing on screen says so: there is nothing to do about it.
  await page.evaluate(() => window.historyTest.holdClears(false));
  await expect
    .poll(() => sent(page, 'list_next_call').then((all) => all.length))
    .toBeGreaterThan(2);
  await expect(page.locator('body')).not.toContainText(
    /could not be saved|couldn’t be/i,
  );
  await expect(page.getByRole('alert')).toHaveCount(0);
  expect(await stored(page)).toHaveLength(5);

  // The rows are back for the next session, read again, unticked.
  await page.evaluate(() => window.historyTest.failClears(false));
  await page.evaluate(() => window.historyTest.holdNextCall());
  await startLive(page);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.nextCallHeld()))
    .toBe(true);
  await expect(checklist(page)).toContainText('Checking…');
  await page.evaluate(() => window.historyTest.releaseNextCall());
  await expect(checklist(page)).toContainText('0/5 covered');
});

test('Bring to next call writes once however it is pressed, and a refusal says why', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await bring(page, LICENCE).click();
  await expect(bring(page, LICENCE)).toBeChecked();
  await notebook(page);
  await call(page);
  await stop(page);
  const unticked = page.getByRole('region', { name: 'Not ticked' });
  const carry = unticked.getByRole('button', {
    name: `Bring to next call: ${LICENCE}`,
  });
  await expect(carry).toBeVisible();
  await expect.poll(() => stored(page)).toEqual([]);

  // Refused: the question's notes changed after this page read it.
  const p2 = await kept(page, P2);
  await run(page, 'rename_kept_meeting', {
    id: p2.id,
    title: 'Renamed week 2',
  });
  await carry.click();
  await expect(unticked.getByRole('status')).toContainText(
    'That changed since this page was read.',
  );
  await expect(checklist(page)).toHaveCount(0);
  expect(await stored(page)).toEqual([]);
  // The row was read again and shows the meeting as it is now.
  await expect(unticked).toContainText('Renamed week 2');

  // A slow write, pressed again and again: one write.
  await page.waitForTimeout(650);
  await page.evaluate(() => window.historyTest.holdNextChoice());
  await carry.focus();
  await page.keyboard.press('Enter');
  await expect
    .poll(() => page.evaluate(() => window.historyTest.choiceHeld()))
    .toBe(true);
  await page.waitForTimeout(650);
  await page.keyboard.press('Enter');
  await carry.click();
  await page.evaluate(() => window.historyTest.releaseChoice());
  await expect(rows(page)).toHaveCount(1);
  await expect(
    checklist(page).getByRole('heading', { name: 'Loose ends' }),
  ).toBeFocused();
  expect(
    (await sent(page, 'set_next_call_choice')).filter(
      (args) => (args as { on: boolean }).on,
    ),
  ).toHaveLength(3);
  expect(await stored(page)).toHaveLength(1);
});

test('Bring to next call in Commitments stores the same choice, once, and a refusal reads the list again', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await bring(page, TENT).click();
  await expect(bring(page, TENT)).toBeChecked();
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page.getByRole('tab', { name: /Commitments/ }).click();
  const tick = (text: string) =>
    page
      .locator('.commitment-card', { hasText: text })
      .getByRole('checkbox', { name: 'Bring to next call' });
  // One commitment, whichever page ticked it.
  await expect(tick(TENT)).toBeChecked();
  await expect(tick(MAP)).not.toBeChecked();

  await page.evaluate(() => window.historyTest.holdNextChoice());
  await tick(MAP).focus();
  await page.keyboard.press('Space');
  await expect
    .poll(() => page.evaluate(() => window.historyTest.choiceHeld()))
    .toBe(true);
  await expect(tick(MAP)).not.toBeChecked();
  await expect(tick(MAP)).toBeFocused();
  // Pressed again while the write is out. (A mouse click would take focus
  // from a checkbox in Safari, whatever the page does.)
  await page.keyboard.press('Space');
  await page.keyboard.press('Space');
  await page.evaluate(() => window.historyTest.releaseChoice());
  await expect(tick(MAP)).toBeChecked();
  await expect(tick(MAP)).toBeFocused();
  expect(await stored(page)).toHaveLength(2);
  expect(await sent(page, 'set_next_call_choice')).toHaveLength(2);

  // Unticking here takes the one stored entry, also for the series page.
  await tick(TENT).click();
  await expect(tick(TENT)).not.toBeChecked();
  expect(await stored(page)).toHaveLength(1);

  await page.evaluate(() =>
    window.historyTest.failNextChoice('That changed since this page was read.'),
  );
  await tick(CRATES).click();
  await expect(page.getByRole('alert')).toHaveText(
    'That changed since this page was read.',
  );
  await expect(tick(CRATES)).not.toBeChecked();
});

test('no command carries a row’s words, and what is stored is IDs and numbers', async ({
  page,
}) => {
  const requests: string[] = [];
  page.on('request', (request) =>
    requests.push(`${request.url()}\n${request.postData() ?? ''}`),
  );
  await open(page);
  await tickFive(page);
  await openSeries(page, SUPPLIERS);
  await bring(page, BAKER).click();
  await bring(page, CRATES).click();
  await expect(bring(page, CRATES)).toBeChecked();
  // Untick and tick again, take one off on the checklist, cover two in a
  // call, stop, carry one: every path that writes.
  await bring(page, BAKER).click();
  await expect(bring(page, BAKER)).not.toBeChecked();
  await notebook(page);
  await checklist(page)
    .getByRole('button', { name: `Remove loose end: ${MAP}` })
    .click();
  await expect(rows(page)).toHaveCount(5);
  const during = await page.evaluate(() =>
    sessionStorage.getItem('standInNextCall'),
  );
  await call(page);
  await checklist(page).getByRole('checkbox', { name: TENT }).check();
  await stop(page);
  await page
    .getByRole('region', { name: 'Not ticked' })
    .getByRole('button', { name: `Bring to next call: ${STAGE}` })
    .click();
  await expect(rows(page)).toHaveCount(1);

  const found = (text: string) => WORDS.filter((word) => text.includes(word));
  const all = await page.evaluate(() => window.sentToNative);
  const writes = all.filter((entry) =>
    /^\["(set_next_call_choice|clear_next_call|list_next_call)"/.test(entry),
  );
  expect(writes.length).toBeGreaterThan(12);
  // Every command the page sent, not only these three.
  expect(found(all.join('\n'))).toEqual([]);
  expect(found(requests.join('\n'))).toEqual([]);
  // A tick is IDs, numbers and the two kinds, and nothing else.
  for (const args of await sent(page, 'set_next_call_choice')) {
    const { choice, on, ...rest } = args as {
      choice: Record<string, unknown>;
      on: boolean;
    };
    expect(rest).toEqual({});
    expect(typeof on).toBe('boolean');
    const flat = JSON.stringify(choice);
    expect(flat).toMatch(
      /^\{"kind":"(question","seriesId":"[0-9a-s]{32}","meetingId":"[0-9a-f]{32}","meetingRevision":\d+,"lineNumber":\d+|commitment","id":\{"meetingId":"[0-9a-f]{32}","notesRevision":\d+,"actionId":"[0-9a-z]{1,32}"\}(,"seriesId":"[0-9a-s]{32}")?)\}$/,
    );
  }
  // What was stored while six were chosen: nothing with a space in it.
  expect(during).toMatch(/^[\[\]{}",:0-9a-zA-Z]+$/);
  expect(
    found(
      await page.evaluate(() =>
        JSON.stringify([{ ...localStorage }, { ...sessionStorage }]),
      ),
    ),
  ).toEqual([]);
  // No meeting changed because a box was ticked.
  for (const title of [P3, P2, P1, S3])
    expect((await kept(page, title)).revision).toBe(1);
});

test('a commitment made from a marked line opens its line, and its words are held back while the page is read again', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  const row = commitments(page).getByRole('listitem').filter({
    hasText: 'Owner Tomas',
  });
  await expect(row).toContainText(LANTERNS);

  // The line changes, and what the page reads next is slow. The words go
  // from the page at once, from the name of the box too.
  await page.evaluate(() => {
    window.historyTest.holdNextVerification();
    window.historyTest.holdNextOpen();
  });
  await page.evaluate(
    ([title]) =>
      window.historyTest.changeLine(title, 3, {
        text: 'Fictional: the lanterns are late.',
      }),
    [P3],
  );
  await expect
    .poll(() => page.evaluate(() => window.historyTest.verificationHeld()))
    .toBe(true);
  await expect(row).toHaveCount(1);
  await expect(row.getByRole('checkbox')).toHaveAccessibleName(
    'Bring to next call',
  );
  expect(await commitments(page).innerHTML()).not.toContain('lanterns arrive');
  // Read again, the row has left and the mark has the line's words of now.
  await page.evaluate(() => window.historyTest.releaseOpen());
  await expect(row).toHaveCount(0);
  await expect(
    commitments(page).getByRole('heading', { name: 'Open commitments (2)' }),
  ).toBeVisible();
  await expect(card(page, P3).locator('.saved-marks')).toContainText(
    'the lanterns are late',
  );
  await expect(view(page)).not.toContainText('lanterns arrive');

  // The other marked line still opens its place in the saved meeting.
  await card(page, P3)
    .locator('.saved-marks')
    .getByRole('button', { name: GATES })
    .click();
  const saved = await kept(page, P3);
  const line = page.locator(
    `#saved-transcript-${saved.id}-${saved.revision}-saved-line-1`,
  );
  await expect(line).toBeFocused();
  await expect(line).toContainText(GATES);
});

test('marks read at another revision than the page are not shown beside it: the page is read again', async ({
  page,
}) => {
  await open(page);
  // The page is read, and the read of the last meeting's marks is slow.
  await page.evaluate(() => window.historyTest.holdNextOpen(true));
  await openSeries(page, PLANNING);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.openHeld()))
    .toBe(true);
  const marks = card(page, P3).locator('.saved-marks');
  await expect(card(page, P3)).toContainText('Last meeting');
  await expect(marks).toHaveCount(0);
  await expect(commitments(page)).toContainText(LANTERNS);
  // Meanwhile a marked line changes, and nothing tells the page.
  await page.evaluate(
    ([title]) =>
      window.historyTest.changeLine(
        title,
        3,
        { text: 'Fictional: the lanterns are late.' },
        true,
      ),
    [P3],
  );
  await page.evaluate(() => window.historyTest.releaseOpen());
  // The marks are of a newer meeting than the page: the page is read again,
  // and the commitment that quoted the old line is gone with it.
  await expect(marks).toContainText('the lanterns are late');
  await expect(
    commitments(page).getByRole('heading', { name: 'Open commitments (2)' }),
  ).toBeVisible();
  await expect(view(page)).not.toContainText('lanterns arrive');
});

test('the transcript link of a marked line’s commitment opens that line', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await page.getByRole('button', { name: `Transcript 12:04, ${P3}` }).click();
  const saved = await kept(page, P3);
  const line = page.locator(
    `#saved-transcript-${saved.id}-${saved.revision}-saved-line-3`,
  );
  await expect(line).toBeFocused();
  await expect(line).toContainText(LANTERNS);
});

test('unlinking says how many choices went with it, and takes none of another meeting or series', async ({
  page,
}) => {
  await open(page);
  await tickFive(page);
  await openSeries(page, SUPPLIERS);
  await bring(page, BAKER).click();
  await expect(bring(page, BAKER)).toBeChecked();
  await openSeries(page, PLANNING);
  await page.getByRole('button', { name: `Unlink ${P3}` }).click();
  await expect(view(page).getByRole('status').first()).toHaveText(
    'Unlinked from series. 4 chosen for your next call went with it. The meeting was not changed.',
  );
  await expect(page.locator('.series-meeting-card h2')).toHaveText([P2, P1]);
  await expect(bring(page, LICENCE)).toBeChecked();
  await expect(
    page.getByRole('button', { name: 'Open Loose ends in notebook (2)' }),
  ).toBeVisible();
  expect(await stored(page)).toHaveLength(2);

  // On the checklist the same is said without a title, name or quote.
  await page
    .getByRole('button', { name: 'Open Loose ends in notebook (2)' })
    .click();
  await expect(rows(page)).toHaveCount(2);
  await expect(said(page)).toHaveText(
    'An open question left this list. Its meeting was deleted or its series changed. 3 commitments left this list. Their meeting was deleted or their series changed.',
  );
});

for (const width of [390, 1320]) {
  test(`the checklist before a call, after a quit, fits and passes the accessibility scan at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page);
    await tickFive(page);
    await reopen(page);
    await expect(rows(page)).toHaveCount(5);
    expect(await fits(page)).toBeLessThanOrEqual(0);
    const axe = await new AxeBuilder({ page })
      .include('.loose-ends-panel')
      .analyze();
    expect(axe.violations).toEqual([]);
    await shot(page, `checklist-reopened-${width}`);

    // A refusal on the series page, at this width.
    await openSeries(page, PLANNING);
    await page.evaluate(
      ([title]) => window.historyTest.changeLine(title, 0, {}, true),
      [P3],
    );
    await bring(page, FERRY).click();
    await expect(view(page).getByRole('status').first()).toHaveText(
      'That changed since this page was read.',
    );
    expect(await fits(page)).toBeLessThanOrEqual(0);
    await shot(page, `series-refused-${width}`);
    const scan = await new AxeBuilder({ page })
      .include('.series-view')
      .analyze();
    expect(scan.violations).toEqual([]);

    // A row that left, said on the checklist.
    const p3 = await kept(page, P3);
    await run(page, 'update_meeting_commitment', {
      input: {
        id: { meetingId: p3.id, actionId: 'a1', notesRevision: 1 },
        meetingRevision: p3.revision,
        status: 'closed',
      },
    });
    await notebook(page);
    await expect(said(page)).toHaveText(
      'A commitment left this list. It was closed.',
    );
    expect(await fits(page)).toBeLessThanOrEqual(0);
    await shot(page, `checklist-row-left-${width}`);
  });
}

/** Ticks these on the series page that is open. */
async function tick(page: Page, ...texts: string[]) {
  for (const text of texts) {
    await bring(page, text).click();
    await expect(bring(page, text)).toBeChecked();
  }
}
const editNotes = async (page: Page, title: string, edit: string) => {
  const { id, revision } = await kept(page, title);
  await run(page, 'edit_kept_meeting_notes', { id, revision, edit });
};
/** Says that saved history changed, with nothing of these rows changed, and
 * waits for the checklist's own read of it to have been answered. */
async function historyRead(page: Page) {
  const before = (await sent(page, 'list_next_call')).length;
  await page.evaluate(
    (title) => window.historyTest.changeLine(title, 0, {}),
    P1,
  );
  await expect
    .poll(async () => (await sent(page, 'list_next_call')).length)
    .toBeGreaterThan(before);
  await painted(page);
}
const painted = (page: Page) =>
  page.evaluate(async () => {
    for (let frame = 0; frame < 4; frame++)
      await new Promise((done) => requestAnimationFrame(done));
  });
const unticked = (page: Page) =>
  page.getByRole('region', { name: 'Not ticked' });
const carry = (page: Page, text: string) =>
  unticked(page).getByRole('button', { name: `Bring to next call: ${text}` });
const held = (page: Page, what: 'clearHeld' | 'choiceHeld' | 'nextCallHeld') =>
  expect
    .poll(() => page.evaluate((name) => window.historyTest[name](), what))
    .toBe(true);

test('what left while another page was open is all said when the checklist opens, and nothing is removed before that', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await tick(page, LICENCE, TENT);
  // Two departures, each read by the page while Meetings is on screen.
  await editNotes(page, P2, '## Open questions\n- Who brings the ladders?');
  await historyRead(page);
  const p3 = await kept(page, P3);
  await run(page, 'update_meeting_commitment', {
    input: {
      id: { meetingId: p3.id, actionId: 'a1', notesRevision: 1 },
      meetingRevision: p3.revision,
      status: 'closed',
    },
  });
  await historyRead(page);
  // Nobody has been told, so a quit here must still find them.
  expect(await sent(page, 'clear_next_call')).toEqual([]);
  expect(await stored(page)).toHaveLength(2);

  await notebook(page);
  await expect(said(page)).toHaveText(
    'An open question left this list. Its notes changed. A commitment left this list. It was closed.',
  );
  await expect.poll(() => stored(page)).toEqual([]);
  expect(await sent(page, 'clear_next_call')).toEqual([{ goneOnly: true }]);

  // Said once.
  await checklist(page).getByRole('button', { name: 'Dismiss' }).click();
  await meetingsPage(page);
  await notebook(page);
  await painted(page);
  await expect(alert(page)).toHaveCount(0);
});

test('a row unticked on the series page is not said to have left', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await tick(page, LICENCE, TENT);
  await bring(page, LICENCE).click();
  await expect(bring(page, LICENCE)).not.toBeChecked();
  await historyRead(page);
  await notebook(page);
  await expect(rows(page)).toHaveCount(1);
  await expect(checklist(page)).toContainText('0/1 covered');
  await expect(alert(page)).toHaveCount(0);
});

test('a row taken off is not said to have left, whichever answer comes first', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await tick(page, STAGE, LICENCE);
  await notebook(page);
  await expect(rows(page)).toHaveCount(2);
  // A read is out when Remove is pressed, and Rust serves it after the
  // write. The write is stored and announced before it is answered.
  await page.evaluate(() => {
    window.historyTest.holdNextCall(true);
    window.historyTest.changeLine('Harbour Fair planning · week 1', 0, {});
  });
  await held(page, 'nextCallHeld');
  await page.evaluate(() => window.historyTest.holdNextChoice(true));
  await checklist(page)
    .getByRole('button', { name: `Remove loose end: ${STAGE}` })
    .click();
  await held(page, 'choiceHeld');
  await painted(page);
  await expect(alert(page)).toHaveCount(0);
  await page.evaluate(() => window.historyTest.releaseNextCall());
  await painted(page);
  await expect(alert(page)).toHaveCount(0);
  await page.evaluate(() => window.historyTest.releaseChoice());
  await expect(rows(page)).toHaveCount(1);
  await painted(page);
  await expect(alert(page)).toHaveCount(0);
});

test('a write still out at Stop does not bring the ended call’s rows back or say that one left', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await tick(page, STAGE, LICENCE);
  await notebook(page);
  await call(page);
  await expect(rows(page)).toHaveCount(2);
  await page.evaluate(() => {
    window.historyTest.holdNextChoice();
    window.historyTest.holdClears(true);
  });
  await checklist(page)
    .getByRole('button', { name: `Remove loose end: ${STAGE}` })
    .click();
  await held(page, 'choiceHeld');
  await stop(page);
  await page.evaluate(() => window.historyTest.releaseChoice());
  await held(page, 'clearHeld');
  await painted(page);
  await expect(checklist(page)).toHaveCount(0);
  await page.evaluate(() => window.historyTest.holdClears(false));
  await expect.poll(() => stored(page)).toEqual([]);
  await painted(page);
  await expect(checklist(page)).toHaveCount(0);
});

test('a read still out at Stop does not bring the ended call’s rows back', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await tick(page, STAGE, LICENCE);
  await notebook(page);
  await call(page);
  await expect(rows(page)).toHaveCount(2);
  await page.evaluate(() => {
    window.historyTest.holdNextCalls();
    window.historyTest.changeLine('Harbour Fair planning · week 1', 0, {});
  });
  await held(page, 'nextCallHeld');
  await page.evaluate(() => window.historyTest.holdClears(true));
  await stop(page);
  await held(page, 'clearHeld');
  await page.evaluate(() => window.historyTest.releaseNextCall());
  await painted(page);
  await expect(checklist(page)).toHaveCount(0);
  await page.evaluate(() => window.historyTest.holdClears(false));
  await expect.poll(() => stored(page)).toEqual([]);
  await painted(page);
  await expect(checklist(page)).toHaveCount(0);
});

test('a row carried while the clear at Stop is still out waits for it and is kept', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await tick(page, STAGE, LICENCE);
  await notebook(page);
  await call(page);
  await expect(rows(page)).toHaveCount(2);
  await page.evaluate(() => window.historyTest.holdClears(true));
  await stop(page);
  await held(page, 'clearHeld');
  await carry(page, LICENCE).click();
  await painted(page);
  // Not sent yet: the clear would take it.
  expect(await sent(page, 'set_next_call_choice')).toHaveLength(2);
  await page.evaluate(() => window.historyTest.holdClears(false));
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page)).toContainText(LICENCE);
  await expect(carry(page, LICENCE)).toHaveCount(0);
  await expect(carry(page, STAGE)).toBeVisible();
  expect(await stored(page)).toHaveLength(1);
  expect(await sent(page, 'set_next_call_choice')).toHaveLength(3);
});

test('a refused carry keeps focus on its own row, so Enter tries the same one again', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await tick(page, STAGE, LICENCE);
  await notebook(page);
  await call(page);
  await stop(page);
  await expect.poll(() => stored(page)).toEqual([]);
  await page.evaluate(() =>
    window.historyTest.failNextChoice('That could not be saved. Try again.'),
  );
  await carry(page, STAGE).focus();
  await page.keyboard.press('Enter');
  await expect(unticked(page).getByRole('status')).toContainText('Try again');
  await page.waitForTimeout(650);
  await expect(carry(page, STAGE)).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page)).toContainText(STAGE);
  // Stored now, so its row went and focus moved to the one that is left.
  await expect(carry(page, LICENCE)).toBeFocused();
  expect(await stored(page)).toHaveLength(1);
});

test('another question on a covered line is not covered, and the one that left is said', async ({
  page,
}) => {
  const LADDERS = 'Who brings the ladders?';
  await open(page);
  await openSeries(page, PLANNING);
  await tick(page, LICENCE);
  await notebook(page);
  await call(page);
  await checklist(page).getByRole('checkbox', { name: LICENCE }).check();
  await expect(checklist(page)).toContainText('1/1 covered');
  await openSeries(page, PLANNING);
  await editNotes(page, P2, `## Open questions\n- ${LADDERS}`);
  await openSeries(page, PLANNING);
  await bring(page, LADDERS, 'this').click();
  await expect(bring(page, LADDERS, 'this')).toBeChecked();
  await notebook(page);
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page)).toContainText(LADDERS);
  await expect(checklist(page)).toContainText('0/1 covered');
  await expect(said(page)).toHaveText(
    'An open question left this list. Its notes changed.',
  );
  // Not covered, so it is offered after Stop.
  await stop(page);
  await expect(carry(page, LADDERS)).toBeVisible();
});

test('a call that ends while the rows cannot be read keeps them, says so, and offers none of them twice', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await tick(page, STAGE, LICENCE);
  await notebook(page);
  await call(page);
  await expect(rows(page)).toHaveCount(2);
  await checklist(page).getByRole('checkbox', { name: STAGE }).check();
  await expect(checklist(page)).toContainText('1/2 covered');
  await page.evaluate(() => {
    window.historyTest.setAvailability('unavailable');
    window.historyTest.changeLine('Harbour Fair planning · week 1', 0, {});
  });
  await expect(said(page)).toHaveText(
    'Loose ends couldn’t be read, so none are shown.',
  );
  await expect(rows(page)).toHaveCount(0);
  await page.evaluate(() => window.historyTest.setAvailability('on'));
  await stop(page);

  const KEPT =
    'Loose ends couldn’t be read when the call ended, so they stay for your next call. What you covered is not ticked any more.';
  await expect(said(page)).toHaveText(KEPT);
  await expect(rows(page)).toHaveCount(2);
  await expect(checklist(page)).toContainText('0/2 covered');
  // On the checklist only: not offered to be carried as well.
  await expect(unticked(page)).toHaveCount(0);
  expect(await sent(page, 'clear_next_call')).toEqual([]);
  expect(await stored(page)).toHaveLength(2);

  // The next session has each row once, and still says why.
  await call(page);
  await expect(rows(page)).toHaveCount(2);
  await expect(checklist(page)).toContainText('0/2 covered');
  await expect(said(page)).toHaveText(KEPT);
  // That call was read, so its Stop empties the list as always.
  await stop(page);
  await expect.poll(() => stored(page)).toEqual([]);
  await expect(unticked(page).getByRole('listitem')).toHaveCount(2);
});

for (const next of ['Clear', 'Notebook', 'another page'])
  test(`the sentence that the rows were kept goes with the last of them: ${next}`, async ({
    page,
  }) => {
    await open(page);
    await openSeries(page, PLANNING);
    await tick(page, STAGE, LICENCE);
    await notebook(page);
    await call(page);
    await expect(rows(page)).toHaveCount(2);
    await page.evaluate(() => {
      window.historyTest.setAvailability('unavailable');
      window.historyTest.changeLine('Harbour Fair planning · week 1', 0, {});
    });
    await expect(rows(page)).toHaveCount(0);
    await page.evaluate(() => window.historyTest.setAvailability('on'));
    await stop(page);
    await expect(said(page)).toHaveText(
      'Loose ends couldn’t be read when the call ended, so they stay for your next call.',
    );
    await expect(rows(page)).toHaveCount(2);

    if (next === 'Clear')
      await checklist(page).getByRole('button', { name: 'Clear' }).click();
    else {
      await call(page);
      await expect(rows(page)).toHaveCount(2);
      if (next === 'Notebook') await stop(page);
      else {
        await meetingsPage(page);
        await page.evaluate(() =>
          window.liveTest.publish({ status: 'ended' } as never),
        );
      }
    }
    await expect.poll(() => stored(page)).toEqual([]);
    await painted(page);
    if (next === 'another page') await notebook(page);
    await painted(page);
    await expect(checklist(page)).toHaveCount(0);
  });

test('choosing two entries to pair clears why a tick was refused', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await page.evaluate(() =>
    window.historyTest.failNextChoice('That could not be saved. Try again.'),
  );
  await bring(page, TENT).click();
  const status = view(page).getByRole('status').first();
  await expect(status).toHaveText('That could not be saved. Try again.');
  await page.getByRole('button', { name: 'Pair two entries' }).click();
  await expect(page.locator('.series-pairing-bar')).toBeVisible();
  await expect(status).toHaveText('');
});

test('two rows carried while the first write is still out end with focus on the checklist', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await tick(page, STAGE, LICENCE);
  await notebook(page);
  await call(page);
  await stop(page);
  await expect.poll(() => stored(page)).toEqual([]);
  await page.evaluate(() => window.historyTest.holdNextChoice());
  await carry(page, STAGE).focus();
  await page.keyboard.press('Enter');
  await held(page, 'choiceHeld');
  await page.waitForTimeout(650);
  await carry(page, LICENCE).focus();
  await page.keyboard.press('Enter');
  await page.evaluate(() => window.historyTest.releaseChoice());
  await expect(rows(page)).toHaveCount(2);
  await expect(
    checklist(page).getByRole('heading', { name: 'Loose ends' }),
  ).toBeFocused();
});

test('a double click carries one row and ticks one box, however late its second click is handled', async ({
  page,
}) => {
  const late = async (x: number, y: number, done: () => Promise<void>) => {
    await page.mouse.click(x, y);
    await done();
    // The page is busy past the time that a clock would allow.
    await page.evaluate(() => {
      const end = performance.now() + 700;
      while (performance.now() < end);
    });
    await page.mouse.down({ clickCount: 2 });
    await page.mouse.up({ clickCount: 2 });
    await painted(page);
  };
  await open(page);
  await meetingsPage(page);
  await page.getByRole('tab', { name: /Commitments/ }).click();
  const box = (text: string) =>
    page
      .locator('.commitment-card', { hasText: text })
      .getByRole('checkbox', { name: 'Bring to next call' });
  // The first tick adds a button above the list, which can move the rows.
  await box(CRATES).click();
  await expect(box(CRATES)).toBeChecked();
  await box(MAP).scrollIntoViewIfNeeded();
  const at = (await box(MAP).boundingBox())!;
  await late(at.x + 5, at.y + 5, () => expect(box(MAP)).toBeChecked());
  // The second click was on the same box.
  expect((await box(MAP).boundingBox())!.y).toBe(at.y);
  await expect(box(MAP)).toBeChecked();
  expect(await sent(page, 'set_next_call_choice')).toHaveLength(2);

  await page.getByRole('tab', { name: 'All meetings' }).click();
  await openSeries(page, PLANNING);
  await tick(page, STAGE, LICENCE);
  await notebook(page);
  await call(page);
  await stop(page);
  await expect.poll(() => stored(page)).toEqual([]);
  await expect(unticked(page).getByRole('listitem')).toHaveCount(4);
  await carry(page, STAGE).scrollIntoViewIfNeeded();
  const button = (await carry(page, STAGE).boundingBox())!;
  await late(button.x + 10, button.y + 10, () =>
    expect(rows(page)).toHaveCount(1),
  );
  await expect(unticked(page).getByRole('listitem')).toHaveCount(3);
  expect(await stored(page)).toHaveLength(1);
});

test('a key press on another row straight after a tick counts', async ({
  page,
}) => {
  await open(page);
  await openSeries(page, PLANNING);
  await expect(
    page.getByRole('button', { name: 'Back to meetings' }),
  ).toBeFocused();
  await bring(page, TENT).focus();
  await page.keyboard.press('Space');
  await expect(bring(page, TENT)).toBeChecked();
  await expect(bring(page, TENT)).toHaveAttribute('aria-disabled', 'false');
  await bring(page, MAP).focus();
  await expect(bring(page, MAP)).toBeFocused();
  await page.keyboard.press('Space');
  await expect(bring(page, MAP)).toBeChecked();
  expect(await sent(page, 'set_next_call_choice')).toHaveLength(2);
});

test('at 390 px a held marked line keeps its height, and a refusal is in view where it was pressed', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 700 });
  await open(page);
  await openSeries(page, PLANNING);
  await expect(card(page, P3).locator('.saved-marks')).toContainText(GATES);
  const top = () =>
    bring(page, LICENCE).evaluate(
      (box) => box.getBoundingClientRect().top + scrollY,
    );
  const before = await top();
  await page.evaluate(() => {
    window.historyTest.holdNextVerification();
    window.historyTest.changeLine('Harbour Fair suppliers · week 1', 0, {});
  });
  await expect
    .poll(() => page.evaluate(() => window.historyTest.verificationHeld()))
    .toBe(true);
  await expect(commitments(page)).not.toContainText(LANTERNS);
  expect(Math.abs((await top()) - before)).toBeLessThan(1);
  await page.evaluate(() => window.historyTest.releaseVerification());
  await expect(commitments(page)).toContainText(LANTERNS);

  await page.evaluate(() =>
    window.historyTest.failNextChoice('That could not be saved. Try again.'),
  );
  await bring(page, LICENCE).click();
  const status = view(page).getByRole('status').first();
  await expect(status).toHaveText('That could not be saved. Try again.');
  await expect(status).toBeInViewport({ ratio: 1 });
  await expect(bring(page, LICENCE)).toBeInViewport();
  if (process.env.BEFORE_CALL_SHOTS)
    await page.screenshot({
      path: `${process.env.BEFORE_CALL_SHOTS}/series-refused-in-view-390-${test.info().project.name}.png`,
    });
});

for (const width of [390, 1320])
  test(`at ${width} px the boxes say what a tick does, once over each list, clear of the line above the page`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await open(page);
    await openSeries(page, PLANNING);
    // The commitments, and the questions of weeks 3 and 2.
    const words = view(page).getByText('Bring to next call', { exact: true });
    const shown = view(page).locator('.series-pick-heading');
    await expect(shown).toHaveText(Array(3).fill('Bring to next call'));
    await expect(words.first()).toBeVisible();
    for (const [at, text] of [TENT, STAGE, LICENCE].entries()) {
      const list = view(page)
        .locator('.series-item-list')
        .filter({
          has: page.getByRole('checkbox', { name: new RegExp(text) }),
        });
      const heading = (await shown.nth(at).boundingBox())!;
      const box = (await list.getByRole('checkbox').first().boundingBox())!;
      const gap = box.y - (heading.y + heading.height);
      expect(gap).toBeGreaterThanOrEqual(0);
      expect(gap).toBeLessThan(32);
      expect(Math.abs(box.x - heading.x - 16)).toBeLessThan(4);
    }
    const line = (await page.locator('.ci-rule').boundingBox())!;
    const back = (await page
      .getByRole('button', { name: 'Back to meetings' })
      .boundingBox())!;
    expect(back.y - (line.y + line.height)).toBeGreaterThanOrEqual(12);

    await call(page);
    await openSeries(page, PLANNING);
    await expect(shown).toHaveText(Array(3).fill('Bring to this call'));
  });

test('a date that wraps keeps AM beside its time', async ({ page }) => {
  await open(page);
  await openSeries(page, PLANNING);
  const source = commitments(page).locator('.series-commitment-source').first();
  let wrapped = 0;
  for (let width = 340; width <= 940; width += 6) {
    await page.setViewportSize({ width, height: 900 });
    const lines = await source.evaluate((element) => {
      const range = document.createRange();
      range.selectNodeContents(element);
      const tops = (from: Range) =>
        new Set([...from.getClientRects()].map(({ top }) => Math.round(top)))
          .size;
      const all = tops(range);
      const text = element.lastChild!;
      range.setStart(text, text.textContent!.length - 8);
      range.setEnd(text, text.textContent!.length);
      return { all, time: tops(range), said: range.toString() };
    });
    expect(lines.said).toMatch(/^\d\d:\d\d\s[AP]M$/);
    expect(lines.time, `at ${width} px`).toBe(1);
    if (lines.all > 1) wrapped++;
  }
  expect(wrapped).toBeGreaterThan(0);
});
