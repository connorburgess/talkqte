// After Stop: the marks, the checklist rows nobody ticked and the topics, on
// the ended session screen. Fictional meetings only; no capture, provider or
// network request.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type { KeptMeeting } from '../src/lib/meetingHistory';
import type { LiveList, Segment } from '../src/lib/types';
import { heldArrowIsLeftAlone } from './fixtures/held-keys';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-microphone';

// The checklist's words. Each is in the earlier meeting it came from, and
// must reach nothing else.
const PRICING = 'Send revised crate pricing sheet before Thursday.';
const PERMIT = 'Confirm harbor permit renewal window.';
const SIGNAGE = 'Will the pier signage ship before Friday?';
const KEYS = 'Who holds the spare loading bay keys?';

const note = (lineNumber: number, text: string) => ({
  kind: 'note' as const,
  lineNumber,
  sectionHeading: 'Action items',
  lineText: `- ${text}`,
});
const confirmed = (actionId: string, lineNumber: number, text: string) => ({
  actionId,
  notesRevision: 1,
  sources: [note(lineNumber, text)],
  quotedText: text,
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
      '## Open questions',
      `- ${SIGNAGE}`,
      `- ${KEYS}`,
      '',
      '## Action items',
      `- ${PRICING}`,
      `- ${PERMIT}`,
    ].join('\n'),
    notesRevision: 1,
    commitments: [confirmed('a1', 6, PRICING), confirmed('a2', 7, PERMIT)],
    cues: [],
    transcript: [{ atMs: 8_000, text: 'I will send the revised pricing.' }],
  },
  {
    title: 'Meridian supplier kickoff',
    startedAtMs: 1_750_200_000_000,
    durationMs: 1_500_000,
    sources: 'microphone',
    notes: '',
    meetingNotes: ['## Decisions', '- Use the north gate.'].join('\n'),
    notesRevision: 1,
    cues: [],
    transcript: [{ atMs: 12_000, text: 'Let us use the north gate.' }],
  },
];

const LINES: Segment[] = [
  'Fictional: the crate deposit comes back on the 14th.',
  'Fictional: the north gate stays shut until the permit is signed.',
  'Fictional: I can send the pallet sizes tonight.',
  'Fictional: nobody has the spare keys for the loading bay.',
].map((text, index) => ({
  id: `w-${index}`,
  atMs: (index + 1) * 61_000,
  speaker: index % 2 ? 'You' : 'Speaker 1',
  ...(index % 2 ? {} : { speakerId: 0 }),
  text,
}));
const MARKED = [LINES[0], LINES[3]];

/** Longer than the time in which a second press is taken for the first. */
const SETTLED_MS = 650;

const TOPICS: LiveList = {
  phase: 'updated',
  updatedAtMs: 240_000,
  sections: ['topic'],
  items: ['Crate deposit', 'Loading bay keys'].map((text, index) => ({
    id: `T${index}`,
    section: 'topic',
    text,
    state: 'open',
    addedAtMs: 60_000 * (index + 1),
    changedAtMs: 60_000 * (index + 1),
    citations: [],
  })),
};

declare global {
  interface Window {
    /** Every command the page sent to the native side, with its arguments. */
    sentToNative: string[];
    /** Keeps every read of the commitments waiting until it is answered. */
    holdCommitments: () => void;
    /** Lets the waiting reads through, or fails them. */
    answerCommitments: (fail?: boolean) => void;
  }
}

/** Records everything the page hands to the native side: the only writer of
 * the data folder, the recovery copy, exports and provider requests. */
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
    let gate: Promise<void> | null = null;
    let answer: ((fail?: boolean) => void) | null = null;
    window.holdCommitments = () => {
      gate = new Promise<void>((resolve, reject) => {
        answer = (fail) => (fail ? reject(new Error('unreadable')) : resolve());
      });
      gate.catch(() => {});
    };
    window.answerCommitments = (fail) => {
      answer?.(fail);
      if (!fail) gate = null;
    };
    native.invoke = async (command, args, options) => {
      window.sentToNative.push(JSON.stringify([command, args ?? null]));
      if (command === 'list_meeting_commitments' && gate) await gate;
      return invoke(command, args, options);
    };
  });
}

async function open(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.addInitScript((saved) => {
    (window as typeof window & { standInMeetings?: unknown }).standInMeetings =
      saved;
  }, MEETINGS);
  await standIn(page);
  await recordNative(page);
}

const notebook = (page: Page) =>
  page.getByRole('button', { name: 'Notebook', exact: true });
const meetings = (page: Page) =>
  page.getByRole('button', { name: 'Meetings', exact: true });
const checklist = (page: Page) =>
  page.getByRole('region', { name: 'Loose ends' });
const marks = (page: Page) => page.getByRole('region', { name: 'Marks' });
const unticked = (page: Page) =>
  page.getByRole('region', { name: 'Not ticked' });
const liveList = (page: Page) =>
  page.getByRole('region', { name: 'Live list' });

async function chooseCommitments(page: Page, ...texts: string[]) {
  await meetings(page).click();
  await page.getByRole('tab', { name: /Commitments/ }).click();
  for (const text of texts)
    await page
      .locator('.commitment-card', { hasText: text })
      .getByRole('checkbox', { name: /^Bring to (this|next) call$/ })
      .check();
  await page
    .getByRole('button', {
      name: `Open Loose ends in notebook (${texts.length})`,
    })
    .click();
}

/** Links the two fictional meetings and puts open questions on the checklist,
 * beside `already` rows chosen before. */
async function chooseQuestions(
  page: Page,
  already: number,
  ...texts: string[]
) {
  await meetings(page).click();
  await page.getByRole('button', { name: /^Meridian supplier call/ }).click();
  await page
    .getByRole('button', { name: 'Link meetings', exact: true })
    .click();
  const dialog = page.getByRole('dialog', { name: 'Link meetings' });
  await dialog.getByLabel('Series name').fill('Meridian supplier');
  await dialog
    .locator('label.series-picker-option-label', {
      hasText: 'Meridian supplier kickoff',
    })
    .locator('input[type="checkbox"]')
    .check();
  await dialog.getByRole('button', { name: 'Save links', exact: true }).click();
  for (const text of texts)
    await page
      .getByRole('checkbox', { name: `Bring to next call: ${text}` })
      .check();
  await page
    .getByRole('button', {
      name: `Open Loose ends in notebook (${already + texts.length})`,
    })
    .click();
}

/** A call with four lines, two of them marked, and two topics. */
async function call(page: Page, marked = MARKED) {
  await startLive(page);
  await page.evaluate(
    ({ transcript, markedLines, liveList }) =>
      window.liveTest.publish({
        transcript,
        markedLines,
        liveList,
        elapsedMs: 250_000,
      }),
    {
      transcript: LINES,
      markedLines: marked.map((line) => line.id),
      liveList: TOPICS,
    },
  );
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
  // As Rust does at Stop: the list it kept is marked as ended.
  await page.evaluate(() => {
    const { liveList } = window.liveTest.session();
    return liveList
      ? window.liveTest.publish({ liveList: { ...liveList, phase: 'ended' } })
      : undefined;
  });
}

/** Two commitments on the checklist, one ticked, in a call that is stopped. */
async function proofSession(page: Page) {
  await open(page);
  await chooseCommitments(page, PRICING, PERMIT);
  await call(page);
  await checklist(page).getByRole('checkbox', { name: PRICING }).check();
  await expect(checklist(page)).toContainText('1/2 covered');
  await stop(page);
}

const savedCall = (page: Page) =>
  page.evaluate(() => {
    const [newest] = window.historyTest.meetings();
    return newest;
  });

for (const width of [390, 1320]) {
  test(`after Stop the page shows the two marks, the one row not ticked and the topics, at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await proofSession(page);

    await expect(marks(page).getByRole('listitem')).toHaveText([
      `1:01Speaker 1 ${MARKED[0].text}`,
      `4:04 ${MARKED[1].text}`,
    ]);
    await expect(unticked(page).getByRole('listitem')).toHaveCount(1);
    await expect(unticked(page).getByRole('listitem')).toContainText(PERMIT);
    await expect(unticked(page)).toContainText('Meridian supplier call');
    // The ticked row is nowhere, and nothing says what was missed.
    await expect(page.locator('.companion')).not.toContainText(PRICING);
    await expect(checklist(page)).toHaveCount(0);
    await expect(liveList(page).locator('.live-list-topic')).toHaveText([
      'Crate deposit',
      ' · Loading bay keys',
    ]);
    // Quiet: one action, and no words about how it works.
    await expect(unticked(page).getByRole('button')).toHaveText([
      'Carry to next call',
    ]);
    await expect(unticked(page).locator('p')).toHaveCount(0);
    await expect(marks(page).locator('p')).toHaveCount(0);

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - innerWidth,
      ),
    ).toBeLessThanOrEqual(0);
    const axe = await new AxeBuilder({ page }).include('.companion').analyze();
    expect(axe.violations).toEqual([]);
    await marks(page).scrollIntoViewIfNeeded();
    if (process.env.WRAP_UP_SHOTS)
      await page.screenshot({
        path: `${process.env.WRAP_UP_SHOTS}/wrap-up-all-${width}-${test.info().project.name}.png`,
        fullPage: true,
      });
  });

  test(`each mark opens its line in the saved meeting, at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await proofSession(page);
    const saved = await savedCall(page);
    for (const line of MARKED) {
      await marks(page).getByRole('button', { name: line.text }).click();
      await expect(
        page.getByRole('heading', { name: saved.title, level: 1 }),
      ).toBeVisible();
      const index = LINES.indexOf(line);
      const target = page.locator(
        `#saved-transcript-${saved.id}-${saved.revision}-saved-line-${index}`,
      );
      await expect(target).toBeFocused();
      await expect(target).toContainText(line.text);
      await expect(target).toBeInViewport();
      await notebook(page).click();
    }
  });
}

test('the row not ticked is gone once the page is left, and marks and topics stay', async ({
  page,
}) => {
  await proofSession(page);
  await expect(unticked(page)).toContainText(PERMIT);

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await notebook(page).click();

  await expect(
    page.getByRole('heading', { name: 'Live session ended' }),
  ).toBeVisible();
  await expect(marks(page).getByRole('listitem')).toHaveCount(2);
  await expect(liveList(page)).toContainText('Crate deposit');
  await expect(unticked(page)).toHaveCount(0);
  await expect(checklist(page)).toHaveCount(0);
  await expect(page.locator('.companion')).not.toContainText(PERMIT);
});

test('a session stopped while another page is open keeps no row', async ({
  page,
}) => {
  await open(page);
  await chooseCommitments(page, PRICING, PERMIT);
  await call(page);
  await meetings(page).click();
  // As the menu bar or the end of the call stops it.
  await page.evaluate(() =>
    window.liveTest.publish({ status: 'ended', cue: null }),
  );
  await notebook(page).click();

  await expect(
    page.getByRole('heading', { name: 'Live session ended' }),
  ).toBeVisible();
  await expect(marks(page).getByRole('listitem')).toHaveCount(2);
  await expect(unticked(page)).toHaveCount(0);
  await expect(checklist(page)).toHaveCount(0);
});

test('a window that closes during the call reads its choices back, unticked, and stored none of their words', async ({
  page,
}) => {
  await open(page);
  await chooseCommitments(page, PRICING, PERMIT);
  await call(page);
  await expect(checklist(page)).toContainText(PERMIT);

  // What is stored is the choice, as IDs: none of the rows' words.
  const stored = await page.evaluate(() =>
    JSON.stringify([{ ...localStorage }, { ...sessionStorage }]),
  );
  expect(stored).not.toContain(PERMIT);
  expect(stored).not.toContain(PRICING);
  await page.reload();
  await page.waitForFunction(() => !!window.liveTest);

  // The call is gone with the window. Its choices were not cleared by a
  // Stop, so they are read again for the next session, and nothing is
  // offered as not ticked.
  await expect(checklist(page)).toContainText(
    'Private · your next live session',
  );
  await expect(checklist(page)).toContainText('0/2 covered');
  await expect(checklist(page)).toContainText(PERMIT);
  await expect(unticked(page)).toHaveCount(0);
});

test('the checklist words reach no command, request, saved meeting, export or storage', async ({
  page,
}) => {
  const requests: string[] = [];
  page.on('request', (request) =>
    requests.push(`${request.url()}\n${request.postData() ?? ''}`),
  );
  await open(page);
  const before = await page.evaluate(() =>
    JSON.stringify(window.historyTest.meetings()),
  );
  await chooseCommitments(page, PRICING, PERMIT);
  // Questions as well, so both kinds of row are covered, with one of each
  // kind ticked.
  await chooseQuestions(page, 2, SIGNAGE, KEYS);
  await call(page);
  await checklist(page).getByRole('checkbox', { name: PRICING }).check();
  await checklist(page).getByRole('checkbox', { name: KEYS }).check();
  await expect(checklist(page)).toContainText('2/4 covered');
  await stop(page);
  await expect(unticked(page).getByRole('listitem')).toHaveText([
    new RegExp(SIGNAGE.replace('?', '\\?')),
    new RegExp(PERMIT),
  ]);
  // A ticked question is dropped as a ticked commitment is.
  await expect(page.locator('.companion')).not.toContainText(KEYS);
  await expect(page.locator('.companion')).not.toContainText(PRICING);

  // The page holds the rows; carry one, so that path is searched too.
  await unticked(page)
    .getByRole('button', { name: `Carry to next call: ${PERMIT}` })
    .click();
  await expect(checklist(page)).toContainText(PERMIT);
  // An export of the ended session, and one of its saved meeting.
  await page
    .getByRole('button', { name: /^Export/ })
    .first()
    .click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await expect(page.getByRole('dialog')).not.toContainText(PERMIT);
  await expect(page.getByRole('dialog')).not.toContainText(SIGNAGE);
  await page.keyboard.press('Escape');

  const words = [PRICING, PERMIT, SIGNAGE, KEYS];
  const found = (text: string) => words.filter((word) => text.includes(word));
  const sent = await page.evaluate(() => window.sentToNative);
  expect(sent.length).toBeGreaterThan(20);
  expect(sent.some((entry) => entry.includes('"stop_capture"'))).toBe(true);
  expect(found(sent.join('\n'))).toEqual([]);
  expect(found(requests.join('\n'))).toEqual([]);
  expect(
    found(
      await page.evaluate(() =>
        JSON.stringify([{ ...localStorage }, { ...sessionStorage }]),
      ),
    ),
  ).toEqual([]);
  // The saved call holds none of them, and the meetings they came from are
  // as they were, apart from the series link made above.
  const after = await page.evaluate(() => window.historyTest.meetings());
  expect(after).toHaveLength(MEETINGS.length + 1);
  expect(found(JSON.stringify(after[0]))).toEqual([]);
  expect(JSON.stringify(after.slice(1))).toBe(before);
  expect(
    found((await page.evaluate(() => window.liveTest.exports())).join('\n')),
  ).toEqual([]);
});

test('Carry to next call puts the row on the checklist for the next session', async ({
  page,
}) => {
  await proofSession(page);
  const carry = unticked(page).getByRole('button', {
    name: `Carry to next call: ${PERMIT}`,
  });
  await carry.focus();
  await page.keyboard.press('Enter');

  // The same list "Bring to next call" fills, with its own words. Focus
  // follows the row there.
  await expect(unticked(page)).toHaveCount(0);
  await expect(
    checklist(page).getByRole('heading', { name: 'Loose ends' }),
  ).toBeFocused();
  await expect(checklist(page)).toContainText(
    'Private · your next live session',
  );
  await expect(
    checklist(page).getByRole('checkbox', { name: PERMIT }),
  ).not.toBeChecked();
  await expect(checklist(page)).toContainText('0/1 covered');
  await expect(page.locator('.companion')).not.toContainText(
    /quit|restart|saved for/i,
  );
  if (process.env.WRAP_UP_SHOTS)
    await page.screenshot({
      path: `${process.env.WRAP_UP_SHOTS}/wrap-up-carried-1320-${test.info().project.name}.png`,
      fullPage: true,
    });

  // It is there when the next session starts, and that session's own.
  await startLive(page);
  await expect(checklist(page)).toContainText('Private · this live session');
  await expect(
    checklist(page).getByRole('checkbox', { name: PERMIT }),
  ).not.toBeChecked();
  await expect(unticked(page)).toHaveCount(0);
  await expect(marks(page)).toHaveCount(0);
});

test('a new session started from the page takes no row with it', async ({
  page,
}) => {
  await proofSession(page);
  await expect(unticked(page)).toContainText(PERMIT);
  await startLive(page);
  await expect(
    page.getByRole('heading', { name: 'Live session in progress' }),
  ).toBeVisible();
  await expect(unticked(page)).toHaveCount(0);
  await expect(marks(page)).toHaveCount(0);
  await expect(checklist(page)).toHaveCount(0);
  await expect(page.locator('.companion')).not.toContainText(PERMIT);
});

test('a row whose meeting is deleted from another window leaves, without its words', async ({
  page,
}) => {
  await proofSession(page);
  await expect(unticked(page)).toContainText(PERMIT);
  await page.evaluate(
    (title) =>
      window.historyTest.deleteExternal(
        window.historyTest.meetings().find((m) => m.title === title)!.id,
      ),
    MEETINGS[0].title,
  );

  await expect(unticked(page).getByRole('listitem')).toHaveCount(0);
  await expect(unticked(page).getByRole('status')).toHaveText(
    'A commitment left this list. It or its meeting was deleted.',
  );
  await expect(page.locator('.companion')).not.toContainText(PERMIT);
  // The ended call's own marks are untouched.
  await expect(marks(page).getByRole('listitem')).toHaveCount(2);
  if (process.env.WRAP_UP_SHOTS)
    await page.screenshot({
      path: `${process.env.WRAP_UP_SHOTS}/wrap-up-source-deleted-1320-${test.info().project.name}.png`,
      fullPage: true,
    });
});

for (const width of [390, 1320]) {
  test(`with no marks, nothing unticked and no topics the page adds nothing, at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await open(page);
    await startLive(page);
    await page.evaluate(
      (transcript) => window.liveTest.publish({ transcript }),
      LINES,
    );
    await stop(page);

    await expect(page.locator('.wrap-up')).toHaveCount(0);
    await expect(marks(page)).toHaveCount(0);
    await expect(unticked(page)).toHaveCount(0);
    if (process.env.WRAP_UP_SHOTS)
      await page.screenshot({
        path: `${process.env.WRAP_UP_SHOTS}/wrap-up-nothing-${width}-${test.info().project.name}.png`,
        fullPage: true,
      });
  });

  test(`a call that was not saved shows the row not ticked and the topics, and no marks, at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    await open(page);
    await page.evaluate(() => window.historyTest.setAfterSessionKeep('off'));
    await chooseCommitments(page, PRICING, PERMIT);
    await call(page);
    await checklist(page).getByRole('checkbox', { name: PRICING }).check();
    await stop(page);

    await expect(page.locator('.session-badge')).toHaveText('In memory');
    await expect(marks(page)).toHaveCount(0);
    await expect(unticked(page).getByRole('listitem')).toHaveCount(1);
    await expect(unticked(page)).toContainText(PERMIT);
    await expect(liveList(page)).toContainText('Crate deposit');
    if (process.env.WRAP_UP_SHOTS)
      await page.screenshot({
        path: `${process.env.WRAP_UP_SHOTS}/wrap-up-not-saved-${width}-${test.info().project.name}.png`,
        fullPage: true,
      });
  });
}

test('a mark removed in the saved meeting is gone from the page, and a saved meeting that cannot be read shows none', async ({
  page,
}) => {
  await proofSession(page);
  await marks(page).getByRole('button', { name: MARKED[0].text }).click();
  await page
    .getByRole('button', { name: 'Remove mark at 1:01', exact: true })
    .click();
  await notebook(page).click();
  await expect(marks(page).getByRole('listitem')).toHaveText([
    `4:04 ${MARKED[1].text}`,
  ]);

  await page.evaluate((title) => {
    window.historyTest.failNext('That meeting could not be read.');
    return window.historyTest.deleteExternal(
      window.historyTest.meetings().find((m) => m.title === title)!.id,
    );
  }, MEETINGS[1].title);
  await expect(marks(page)).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Open in Meetings', exact: true }),
  ).toBeVisible();
});

test('Stop asks as before and the page neither ends nor starts anything', async ({
  page,
}) => {
  await open(page);
  await chooseCommitments(page, PRICING, PERMIT);
  await call(page);
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .click();
  await expect(page.getByText('End this meeting?')).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Keep the meeting going' }),
  ).toBeFocused();
  // Nothing new shows while the call runs.
  await expect(page.locator('.wrap-up')).toHaveCount(0);
  await page.getByRole('button', { name: 'End and save' }).click();
  await expect(unticked(page).getByRole('listitem')).toHaveCount(2);

  const count = () =>
    page.evaluate(
      () =>
        window.sentToNative.filter((entry) =>
          /^\["(start_live_session|stop_live_session|stop_capture|resume_live_session|return_to_notebook_home|mark_transcript_line|set_kept_line_mark)"/.test(
            entry,
          ),
        ).length,
    );
  const sentBefore = await count();
  // The Stop above is among them, so the count can tell a new one.
  expect(sentBefore).toBeGreaterThan(0);
  await unticked(page)
    .getByRole('button', { name: `Carry to next call: ${PRICING}` })
    .press('Enter');
  // With a row left, focus stays in the list, on that row's action.
  await expect(
    unticked(page).getByRole('button', {
      name: `Carry to next call: ${PERMIT}`,
    }),
  ).toBeFocused();
  await page.waitForTimeout(SETTLED_MS);
  await page.keyboard.press('Enter');
  await expect(checklist(page)).toContainText('0/2 covered');
  await expect(
    checklist(page).getByRole('heading', { name: 'Loose ends' }),
  ).toBeFocused();
  expect(await count()).toBe(sentBefore);
  await expect(
    page.getByRole('heading', { name: 'Live session ended' }),
  ).toBeVisible();
});

/** Both commitments on the checklist, neither ticked, in a stopped call. */
async function twoRows(page: Page) {
  await open(page);
  await chooseCommitments(page, PRICING, PERMIT);
  await call(page);
  await stop(page);
  await expect(unticked(page).getByRole('listitem')).toHaveCount(2);
}
const carry = (page: Page, text: string) =>
  unticked(page).getByRole('button', { name: `Carry to next call: ${text}` });

test('a double click carries one row, and a click a moment later carries the next', async ({
  page,
}) => {
  await twoRows(page);
  // The next row moves under the pointer as the first one goes.
  await carry(page, PRICING).dblclick();
  await expect(checklist(page)).toContainText('0/1 covered');
  await expect(unticked(page).getByRole('listitem')).toHaveCount(1);
  await expect(unticked(page)).toContainText(PERMIT);

  await page.waitForTimeout(SETTLED_MS);
  await carry(page, PERMIT).click();
  await expect(checklist(page)).toContainText('0/2 covered');
  await expect(unticked(page)).toHaveCount(0);
});

for (const key of ['Enter', 'Space']) {
  test(`${key} pressed twice in a row carries one row, and once more a moment later carries the next`, async ({
    page,
  }) => {
    await twoRows(page);
    await carry(page, PRICING).focus();
    await page.keyboard.press(key);
    // Focus is on the next row's action by now, and takes the second press.
    await expect(carry(page, PERMIT)).toBeFocused();
    await page.keyboard.press(key);
    await expect(checklist(page)).toContainText('0/1 covered');
    await expect(unticked(page).getByRole('listitem')).toHaveCount(1);

    await page.waitForTimeout(SETTLED_MS);
    await expect(carry(page, PERMIT)).toBeFocused();
    await page.keyboard.press(key);
    await expect(checklist(page)).toContainText('0/2 covered');
  });
}

test('Enter held down carries one row', async ({ page }) => {
  await twoRows(page);
  await carry(page, PRICING).focus();
  await page.keyboard.down('Enter');
  await expect(carry(page, PERMIT)).toBeFocused();
  // Long enough that only the repeat itself can be what is ignored.
  await page.waitForTimeout(SETTLED_MS);
  // A second down without an up is the key repeating.
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await expect(checklist(page)).toContainText('0/1 covered');
  await expect(unticked(page).getByRole('listitem')).toHaveCount(1);
  await expect(carry(page, PERMIT)).toBeFocused();
});

test('rows stay hidden until they have been read again, so one closed during the call never shows', async ({
  page,
}) => {
  await open(page);
  await chooseCommitments(page, PRICING, PERMIT);
  await call(page);
  await page.evaluate(() => window.holdCommitments());
  await stop(page);

  // The heading is there and the rows keep their room, unseen.
  await expect(
    unticked(page).getByRole('heading', { name: 'Not ticked' }),
  ).toBeVisible();
  await expect(unticked(page).locator('li')).toHaveCount(2);
  for (const row of await unticked(page).locator('li').all())
    await expect(row).toBeHidden();
  await expect(unticked(page).getByRole('button')).toHaveCount(0);
  await expect(unticked(page).getByText(PERMIT)).toBeHidden();

  // Closed from another window while the read waits.
  await page.evaluate(async (text) => {
    const meeting = window.historyTest
      .meetings()
      .find((m) => m.commitments?.some((c) => c.quotedText === text))!;
    const { actionId, notesRevision } = meeting.commitments!.find(
      (c) => c.quotedText === text,
    )!;
    await (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (command: string, args: unknown) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__.invoke('update_meeting_commitment', {
      input: {
        id: { meetingId: meeting.id, actionId, notesRevision },
        meetingRevision: meeting.revision,
        status: 'closed',
      },
    });
    window.answerCommitments();
  }, PERMIT);

  await expect(unticked(page).getByRole('listitem')).toHaveText([
    new RegExp(PRICING),
  ]);
  await expect(unticked(page).getByRole('listitem')).toBeVisible();
  await expect(unticked(page).getByRole('status')).toHaveText(
    'A commitment left this list. It was closed.',
  );
  await expect(page.locator('.companion')).not.toContainText(PERMIT);
});

test('rows that cannot be read again leave with the reason, and are neither shown nor left hidden', async ({
  page,
}) => {
  await open(page);
  await chooseCommitments(page, PRICING, PERMIT);
  await call(page);
  await page.evaluate(() => window.holdCommitments());
  await stop(page);
  await expect(unticked(page).locator('li')).toHaveCount(2);
  await expect(unticked(page).getByText(PERMIT)).toBeHidden();

  await page.evaluate(() => window.answerCommitments(true));

  await expect(unticked(page).locator('li')).toHaveCount(0);
  await expect(unticked(page).getByRole('status')).toHaveText(
    'Commitments couldn’t be checked, so they left this list. Choose them again in Meetings.',
  );
  await expect(page.locator('.companion')).not.toContainText(PERMIT);
  await expect(page.locator('.companion')).not.toContainText(PRICING);
});

test('a carried question is read again and shown on the checklist', async ({
  page,
}) => {
  await open(page);
  await chooseQuestions(page, 0, SIGNAGE);
  await call(page);
  // The checklist's own read at Stop is still waiting when the save is
  // announced, which ends it unanswered: nothing has vouched for this place.
  await page.evaluate(() => window.historyTest.holdNextCall());
  await stop(page);
  await expect
    .poll(() => page.evaluate(() => window.historyTest.nextCallHeld()))
    .toBe(true);
  await page.evaluate(() => window.historyTest.releaseNextCall());
  await carry(page, SIGNAGE).click();

  // Not left at "Checking…" with its row hidden.
  await expect(checklist(page)).toContainText('0/1 covered');
  await expect(
    checklist(page).getByRole('checkbox', { name: new RegExp('pier signage') }),
  ).toBeVisible();
  await expect(unticked(page)).toHaveCount(0);
});

test('a held arrow key still scrolls from Carry to next call', async ({
  page,
}) => {
  await twoRows(page);
  await heldArrowIsLeftAlone(page, [carry(page, PRICING)]);
});
