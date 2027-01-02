import { readFileSync } from 'node:fs';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Locator, type Page } from '@playwright/test';
import * as qa from '../src/lib/meetingQa';
import type { Segment } from '../src/lib/types';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-qa';
import type {} from './fixtures/native-meeting-history';

// Everything here is fictional, and no question reaches a provider.
const at = (minutes: number, seconds: number) => (minutes * 60 + seconds) * 1e3;
const orchard: Segment[] = [
  ['o1', at(2, 31), 'Ada Park', 'The printing budget is 300 pounds.'],
  ['o2', at(2, 41), 'Ben Ortiz', 'Now the orchard budget.'],
  ['o3', at(2, 46), 'Ben Ortiz', 'Shall we settle on 450 pounds?'],
  ['o4', at(2, 52), 'Cleo Marsh', 'Yes, 450 pounds it is.'],
  ['o5', at(3, 4), 'Ada Park', 'The venue costs 900 pounds.'],
].map(([id, atMs, speaker, text]) => ({ id, atMs, speaker, text }) as Segment);
const echo = {
  id: 'e1',
  atMs: at(2, 47),
  speaker: 'You',
  text: 'Shall we settle on 450 pounds?',
};
const QUESTION = 'What amount did we settle on?';

const publish = (page: Page, value: Record<string, unknown>) =>
  page.evaluate((value) => window.liveTest.publish(value), value);
async function live(
  page: Page,
  transcript: Segment[] = orchard,
  echoes: object[] = [],
) {
  await standIn(page);
  await publish(page, {
    live: true,
    status: 'running',
    transcript,
    sources: {
      microphone: true,
      application: 'Fictional Call',
      echoDropped: echoes.length,
      echoes,
    },
  });
  await page.getByRole('tab', { name: /Transcript/ }).click();
}
const TITLE = 'Fictional orchard meeting';
async function saved(page: Page, extra = 0) {
  await page.addInitScript(
    ({ title, lines, echo, extra }) => {
      const win = window as unknown as Record<string, unknown>;
      win.standInAutoPriorContext = false;
      win.standInMeetings = [
        {
          title,
          startedAtMs: Date.UTC(2026, 4, 15, 14),
          durationMs: 900_000,
          sources: 'both',
          notes: '',
          speakerNames: { 0: 'Ada Park', 1: 'Ben Ortiz', 2: 'Cleo Marsh' },
          transcript: [
            ...Array.from({ length: extra }, (_, i) => ({
              atMs: i * 1000,
              label: 'them',
              speakerId: i % 2,
              text: `Fictional remark ${i} about the seed trays.`,
            })),
            ...[
              ...lines.map(({ atMs, text, speaker }) => ({
                atMs,
                text,
                label: 'them',
                speakerId: ['Ada Park', 'Ben Ortiz', 'Cleo Marsh'].indexOf(
                  speaker,
                ),
              })),
              { atMs: echo.atMs, text: echo.text, label: 'you', echo: true },
            ].sort((a, b) => a.atMs - b.atMs),
            ...Array.from({ length: extra }, (_, i) => ({
              atMs: 200_000 + i * 1000,
              label: 'them',
              speakerId: i % 2,
              text: `Fictional closing remark ${i} about the fence.`,
            })),
          ],
          cues: [],
        },
      ];
    },
    { title: TITLE, lines: orchard, echo, extra },
  );
  await standIn(page);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.locator('.history-item', { hasText: TITLE }).click();
}

const panel = (page: Page) =>
  page.getByRole('region', { name: 'Ask about selected lines' });
const button = (page: Page, name: string | RegExp) =>
  panel(page).getByRole('button', { name, exact: typeof name === 'string' });
const start = (page: Page) =>
  page.getByRole('button', { name: 'Select lines', exact: true });
const list = (page: Page) => panel(page).getByRole('listbox');
const row = (page: Page, text: string) =>
  list(page).getByRole('option').filter({ hasText: text });
const chosen = (page: Page) =>
  list(page).locator('[role="option"][aria-selected="true"]');
const question = (page: Page) =>
  panel(page).getByRole('textbox', { name: 'Your question about these lines' });
const box = (page: Page) =>
  panel(page).getByRole('list', { name: 'Lines that will be sent' });
/** A new revision with the same lines. */
async function rename(page: Page) {
  const button = page.getByRole('button', { name: /^Rename/ }).first();
  await button.click();
  await page
    .getByRole('textbox', { name: /title|name/i })
    .first()
    .fill('Renamed');
  await page.keyboard.press('Enter');
  await expect(page.getByText('Renamed to “Renamed”.')).toBeVisible();
  // The rename ends by putting the keyboard back on Rename, one frame after
  // its message. Typing elsewhere before that loses the keys to the button.
  await expect(button).toBeFocused();
}
const send = (page: Page) => button(page, 'Send');
const status = (page: Page) => panel(page).getByRole('status');
const sent = (page: Page) => page.evaluate(() => window.selectedTest.sent);
const calls = (page: Page, command: string) =>
  page.evaluate(
    (command) => window.qaTest.calls.filter((call) => call.command === command),
    command,
  );
/** Past the moment in which a second press is taken for a double click. */
const settled = (page: Page) => page.waitForTimeout(550);

async function choose(page: Page) {
  await start(page).click();
  await settled(page);
  await row(page, 'Now the orchard budget.').click();
  await row(page, 'Yes, 450 pounds it is.').click();
}
async function review(page: Page) {
  await choose(page);
  await button(page, 'Review 3 lines').click();
  await expect(question(page)).toBeFocused();
}
async function ask(page: Page) {
  await question(page).fill(QUESTION);
  await settled(page);
  await send(page).click();
}

for (const [where, open, ids] of [
  ['a live call', live, ['o2', 'o3', 'o4']],
  ['a saved meeting', saved, ['saved-line-1', 'saved-line-2', 'saved-line-4']],
] as const) {
  test(`in ${where}, only the chosen lines and the question are sent`, async ({
    page,
  }) => {
    await open(page);
    await page.evaluate((cited) => {
      window.selectedTest.answer({
        answer: 'You settled on 450 pounds for the orchard.',
        insufficient: false,
        citations: [cited],
      });
      window.selectedTest.hold();
    }, ids[2]);
    await choose(page);
    await expect(chosen(page)).toHaveCount(3);
    await expect(status(page)).toContainText('2:41–2:52.');
    await button(page, 'Review 3 lines').click();
    await expect(
      panel(page).getByRole('heading', {
        name: 'Ask about 3 lines, 2:41–2:52',
      }),
    ).toBeVisible();
    await expect(box(page).getByRole('listitem')).toHaveText([
      /2:41.*Ben Ortiz.*Now the orchard budget\./,
      /2:46.*Shall we settle on 450 pounds\?/,
      /2:52.*Cleo Marsh.*Yes, 450 pounds it is\./,
    ]);
    await expect(panel(page)).toContainText(
      'Sends only these 3 lines, with their times, and your question to Anthropic · fictional-model. No speaker names. At most $0.02 (estimate). Uses one of Ask’s 20 sends.',
    );
    expect(await sent(page)).toEqual([]);

    await ask(page);
    await expect(button(page, 'Answering…')).toBeDisabled();
    await page.evaluate(() => window.selectedTest.release());
    await expect(panel(page)).toContainText(
      'You settled on 450 pounds for the orchard.',
    );
    const [request] = await calls(page, 'ask_selected_lines');
    expect(Object.keys(request.args as object).sort()).toEqual([
      'question',
      'source',
      'ticket',
    ]);
    expect(await sent(page)).toEqual([
      {
        question: QUESTION,
        lines: orchard
          .slice(1, 4)
          .map(({ atMs, text }, i) => ({ id: ids[i], atMs, text })),
      },
    ]);

    // The source button marks the line above.
    await button(page, 'Line 2:52').click();
    await expect(box(page).locator('.is-marked')).toContainText(
      'Yes, 450 pounds it is.',
    );

    // Another question uses a new ticket for the same lines.
    await page.evaluate(() =>
      window.selectedTest.answer({
        answer: 'The selected lines don’t say.',
        insufficient: true,
        citations: [],
      }),
    );
    await question(page).fill('Who pays for it?');
    await settled(page);
    await send(page).click();
    await expect(panel(page)).toContainText('The selected lines don’t say.');
    await expect(panel(page)).toContainText('not in the selected lines');
    expect(await sent(page)).toHaveLength(2);
    // Neither is an ordinary question, and nothing else was told of either.
    expect(await calls(page, 'ask_question')).toEqual([]);
    const others = await page.evaluate(() =>
      JSON.stringify([
        window.historyTest.calls,
        window.qaTest.calls.filter((c) => c.command !== 'ask_selected_lines'),
        { ...localStorage },
        { ...sessionStorage },
      ]),
    );
    expect(others).not.toContain(QUESTION);
    expect(others).not.toContain('settled on 450 pounds for');
  });
}

test('the panel shows the words Rust returned, not the page’s copy', async ({
  page,
}) => {
  await live(page);
  await page.evaluate(() =>
    window.selectedTest.returnText({ o3: 'Words only Rust has.' }),
  );
  await review(page);
  await expect(box(page)).toContainText('Words only Rust has.');
  await expect(box(page)).not.toContainText('Shall we settle');
});

test('lines that come back different after a Send are never swapped in', async ({
  page,
}) => {
  await live(page);
  await review(page);
  await page.evaluate(() =>
    window.selectedTest.returnText({ o3: 'Shall we settle on 900 pounds?' }),
  );
  await ask(page);
  await expect(panel(page).getByRole('alert')).toContainText(
    'The lines you selected have changed. Nothing more was sent. Select the lines again.',
  );
  await expect(panel(page)).not.toContainText('900 pounds');
  await expect
    .poll(() => page.evaluate(() => window.selectedTest.waitingTicket()))
    .toBeUndefined();
  await question(page).fill('And when?');
  await expect(send(page)).toBeDisabled();
  expect(await sent(page)).toHaveLength(1);
});

test('echoes, kept echoes and unfinished lines are left out, and it says so', async ({
  page,
}) => {
  await live(
    page,
    [
      ...orchard.slice(0, 3),
      {
        id: 'p1',
        atMs: at(2, 50),
        speaker: 'You',
        text: 'I think so',
        partial: true,
      },
      ...orchard.slice(3),
    ],
    [echo, { ...echo, id: 'k1', atMs: at(2, 48), text: 'Mine.', kept: true }],
  );
  await choose(page);
  await expect(status(page)).toHaveText(
    '2:41–2:52. Left out: 1 likely echo, 1 line kept with It was me, 1 line still being heard. Nothing is sent yet.',
  );
  // As in the transcript: hidden until the person shows likely echoes.
  await expect(list(page)).not.toContainText('likely echo');
  await row(page, 'Mine.').click({ force: true });
  await expect(status(page)).toHaveText(
    'A line kept with It was me can be asked about once the meeting is saved.',
  );
  await expect(chosen(page)).toHaveCount(3);
  await row(page, 'I think so').click({ force: true });
  await expect(status(page)).toContainText('still being heard');
  await button(page, 'Review 3 lines').click();
  await expect(question(page)).toBeFocused();
  const [asked] = await calls(page, 'selected_lines_scope');
  expect((asked.args as { lines: string[] }).lines).toEqual(['o2', 'o3', 'o4']);
});

test('a late line inside the selection is never joined or skipped', async ({
  page,
}) => {
  const late = {
    id: 'late',
    atMs: at(2, 45),
    speaker: 'You',
    text: 'Four fifty?',
  };
  const withLate = [...orchard.slice(0, 2), late, ...orchard.slice(2)];
  await live(page);
  await choose(page);
  await publish(page, { transcript: withLate });
  await expect(status(page)).toHaveText(
    'The transcript changed inside your selection. Choose the lines again.',
  );
  await expect(button(page, 'Review')).toBeDisabled();
  await expect(chosen(page)).toHaveCount(0);

  await publish(page, { transcript: orchard });
  await button(page, 'Review 3 lines').click();
  await question(page).fill(QUESTION);
  await publish(page, { transcript: withLate });
  await settled(page);
  await send(page).click();
  const alert = panel(page).getByRole('alert');
  await expect(alert).toContainText('Nothing was sent.');
  await expect(alert).toBeFocused();
  await expect(question(page)).toHaveValue(QUESTION);
  await expect(panel(page)).toContainText('Your question is kept.');
  await expect(send(page)).toBeDisabled();
  expect(await sent(page)).toEqual([]);

  await button(page, 'Select lines again').click();
  await expect(list(page)).toBeFocused();
  await expect(chosen(page)).toHaveCount(0);
  await settled(page);
  await row(page, 'Four fifty?').click();
  await button(page, 'Review 1 line').click();
  await expect(question(page)).toHaveValue(QUESTION);
  await expect(box(page).getByRole('listitem')).toHaveCount(1);
  expect(await sent(page)).toEqual([]);
});

/** Two presses in one place, 180 ms apart, whatever is there by then. */
async function doubleClick(page: Page, target: Locator) {
  await target.scrollIntoViewIfNeeded();
  const bounds = (await target.boundingBox())!;
  const [x, y] = [bounds.x + bounds.width / 2, bounds.y + bounds.height / 2];
  await page.mouse.click(x, y);
  await page.waitForTimeout(180);
  // What a browser reports for a second click: two single clicks can be
  // handled more than half a second apart on a slow machine.
  await page.mouse.down({ clickCount: 2 });
  await page.mouse.up({ clickCount: 2 });
  // Long enough for a wrong second press to show.
  await page.waitForTimeout(250);
}

for (const [width, height] of [
  [1200, 880],
  [420, 780],
]) {
  test(`a double click does one thing at ${width} px`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    // Enough lines that a row is under every button.
    const lines = Array.from({ length: 60 }, (_, i) => ({
      id: `n${i}`,
      atMs: i * 1000,
      speaker: 'Ada Park',
      text: `Fictional remark ${i}.`,
    }));
    await live(page, lines);
    await doubleClick(page, start(page));
    await expect(chosen(page)).toHaveCount(0);
    await expect(status(page)).toContainText('Choose the first line');

    await settled(page);
    await row(page, 'remark 40.').click();
    await doubleClick(page, button(page, 'Review 1 line'));
    await expect(question(page)).toHaveValue('');
    await question(page).fill(QUESTION);
    await doubleClick(page, button(page, 'Change lines'));
    await expect(chosen(page)).toHaveCount(1);
    await expect(row(page, 'remark 40.')).toHaveAttribute(
      'aria-selected',
      'true',
    );
    // The question is kept, so Send is ready as soon as the panel is back.
    await settled(page);
    await doubleClick(page, button(page, 'Review 1 line'));
    await expect(question(page)).toHaveValue(QUESTION);
    expect(await sent(page)).toEqual([]);

    await settled(page);
    await doubleClick(page, send(page));
    await expect(panel(page)).toContainText('450 pounds for the orchard');
    expect(await sent(page)).toHaveLength(1);

    // A failure that comes back at once does not turn it into a second send.
    await question(page).fill('And when?');
    await settled(page);
    await page.evaluate(() =>
      window.selectedTest.fail(
        'The provider could not answer. Try again later.',
      ),
    );
    await doubleClick(page, send(page));
    await expect(panel(page).getByRole('alert')).toHaveText(
      'The provider could not answer. Try again later. The question may already have been sent and billed.',
    );
    expect(await sent(page)).toHaveLength(2);
    await expect(question(page)).toHaveValue('And when?');

    await settled(page);
    await doubleClick(page, button(page, 'Back to transcript'));
    await expect(panel(page)).toHaveCount(0);
    await expect(page.locator('#transcript-line-n40')).toBeFocused();
    await expect(
      page.locator('.transcript-mark[aria-pressed="true"]'),
    ).toHaveCount(0);
  });
}

test('the end of a double click on Review never sends a kept question', async ({
  page,
}) => {
  await live(page);
  await review(page);
  await question(page).fill(QUESTION);
  await button(page, 'Change lines').click();
  await settled(page);
  // Put Send exactly where Review was pressed.
  await page.addStyleTag({
    content:
      '.selected-lines .primary-button { position: fixed !important; left: 300px; top: 300px; z-index: 9; }',
  });
  await doubleClick(page, button(page, 'Review 3 lines'));
  await expect(send(page)).toBeEnabled();
  expect(await sent(page)).toEqual([]);
  // A slow review still doesn't let that press through.
  await button(page, 'Change lines').click();
  await settled(page);
  await page.evaluate(() => window.selectedTest.holdScope());
  const pressed = (await button(page, 'Review 3 lines').boundingBox())!;
  await button(page, 'Review 3 lines').click();
  await page.waitForTimeout(700);
  await page.evaluate(() => window.selectedTest.releaseScope());
  await expect(send(page)).toBeVisible();
  await page.mouse.click(
    pressed.x + pressed.width / 2,
    pressed.y + pressed.height / 2,
  );
  await page.waitForTimeout(100);
  expect(await sent(page)).toEqual([]);
});

test('repeated keys send once, and a held key never sends', async ({
  page,
}) => {
  await live(page);
  await review(page);
  await question(page).fill(QUESTION);
  await page.evaluate(() => window.selectedTest.delay(50));
  await question(page).press('Control+Enter');
  await question(page).press('Control+Enter');
  await question(page).press('Control+Enter');
  await expect(panel(page)).toContainText('450 pounds for the orchard');
  expect(await sent(page)).toHaveLength(1);
  await question(page).fill('Again?');
  await expect(send(page)).toBeEnabled();
  await question(page).dispatchEvent('keydown', {
    key: 'Enter',
    ctrlKey: true,
    repeat: true,
  });
  await question(page).dispatchEvent('keydown', {
    key: 'Enter',
    ctrlKey: true,
    isComposing: true,
  });
  await page.waitForTimeout(100);
  expect(await sent(page)).toHaveLength(1);
});

test('a held Space or Enter in the list, or Enter on Send, does nothing more', async ({
  page,
}) => {
  await live(page);
  await start(page).click();
  await list(page).press('Home');
  // The first press chooses one line. Held, it would end the selection there.
  await page.keyboard.down('Space');
  await page.keyboard.down('Space');
  await page.keyboard.down('Space');
  await page.keyboard.up('Space');
  await expect(status(page)).toContainText('Choose the last line');
  // Enter held since before the list was in focus.
  await panel(page).focus();
  await page.keyboard.down('Enter');
  await list(page).focus();
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  expect(await calls(page, 'selected_lines_scope')).toEqual([]);

  await list(page).press('Enter');
  await question(page).fill(QUESTION);
  await settled(page);
  await page.keyboard.down('Enter');
  await send(page).focus();
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await page.waitForTimeout(100);
  expect(await sent(page)).toEqual([]);
});

test('answers about other lines are cleared when different lines are reviewed', async ({
  page,
}) => {
  await live(page);
  await review(page);
  await ask(page);
  await expect(panel(page)).toContainText('450 pounds for the orchard');
  await button(page, 'Change lines').click();
  await settled(page);
  await row(page, 'The venue costs 900 pounds.').click();
  await button(page, 'Review 1 line').click();
  await expect(question(page)).toBeFocused();
  await expect(panel(page)).not.toContainText('450 pounds for the orchard');
});

test('following a citation from ordinary Ask closes the panel', async ({
  page,
}) => {
  await saved(page);
  const whole = page.locator('.meeting-ask:not(.selected-lines)');
  await page.evaluate(() =>
    window.qaTest.answer({
      answer: 'The venue costs 900 pounds.',
      insufficient: false,
      citations: ['saved-line-5'],
    }),
  );
  await whole.getByRole('textbox').fill('What does the venue cost?');
  await whole.getByRole('button', { name: 'Send', exact: true }).click();
  await review(page);
  await whole.getByRole('button', { name: 'Transcript 3:04' }).click();
  await expect(panel(page)).toHaveCount(0);
  await expect(page.locator('[id$="-saved-line-5"]')).toBeFocused();
});

test('following a citation from the follow-up closes the panel', async ({
  page,
}) => {
  await standIn(page, '/?actions=several');
  await publish(page, {
    live: true,
    status: 'ended',
    meetingNotes: 'none',
    transcript: [
      ['t1-0-0', 5000, 'The fictional greenhouse keys are in the blue tin.'],
      ['t1-0-1', 10000, 'Kai will order seeds by Friday.'],
      ['t1-0-2', 15000, 'We should water the herbs.'],
    ].map(([id, atMs, text]) => ({ id, atMs, speaker: 'Speaker', text })),
  });
  await page.getByRole('button', { name: 'Generate notes' }).click();
  await page.locator('.action-follow-up > summary').click();
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await start(page).click();
  await expect(list(page)).toBeFocused();
  await page.getByRole('button', { name: 'transcript 00:10' }).click();
  await expect(panel(page)).toHaveCount(0);
  await expect(page.locator('#transcript-line-t1-0-1')).toBeFocused();
});

test('an expired review is checked again but never sent by itself', async ({
  page,
}) => {
  await live(page);
  await review(page);
  await page.evaluate(() => window.selectedTest.expire());
  await ask(page);
  await expect(panel(page).getByRole('alert')).toContainText(
    'Nothing was sent.',
  );
  await expect(send(page)).toBeEnabled();
  expect(await sent(page)).toEqual([]);
  await settled(page);
  await send(page).click();
  await expect(panel(page)).toContainText('450 pounds for the orchard');
  expect(await sent(page)).toHaveLength(1);
});

test('a review that arrives after closing is given up', async ({ page }) => {
  await live(page);
  await choose(page);
  await page.evaluate(() => window.selectedTest.holdScope());
  await button(page, 'Review 3 lines').click();
  await expect(button(page, 'Checking…')).toBeDisabled();
  // Chromium takes focus off a disabled button a frame or two later, so the
  // key is pressed when a person could press it, not in the same instant.
  await page.evaluate(
    () =>
      new Promise((done) =>
        requestAnimationFrame(() => requestAnimationFrame(done)),
      ),
  );
  await page.waitForTimeout(100);
  expect(
    await page.evaluate(
      () =>
        !!document.activeElement?.closest('.selected-lines') &&
        !(document.activeElement as HTMLButtonElement).disabled,
    ),
  ).toBe(true);
  await page.keyboard.press('Escape');
  await expect(panel(page)).toHaveCount(0);
  await expect(start(page)).toBeFocused();
  expect(
    await page.evaluate(() => window.selectedTest.waitingTicket()),
  ).toBeTruthy();
  await page.evaluate(() => window.selectedTest.releaseScope());
  await expect
    .poll(() => page.evaluate(() => window.selectedTest.waitingTicket()))
    .toBeUndefined();
  await expect(panel(page)).toHaveCount(0);
});

for (const [how, leave] of [
  ['closing the panel', (page: Page) => page.keyboard.press('Escape')],
  [
    'another tab',
    (page: Page) => page.getByRole('tab', { name: 'Notes' }).click(),
  ],
  [
    'another page',
    (page: Page) =>
      page.getByRole('button', { name: 'Meetings', exact: true }).click(),
  ],
] as const) {
  test(`${how} while waiting cancels the question and keeps nothing`, async ({
    page,
  }) => {
    await live(page);
    await review(page);
    await page.evaluate(() => window.selectedTest.hold());
    await ask(page);
    await expect(button(page, 'Cancel answer')).toBeVisible();
    await leave(page);
    await expect(panel(page)).toHaveCount(0);
    const cancelled = await calls(page, 'cancel_question');
    expect(cancelled.map((c) => (c.args as { ticket: string }).ticket)).toEqual(
      expect.arrayContaining([expect.stringMatching(/^selected-/)]),
    );
    if (how === 'another page')
      await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    if (how !== 'closing the panel')
      await page.getByRole('tab', { name: /Transcript/ }).click();
    await expect(start(page)).toBeVisible();
    await start(page).click();
    await expect(chosen(page)).toHaveCount(0);
    expect(await sent(page)).toHaveLength(1);
  });
}

test('the end of the call stops the wait, keeps the question and warns', async ({
  page,
}) => {
  await live(page);
  await review(page);
  await page.evaluate(() => {
    window.selectedTest.hold();
    window.selectedTest.linger();
  });
  await ask(page);
  await button(page, 'Cancel answer').focus();
  await publish(page, { status: 'ended' });
  await expect(status(page)).toContainText(
    'Meeting ended. Stopped waiting. A question already sent may still be billed.',
  );
  const [request] = await calls(page, 'ask_selected_lines');
  const { ticket } = request.args as { ticket: string };
  expect(
    (await calls(page, 'cancel_question')).map(
      (call) => (call.args as { ticket: string }).ticket,
    ),
  ).toContain(ticket);
  await expect(question(page)).toHaveValue(QUESTION);
  await expect(question(page)).toBeFocused();
  // The old request has not come back, so Send waits for it.
  await expect(send(page)).toBeDisabled();
  await expect(status(page)).toContainText('You can send when it ends');
  await page.evaluate(() => window.selectedTest.release());
  await expect(send(page)).toBeEnabled();
  await expect(panel(page)).not.toContainText('450 pounds for the orchard');
  expect(await sent(page)).toHaveLength(1);
});

const BILLED =
  'The question was cancelled, took too long or its session ended. There is no answer to show. The question may already have been sent and billed.';

test('Stop refusing the review keeps the warning about the sent question', async ({
  page,
}) => {
  await live(page);
  await review(page);
  // Stop withdraws the question, and refuses reviews until the call has ended.
  await page.evaluate((text) => {
    window.selectedTest.fail(text);
    window.selectedTest.delay(100);
  }, BILLED);
  await ask(page);
  await page.evaluate(() =>
    window.selectedTest.failScope(
      'Start a live session and wait for transcript lines before asking.',
    ),
  );
  const alert = panel(page).getByRole('alert');
  await expect(alert).toContainText(BILLED);
  await expect(alert).toContainText('Start a live session');
  await page.evaluate(() => window.selectedTest.failScope(''));
  await publish(page, { status: 'ended' });
  await expect(send(page)).toBeEnabled();
  await expect(alert).toHaveText(BILLED);
  await expect(question(page)).toHaveValue(QUESTION);

  // Other lines don't take it away either. Another Send does.
  await button(page, 'Change lines').click();
  await expect(panel(page)).toContainText(BILLED);
  await settled(page);
  await row(page, 'The venue costs 900 pounds.').click();
  await button(page, 'Review 1 line').click();
  await expect(alert).toHaveText(BILLED);
  await settled(page);
  await send(page).click();
  await expect(panel(page)).toContainText('450 pounds for the orchard');
  await expect(panel(page)).not.toContainText('billed');
});

test('a refused review can be tried again without losing the warning', async ({
  page,
}) => {
  await live(page);
  await review(page);
  await page.evaluate((text) => {
    window.selectedTest.fail(text);
    window.selectedTest.delay(100);
  }, BILLED);
  await ask(page);
  await page.evaluate(() =>
    window.selectedTest.failScope('Ask requires a priced model.'),
  );
  await expect(button(page, 'Try again')).toBeVisible();
  await page.evaluate(() => window.selectedTest.failScope(''));
  await button(page, 'Try again').click();
  await expect(send(page)).toBeEnabled();
  await expect(panel(page).getByRole('alert')).toHaveText(BILLED);
});

test('a saved meeting edited while a question is out keeps the warning', async ({
  page,
}) => {
  await saved(page);
  await review(page);
  await page.evaluate((text) => {
    window.selectedTest.fail(text);
    window.selectedTest.delay(300);
  }, BILLED);
  await ask(page);
  // Rust knows of the new revision before the page does.
  await page.evaluate(() =>
    window.selectedTest.failScope(
      'This saved meeting was edited or deleted, so the lines you selected can’t be used. Nothing was sent. If the meeting is still there, open it again and select the lines.',
    ),
  );
  const alert = panel(page).getByRole('alert');
  await expect(alert).toContainText(BILLED);
  await expect(alert).toContainText('edited or deleted');
  await page.evaluate(() => window.selectedTest.failScope(''));
  await rename(page);
  await expect(send(page)).toBeEnabled();
  await expect(alert).toHaveText(BILLED);
});

for (const [what, change] of [
  ['the call ends', (page: Page) => publish(page, { status: 'ended' })],
  ['the meeting is renamed', rename],
] as const)
  test(`Send comes back when ${what} during the review after an answer`, async ({
    page,
  }) => {
    await (what === 'the call ends' ? live(page) : saved(page));
    await review(page);
    await page.evaluate(() => window.selectedTest.holdScope());
    await ask(page);
    await expect(panel(page)).toContainText('450 pounds for the orchard');
    await change(page);
    await page.waitForTimeout(100);
    await page.evaluate(() => window.selectedTest.releaseScope());
    await question(page).fill('And when?');
    await expect(send(page)).toBeEnabled();
    expect(await sent(page)).toHaveLength(1);
  });

test('a cancelled question can be edited, and is sent again only by hand', async ({
  page,
}) => {
  await live(page);
  await review(page);
  await page.evaluate(() => window.selectedTest.hold());
  await ask(page);
  await button(page, 'Cancel answer').click();
  await expect(status(page)).toContainText('may still be billed');
  await expect(question(page)).toBeFocused();
  await expect(send(page)).toBeEnabled();
  expect(await sent(page)).toHaveLength(1);
  // Choosing other lines keeps the warning.
  await button(page, 'Change lines').click();
  await expect(panel(page)).toContainText('may still be billed');
  await settled(page);
  await button(page, 'Review 3 lines').click();
  await expect(status(page)).toContainText('may still be billed');
});

for (const first of ['failed', 'was cancelled'])
  test(`a refused Send keeps the warning about a question that ${first}`, async ({
    page,
  }) => {
    await live(page);
    await review(page);
    if (first === 'failed') {
      await page.evaluate((text) => window.selectedTest.fail(text), BILLED);
      await ask(page);
    } else {
      await page.evaluate(() => window.selectedTest.hold());
      await ask(page);
      await button(page, 'Cancel answer').click();
    }
    await expect(panel(page)).toContainText('billed');
    await expect(send(page)).toBeEnabled();
    await page.evaluate(() =>
      window.selectedTest.fail('Wait a moment before another question.'),
    );
    await settled(page);
    await send(page).click();
    await expect(panel(page)).toContainText(
      'Wait a moment before another question. Nothing was sent.',
    );
    await expect(panel(page)).toContainText('billed');
  });

const many = (count: number, from = 0): Segment[] =>
  Array.from({ length: count }, (_, i) => ({
    id: `m${from + i}`,
    atMs: (from + i) * 2000,
    speaker: i % 2 ? 'Ada Park' : 'Ben Ortiz',
    text: `Fictional remark ${from + i} about the seed trays on the bench.`,
  }));
const top = (target: Locator) =>
  target.evaluate((element) => element.getBoundingClientRect().top);

test('new and late lines leave the selection, the place and focus alone', async ({
  page,
}) => {
  await live(page, many(200));
  const scroller = page.locator('#transcript-panel');
  await scroller.evaluate((element) => (element.scrollTop = 3000));
  const reading = await page.evaluate(() => {
    const view = document
      .querySelector('#transcript-panel')!
      .getBoundingClientRect();
    return [...document.querySelectorAll<HTMLElement>('.transcript-line')].find(
      (line) => line.getBoundingClientRect().bottom > view.top + 96,
    )!.dataset.lineId!;
  });
  const line = page.locator(`#transcript-line-${reading}`);
  const before = await top(line);
  await start(page).click();
  // The same line, at the same height, as a row.
  await expect(line).toHaveAttribute('role', 'option');
  expect(Math.abs((await top(line)) - before)).toBeLessThan(4);

  await settled(page);
  await line.click();
  const held = await top(line);
  const active = () =>
    list(page).evaluate((element) =>
      element.getAttribute('aria-activedescendant'),
    );
  const wasActive = await active();
  const early = {
    id: 'early',
    atMs: 3000,
    speaker: 'You',
    text: 'A late line, long enough to wrap over more than one row. '.repeat(4),
  };
  const next = [...many(2), early, ...many(230).slice(2)];
  await publish(page, { transcript: next });
  await expect(row(page, 'A late line')).toHaveCount(1);
  expect(Math.abs((await top(line)) - held)).toBeLessThan(2);
  await expect(chosen(page)).toHaveCount(1);
  await expect(list(page)).toBeFocused();
  expect(await active()).toBe(wasActive);

  await button(page, 'Review 1 line').click();
  await publish(page, { transcript: [...next, ...many(5, 230)] });
  await expect(question(page)).toBeFocused();
  await button(page, 'Back to transcript').click();
  await expect(line).toBeFocused();
  expect(Math.abs((await top(line)) - held)).toBeLessThan(6);
  await expect(
    page.getByRole('button', { name: /Jump to latest/ }).last(),
  ).toContainText('36 new');
  // It stays there as the call goes on.
  await publish(page, { transcript: [...next, ...many(9, 230)] });
  expect(Math.abs((await top(line)) - held)).toBeLessThan(6);
});

test('the keyboard keeps its place when its line becomes a hidden echo', async ({
  page,
}) => {
  const lines = many(100);
  await live(page, lines);
  await start(page).click();
  await list(page).press('End');
  const active = () => list(page).getAttribute('aria-activedescendant');
  expect(await active()).toBe('transcript-line-m99');
  await publish(page, {
    transcript: lines.slice(0, 99),
    sources: {
      microphone: true,
      application: 'Fictional Call',
      echoDropped: 1,
      echoes: [lines[99]],
    },
  });
  await expect.poll(active).toBe('transcript-line-m98');
  await list(page).press('ArrowUp');
  expect(await active()).toBe('transcript-line-m97');
  await expect(row(page, 'Fictional remark 97 ')).toBeInViewport();
});

test('a line that arrives right after a key press leaves the scroll alone', async ({
  page,
}) => {
  await live(page, many(200));
  await start(page).click();
  await list(page).press('End');
  await expect(row(page, 'Fictional remark 199 ')).toBeInViewport();
  // Both before the browser reports the scroll.
  await page.evaluate((transcript) => {
    document.querySelector('[role="listbox"]')!.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'Home',
        bubbles: true,
        cancelable: true,
      }),
    );
    return window.liveTest.publish({ transcript });
  }, many(201));
  await expect(list(page).getByRole('option')).toHaveCount(201);
  await expect(row(page, 'Fictional remark 0 ')).toBeInViewport();
});

test('a new line in a long call draws only itself', async ({ page }) => {
  await live(page, many(3000));
  await start(page).click();
  await expect(list(page).getByRole('option')).toHaveCount(3000);
  await page.evaluate(() => {
    const win = window as unknown as { changes: number };
    win.changes = 0;
    new MutationObserver((records) => {
      win.changes += records.length;
    }).observe(document.querySelector('[role="listbox"]')!, {
      childList: true,
      subtree: true,
      attributes: true,
      characterData: true,
    });
  });
  await publish(page, { transcript: many(3001) });
  await expect(list(page).getByRole('option')).toHaveCount(3001);
  expect(
    await page.evaluate(
      () => (window as unknown as { changes: number }).changes,
    ),
  ).toBe(1);
});

for (const width of [1200, 420]) {
  test(`works by keyboard and passes the accessibility check at ${width} px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 800 });
    const fits = () =>
      page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
    const audit = async () =>
      (await new AxeBuilder({ page }).include('.selected-lines').analyze())
        .violations;
    await live(page);
    await start(page).press('Enter');
    await expect(list(page)).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(button(page, 'Review')).toBeDisabled();
    await page.keyboard.press('Home');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Space');
    await page.keyboard.press('ArrowDown');
    await expect(chosen(page)).toHaveCount(1);
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Space');
    await expect(chosen(page)).toHaveCount(3);
    await page.keyboard.press('Shift+ArrowUp');
    await expect(chosen(page)).toHaveCount(2);
    await page.keyboard.press('Shift+ArrowDown');
    await expect(chosen(page)).toHaveCount(3);
    expect(await audit()).toEqual([]);
    expect(await fits()).toBe(true);
    await page.keyboard.press('Enter');
    await expect(question(page)).toBeFocused();
    await expect(question(page)).toHaveValue('');
    await page.keyboard.type(QUESTION);
    await expect(send(page)).toBeEnabled();
    await page.keyboard.press('Control+Enter');
    await expect(panel(page)).toContainText('450 pounds for the orchard');
    await expect(question(page)).toBeFocused();
    expect(await audit()).toEqual([]);
    expect(await fits()).toBe(true);
    await page.keyboard.press('Escape');
    await expect(page.locator('#transcript-line-o2')).toBeFocused();
    await start(page).press('Enter');
    await page.keyboard.press('Escape');
    await expect(start(page)).toBeFocused();
  });
}

test('selected lines and ordinary Ask never show each other’s answers', async ({
  page,
}) => {
  await live(page);
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
  const whole = page.getByRole('textbox', {
    name: 'Your question',
    exact: true,
  });
  await whole.fill('What was chosen?');
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(page.getByText('a Saturday greenhouse check')).toBeVisible();
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await review(page);
  await expect(panel(page)).not.toContainText('greenhouse');
  await ask(page);
  await expect(panel(page)).toContainText('450 pounds for the orchard');
  await page.getByRole('tab', { name: 'Ask', exact: true }).click();
  await expect(whole).toBeVisible();
  await expect(page.locator('.meeting-ask')).not.toContainText('450 pounds');
});

test('ordinary Ask waits for a selected question, then is ready again', async ({
  page,
}) => {
  await saved(page);
  const whole = page.locator('.meeting-ask:not(.selected-lines)');
  const wholeSend = whole.getByRole('button', { name: 'Send', exact: true });
  await whole.getByRole('textbox').fill('What was chosen?');
  await expect(wholeSend).toBeEnabled();
  await review(page);
  await page.evaluate(() => window.selectedTest.hold());
  await ask(page);
  await expect(wholeSend).toBeDisabled();
  await expect(whole).toContainText(
    'A question about selected lines is still in progress.',
  );
  await page.evaluate(() => window.selectedTest.release());
  await expect(wholeSend).toBeEnabled();
  await expect(whole).not.toContainText('still in progress');

  // Leaving while it waits: Ask opens refused, and recovers by itself.
  await question(page).fill('And when?');
  await settled(page);
  await page.evaluate(() => {
    window.selectedTest.hold();
    window.selectedTest.linger();
  });
  await send(page).click();
  await expect(button(page, 'Cancel answer')).toBeVisible();
  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page.locator('.history-item', { hasText: TITLE }).click();
  await whole.getByRole('textbox').fill('What was chosen?');
  await expect(wholeSend).toBeDisabled();
  await expect(whole.getByRole('alert')).toHaveCount(0);
  await page.evaluate(() => window.selectedTest.release());
  await expect(wholeSend).toBeEnabled();
  expect(await calls(page, 'ask_question')).toEqual([]);
});

test('ordinary Ask refused while a selected question is out recovers by itself', async ({
  page,
}) => {
  await saved(page);
  await review(page);
  await page.evaluate(() => window.selectedTest.hold());
  await ask(page);
  await expect(button(page, 'Cancel answer')).toBeVisible();
  // A rename is a new revision, so ordinary Ask prepares again and Rust
  // refuses it. That is a wait, not an error left on the page.
  await rename(page);
  const whole = page.locator('.meeting-ask:not(.selected-lines)');
  await whole.getByRole('textbox').fill('What was chosen?');
  const wholeSend = whole.getByRole('button', { name: 'Send', exact: true });
  await expect(wholeSend).toBeDisabled();
  await expect(whole.getByRole('alert')).toHaveCount(0);
  await page.evaluate(() => window.selectedTest.release());
  await expect(wholeSend).toBeEnabled();
});

test('a review refused while ordinary Ask waits says so, then clears', async ({
  page,
}) => {
  await saved(page);
  const whole = page.locator('.meeting-ask:not(.selected-lines)');
  await page.evaluate(() => window.qaTest.hold());
  await whole.getByRole('textbox').fill('What was chosen?');
  await whole.getByRole('button', { name: 'Send', exact: true }).click();
  await choose(page);
  await button(page, 'Review 3 lines').click();
  await expect(panel(page).getByRole('alert')).toHaveText(
    'An answer is already in progress. Nothing was sent.',
  );
  await page.evaluate(() => window.qaTest.release());
  await expect(panel(page).getByRole('alert')).toHaveCount(0);
  await expect(list(page)).toBeFocused();
  await expect(chosen(page)).toHaveCount(3);
  await settled(page);
  await button(page, 'Review 3 lines').click();
  await expect(question(page)).toBeFocused();
});

test('a saved meeting edited elsewhere is refused, and nothing is sent', async ({
  page,
}) => {
  await saved(page);
  await review(page);
  await page.evaluate(() => window.historyTest.editNotes('Changed elsewhere.'));
  await ask(page);
  await expect(panel(page).getByRole('alert')).toContainText(
    'This saved meeting was edited or deleted, so the lines you selected can’t be used. Nothing was sent.',
  );
  await expect(question(page)).toHaveValue(QUESTION);
  await expect(send(page)).toBeDisabled();
  await expect(button(page, 'Try again')).toHaveCount(0);
  // Nothing more can be sent, so nothing says what would be.
  await expect(button(page, 'Change lines')).toHaveCount(0);
  await expect(panel(page)).not.toContainText('Sends only');
  expect(await sent(page)).toEqual([]);
  await button(page, 'Back to transcript').click();
  await expect(panel(page)).toHaveCount(0);
});

test('Escape still leaves after a mouse press on a source button', async ({
  page,
}) => {
  await live(page);
  await page.evaluate(() =>
    window.selectedTest.answer({
      answer: 'You settled on 450 pounds.',
      insufficient: false,
      citations: ['o4'],
    }),
  );
  await review(page);
  await ask(page);
  await button(page, 'Line 2:52').click();
  await page.keyboard.press('Escape');
  await expect(panel(page)).toHaveCount(0);
  await expect(page.locator('#transcript-panel')).toContainText(
    'Yes, 450 pounds it is.',
  );
});

test('a saved meeting deleted elsewhere closes the panel and its review', async ({
  page,
}) => {
  await saved(page);
  await review(page);
  await question(page).fill(QUESTION);
  await page.evaluate(async () => {
    const history = window.historyTest;
    await history.deleteExternal(history.meetings()[0].id);
  });
  await expect(panel(page)).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => window.selectedTest.waitingTicket()))
    .toBeUndefined();
  expect(await sent(page)).toEqual([]);
});

test('a change made here that leaves the lines alone keeps the review', async ({
  page,
}) => {
  await saved(page);
  await review(page);
  await question(page).fill(QUESTION);
  await rename(page);
  await expect(send(page)).toBeEnabled();
  await expect(question(page)).toHaveValue(QUESTION);
  await settled(page);
  await send(page).click();
  await expect(panel(page)).toContainText('450 pounds for the orchard');
  const [request] = await calls(page, 'ask_selected_lines');
  expect(request.args).toMatchObject({ source: { revision: 2 } });
});

test('a long saved meeting comes back at the same place', async ({ page }) => {
  await saved(page, 120);
  const line = page.locator('[id$="-saved-line-150"]');
  await start(page).click();
  await settled(page);
  await line.scrollIntoViewIfNeeded();
  await line.click();
  const held = await top(line);
  await button(page, 'Review 1 line').click();
  await expect(question(page)).toBeInViewport();
  await button(page, 'Change lines').click();
  await expect(line).toHaveAttribute('aria-selected', 'true');
  expect(Math.abs((await top(line)) - held)).toBeLessThan(4);
  await settled(page);
  await button(page, 'Review 1 line').click();
  await page.keyboard.press('Escape');
  await expect(line).toBeFocused();
  await expect(line).toBeInViewport();
});

for (const [name, failure, shown] of [
  [
    'a limit',
    'Ask has reached its request or budget limit.',
    'Ask has reached its request or budget limit. Nothing was sent.',
  ],
  [
    'a missing key',
    'TalkQTE has no Anthropic key it can read. Check your keys in Settings before asking.',
    'TalkQTE has no Anthropic key it can read. Check your keys in Settings before asking. Nothing was sent.',
  ],
  [
    'an unchecked answer',
    `${qa.UNCHECKED}: it did not point to any of the lines you selected, so it is not shown.`,
    `${qa.UNCHECKED}: it did not point to any of the lines you selected, so it is not shown. The question may already have been sent and billed.`,
  ],
]) {
  test(`${name} says whether it was sent and is not retried`, async ({
    page,
  }) => {
    await live(page);
    await review(page);
    await page.evaluate((text) => window.selectedTest.fail(text), failure);
    await ask(page);
    await expect(panel(page).getByRole('alert')).toHaveText(shown);
    await expect(question(page)).toHaveValue(QUESTION);
    await expect(send(page)).toBeEnabled();
    expect(await calls(page, 'ask_selected_lines')).toHaveLength(1);
  });
}

test('a limit reached at review keeps Send off', async ({ page }) => {
  await live(page);
  await choose(page);
  await page.evaluate(() =>
    window.selectedTest.failScope(
      'These lines exceed the 512 KiB Ask request limit. Nothing was sent. Select fewer lines.',
    ),
  );
  await button(page, 'Review 3 lines').click();
  await expect(panel(page).getByRole('alert')).toHaveText(
    'These lines exceed the 512 KiB Ask request limit. Nothing was sent. Select fewer lines.',
  );
  await expect(chosen(page)).toHaveCount(3);
  expect(await sent(page)).toEqual([]);
});

test('there is nothing to select before the first finished line', async ({
  page,
}) => {
  await live(page, []);
  await expect(start(page)).toHaveCount(0);
  await publish(page, {
    transcript: [{ ...orchard[0], partial: true }],
  });
  await expect(start(page)).toHaveCount(0);
  await publish(page, { transcript: [orchard[0]] });
  await expect(start(page)).toBeVisible();
});

test('Rust still words the refusals the page recognizes', () => {
  const rust = [
    'meeting_qa.rs',
    'meeting_qa/selected.rs',
    'meeting_qa_commands.rs',
    'engine.rs',
  ]
    .map((file) => readFileSync(`src-tauri/src/${file}`, 'utf8'))
    .join('\n');
  for (const words of [
    ...qa.BEFORE_SENDING,
    qa.LINES_CHANGED,
    qa.SELECTION_EXPIRED,
    qa.MEETING_CHANGED,
    qa.UNCHECKED,
  ])
    expect(rust).toContain(words);
});
