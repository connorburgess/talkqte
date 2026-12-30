// Notes and Focus are read-only while other text opens in them, so nothing
// typed for one meeting is saved for another. Fictional fixtures only: no
// calendar account, microphone, provider or network request.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-direct-calendar';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-prepared-meetings';

async function open(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  // Today's meetings leave the page at midnight, so no test may cross it.
  const midday = new Date();
  midday.setHours(12, 0, 0, 0);
  await page.clock.setSystemTime(midday);
  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-direct-calendar.ts',
      ),
    });
  });
  await page.goto('/?dcMode=connected&live&keys=set');
  await page.waitForFunction(
    () => !!window.directCalendarTest && !!window.preparedTest,
  );
}

const NORTHWIND = 'Northwind Q4 launch readiness';
const SOLSTICE = 'Solstice partner architecture review';
const row = (page: Page, title: string) =>
  page.locator('.calendar-event-row', { hasText: title });
const notes = (page: Page) =>
  page.getByRole('textbox', { name: 'Meeting notes' });
const preparing = (page: Page, title: string) =>
  page.getByRole('group', { name: `Preparing ${title}` });
const entries = (page: Page) =>
  page.evaluate(() =>
    Object.values(window.preparedTest.entries()).map((entry) => entry.notes),
  );
const holdAnswer = (page: Page) =>
  page.evaluate(() => window.preparedTest.holdAnswer());
const answer = (page: Page) =>
  page.evaluate(() => window.preparedTest.answer());

/** Northwind is prepared with a line of notes. */
async function prepareNorthwind(page: Page) {
  await open(page);
  await row(page, NORTHWIND).click();
  await expect(preparing(page, NORTHWIND)).toBeVisible();
  await notes(page).fill('Fictional: confirm the launch date.');
}

test('typing while another meeting opens is saved for neither, and its name and notes appear together', async ({
  page,
}) => {
  await prepareNorthwind(page);
  await holdAnswer(page);
  await row(page, SOLSTICE).click();
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  await expect(preparing(page, NORTHWIND)).toBeVisible();
  await expect(preparing(page, SOLSTICE)).toHaveCount(0);
  await notes(page).focus();
  await page.keyboard.type('Typed too early.');
  await answer(page);
  await expect(preparing(page, SOLSTICE)).toBeVisible();
  await expect(notes(page)).toHaveValue('');
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  await notes(page).fill('Fictional: ask about the diagram.');
  await expect
    .poll(() => entries(page))
    .toEqual([
      'Fictional: confirm the launch date.',
      'Fictional: ask about the diagram.',
    ]);
});

test('a refused switch changes nothing and says why', async ({ page }) => {
  await prepareNorthwind(page);
  await page.evaluate(() =>
    window.preparedTest.refuse('That meeting could not be prepared.'),
  );
  await row(page, SOLSTICE).click();
  await expect(page.getByRole('alert')).toContainText(
    `${SOLSTICE} did not open. That meeting could not be prepared.`,
  );
  await expect(preparing(page, NORTHWIND)).toBeVisible();
  await expect(preparing(page, SOLSTICE)).toHaveCount(0);
  await notes(page).fill('Fictional: confirm the new date.');
  await expect
    .poll(() => entries(page))
    .toEqual(['Fictional: confirm the new date.']);
  // The same meeting can be asked for again, and the error goes once it opens.
  await row(page, SOLSTICE).click();
  await expect(preparing(page, SOLSTICE)).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('the field keeps the keyboard and cursor, and says why it is read-only', async ({
  page,
}) => {
  await open(page);
  await notes(page).fill('Fictional free working note.');
  await row(page, NORTHWIND).click();
  await expect(preparing(page, NORTHWIND)).toBeVisible();
  await notes(page).fill('Fictional: confirm the launch date.');
  await notes(page).evaluate((field: HTMLTextAreaElement) =>
    field.setSelectionRange(9, 13),
  );
  await holdAnswer(page);
  // Not the person's doing: a call prompt brings their own notes back.
  await page.evaluate(() => window.calendarTest.triggerStart('Garden tour'));
  const reason = 'Read-only while your own notes open.';
  await page.keyboard.type('Typed too early.');
  await expect(notes(page)).toHaveAccessibleDescription(reason);
  await expect(notes(page)).toBeFocused();
  await expect(page.getByRole('status').filter({ hasText: reason })).toHaveText(
    reason,
  );
  await expect(page.locator('.editor-footer-label')).toHaveText(reason);
  await answer(page);
  await expect(notes(page)).toHaveValue('Fictional free working note.');
  await expect(notes(page)).toBeFocused();
  await expect(notes(page)).toHaveAccessibleDescription('');
  expect(
    await notes(page).evaluate((field: HTMLTextAreaElement) => [
      field.selectionStart,
      field.selectionEnd,
    ]),
  ).toEqual([9, 13]);
  await expect(page.getByText(reason)).toHaveCount(0);
  expect(await entries(page)).toEqual(['Fictional: confirm the launch date.']);
});

const REASON = `Read-only while ${SOLSTICE} opens.`;
const startCard = (page: Page) =>
  preparing(page, NORTHWIND).getByRole('button', {
    name: 'Start live session',
  });
const starts = (page: Page) =>
  page.evaluate(() => window.captureTest.liveStarts);
async function openFocus(page: Page) {
  const focus = page.locator('#meeting-focus');
  if (!(await focus.isVisible()))
    await page.locator('.focus-disclosure > summary').press('Enter');
  return focus;
}

/** Lets a test keep React's next render waiting, as a busy window does. */
async function holdableRenders(page: Page) {
  await page.addInitScript(() => {
    // React's scheduler starts each render with a message to itself.
    const post = MessagePort.prototype.postMessage;
    let waiting: (() => void)[] | null = null;
    MessagePort.prototype.postMessage = function (...message: unknown[]) {
      const send = () => Reflect.apply(post, this, message);
      if (waiting) waiting.push(send);
      else send();
    };
    Object.assign(window, {
      holdRenders: () => (waiting = []),
      releaseRenders: () => {
        const sends = waiting ?? [];
        waiting = null;
        for (const send of sends) send();
      },
    });
  });
  const call = (name: string) => () =>
    page.evaluate(
      (each) => void (window as unknown as Record<string, () => void>)[each](),
      name,
    );
  return { hold: call('holdRenders'), release: call('releaseRenders') };
}

for (const name of ['notes', 'focus'])
  test(`a key pressed just before ${name} turn read-only leaves the cursor in its place`, async ({
    page,
  }) => {
    const renders = await holdableRenders(page);
    await open(page);
    const field = name === 'notes' ? notes(page) : await openFocus(page);
    await field.fill('Fictional free working text.');
    await row(page, NORTHWIND).click();
    await expect(preparing(page, NORTHWIND)).toBeVisible();
    await expect(field).toHaveValue('');
    await field.fill('Fictional: confirm the launch date.');
    await field.evaluate((each: HTMLTextAreaElement) =>
      each.setSelectionRange(9, 13),
    );
    const selection = () =>
      field.evaluate((each: HTMLTextAreaElement) => [
        each.selectionStart,
        each.selectionEnd,
      ]);
    await holdAnswer(page);
    await renders.hold();
    await page.evaluate(() => window.calendarTest.triggerStart('Garden tour'));
    await expect(field).toHaveJSProperty('readOnly', false);
    await page.keyboard.press('T');
    await page.keyboard.press('Backspace');
    await expect(field).toHaveJSProperty('readOnly', false);
    await expect(field).toHaveValue('Fictional: confirm the launch date.');
    expect(await selection()).toEqual([9, 13]);
    await renders.release();
    await expect(field).toHaveJSProperty('readOnly', true);
    await answer(page);
    await expect(field).toHaveValue('Fictional free working text.');
    await expect(field).toBeFocused();
    expect(await selection()).toEqual([9, 13]);
  });

test('two switches in a row leave the meeting between with its own notes and focus', async ({
  page,
}) => {
  await prepareNorthwind(page);
  const focus = await openFocus(page);
  await focus.fill('Agree the launch plan');
  await notes(page).focus();
  for (const field of [focus, notes(page)]) {
    await holdAnswer(page);
    await row(page, SOLSTICE).click();
    await expect(field).toHaveJSProperty('readOnly', true);
    await field.focus();
    // A call prompt brings the free copy back before Solstice has answered.
    await page.evaluate(() => window.calendarTest.triggerStart('Garden tour'));
    await answer(page);
    await expect(notes(page)).toHaveJSProperty('readOnly', false);
    await expect(notes(page)).toHaveValue('');
    await expect(focus).toHaveValue('');
    const saved = await page.evaluate(() =>
      Object.values(window.preparedTest.entries()).map((entry) => [
        entry.notes,
        entry.focus,
      ]),
    );
    expect(saved).toEqual([
      ['Fictional: confirm the launch date.', ['Agree the launch plan']],
    ]);
    await row(page, NORTHWIND).click();
    await expect(notes(page)).toHaveValue(
      'Fictional: confirm the launch date.',
    );
  }
});

test('a switch still behind an earlier save after five seconds is never sent', async ({
  page,
}) => {
  await page.clock.install();
  await prepareNorthwind(page);
  await page.evaluate(() => window.captureTest.holdNotes());
  await notes(page).fill('Fictional: confirm the new date.');
  await row(page, SOLSTICE).click();
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  await startCard(page).click();
  await page.clock.runFor(5_100);
  await expect(page.getByRole('alert')).toContainText(
    `${SOLSTICE} did not open. TalkQTE is still busy. Try again.`,
  );
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  await page.evaluate(() => window.captureTest.releaseNotes());
  await expect
    .poll(() => entries(page))
    .toEqual(['Fictional: confirm the new date.']);
  await expect(preparing(page, NORTHWIND)).toBeVisible();
  expect(await starts(page)).toEqual([]);
});

test('a sent switch is waited for, with the reason shown and the text still selectable', async ({
  page,
}) => {
  await page.clock.install();
  await prepareNorthwind(page);
  await holdAnswer(page);
  await row(page, SOLSTICE).click();
  await page.clock.runFor(60_000);
  await expect(page.locator('.editor-footer-label')).toHaveText(REASON);
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  await notes(page).focus();
  await page.keyboard.press('ControlOrMeta+a');
  expect(
    await notes(page).evaluate((field: HTMLTextAreaElement) =>
      field.value.slice(field.selectionStart, field.selectionEnd),
    ),
  ).toBe('Fictional: confirm the launch date.');
  await answer(page);
  await expect(preparing(page, SOLSTICE)).toBeVisible();
  await expect(notes(page)).toHaveValue('');
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('Stop works while a meeting is still opening', async ({ page }) => {
  await prepareNorthwind(page);
  await holdAnswer(page);
  await row(page, SOLSTICE).click();
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  // A companion or automatic start does not wait for the notebook.
  await page.evaluate(() =>
    window.liveTest.publish({ live: true, status: 'running' }),
  );
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .click();
  await page.getByRole('button', { name: /^End (and save|meeting)$/ }).click();
  await expect
    .poll(() => page.evaluate(() => window.captureTest.targets.length))
    .toBe(1);
  await answer(page);
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
});

test('the meeting title is read-only while another meeting opens', async ({
  page,
}) => {
  await prepareNorthwind(page);
  const title = page.getByRole('textbox', { name: /^Meeting title/ });
  await holdAnswer(page);
  await row(page, SOLSTICE).click();
  await expect(title).toHaveJSProperty('readOnly', true);
  await expect(title).toHaveAccessibleDescription(REASON);
  await title.focus();
  await page.keyboard.type('Too early');
  await expect(title).toHaveValue(NORTHWIND);
  await answer(page);
  await expect(title).toHaveValue(SOLSTICE);
  await title.fill('Fictional diagram review');
  await expect(title).toHaveValue('Fictional diagram review');
  await expect(preparing(page, SOLSTICE)).toBeVisible();
});

test('a key pressed just before the meeting title turns read-only leaves the cursor in its place', async ({
  page,
}) => {
  const renders = await holdableRenders(page);
  await prepareNorthwind(page);
  const title = page.getByRole('textbox', { name: /^Meeting title/ });
  await title.focus();
  await title.evaluate((each: HTMLInputElement) =>
    each.setSelectionRange(10, 12),
  );
  const selection = () =>
    title.evaluate((each: HTMLInputElement) => [
      each.selectionStart,
      each.selectionEnd,
    ]);
  await holdAnswer(page);
  await renders.hold();
  await page.evaluate(() => window.calendarTest.triggerStart('Garden tour'));
  await expect(title).toHaveJSProperty('readOnly', false);
  await page.keyboard.press('T');
  await page.keyboard.press('Backspace');
  await expect(title).toHaveJSProperty('readOnly', false);
  await expect(title).toHaveValue(NORTHWIND);
  expect(await selection()).toEqual([10, 12]);
  await renders.release();
  await expect(title).toHaveJSProperty('readOnly', true);
  await expect(title).toBeFocused();
  expect(await selection()).toEqual([10, 12]);
  await answer(page);
  await expect(title).toHaveValue('Garden tour');
  // The field takes typing again once the other title has opened.
  await title.press('End');
  await page.keyboard.type('!');
  await expect(title).toHaveValue('Garden tour!');
});

test('Start pressed while a meeting opens starts that meeting', async ({
  page,
}) => {
  await prepareNorthwind(page);
  await holdAnswer(page);
  await row(page, SOLSTICE).click();
  await startCard(page).click();
  await expect(
    page.getByRole('button', { name: 'Cancel start' }),
  ).toBeEnabled();
  expect(await starts(page)).toEqual([]);
  await answer(page);
  await expect(
    page.getByRole('button', { name: 'Stop live session', exact: true }),
  ).toBeEnabled();
  expect(await starts(page)).toEqual([{ title: SOLSTICE }]);
});

test('that Start can be cancelled before the meeting has opened', async ({
  page,
}) => {
  await prepareNorthwind(page);
  await holdAnswer(page);
  await row(page, SOLSTICE).click();
  await startCard(page).click();
  await page.getByRole('button', { name: 'Cancel start' }).click();
  await expect(startCard(page)).toBeEnabled();
  await answer(page);
  await expect(preparing(page, SOLSTICE)).toBeVisible();
  expect(await starts(page)).toEqual([]);
  await expect(page.getByRole('alert')).toHaveCount(0);
});

const FREE = 'Fictional free working note.';
/** What native publishes when a sync drops an event, or its account goes. */
const remove = (page: Page, title: string, account: boolean) =>
  page.evaluate(
    async ([name, disconnected]) => {
      const calendar = window.directCalendarTest!;
      const status = calendar.status();
      const gone = status.events.find((event) => event.title === name)!;
      await calendar.pushStatus({
        ...status,
        revision: status.revision + 1,
        accounts: status.accounts.filter(
          ({ id }) => !disconnected || id !== gone.accountId,
        ),
        events: status.events.filter((event) =>
          disconnected
            ? event.accountId !== gone.accountId
            : event.title !== name,
        ),
      });
    },
    [title, account] as const,
  );
const startedFrom = (page: Page) =>
  page.evaluate(() =>
    window.dictationTest.startedFrom().map((from) => from.notes),
  );
const running = (page: Page) =>
  expect(
    page.getByRole('button', { name: 'Stop live session', exact: true }),
  ).toBeEnabled();
const anyStart = (page: Page) =>
  page.getByRole('button', { name: 'Start live session' }).first();
/** Own notes, then Northwind; both have text. */
async function prepareBoth(page: Page) {
  await open(page);
  await notes(page).fill(FREE);
  await row(page, NORTHWIND).click();
  await expect(preparing(page, NORTHWIND)).toBeVisible();
  await notes(page).fill('Fictional: confirm the launch date.');
}
/** Start is pressed while dictation is slow to end. */
async function startWhileDictating(page: Page) {
  await page.getByRole('button', { name: 'Dictate note' }).click();
  await expect(
    page.getByRole('button', { name: 'Stop dictating' }),
  ).toBeVisible();
  await page.evaluate(() => {
    window.dictationTest.holdStop();
    window.dictationTest.lastWords('With Priya.');
  });
  await startCard(page).click();
  await expect
    .poll(() => page.evaluate(() => window.dictationTest.startChecks()))
    .toBe(1);
}

for (const account of [false, true])
  for (const dictating of [false, true])
    test(`Start waiting for ${dictating ? 'dictation' : 'a meeting'} starts nothing once its ${account ? 'account is disconnected' : 'event is removed'}`, async ({
      page,
    }) => {
      await prepareBoth(page);
      const meeting = dictating ? NORTHWIND : SOLSTICE;
      if (dictating) await startWhileDictating(page);
      else {
        await holdAnswer(page);
        await row(page, SOLSTICE).click();
        await startCard(page).click();
      }
      await remove(page, meeting, account);
      if (dictating)
        await page.evaluate(() => window.dictationTest.releaseStop());
      else await answer(page);
      await expect(page.getByRole('alert')).toContainText(
        `The session did not start because ${meeting} is no longer selected.`,
      );
      await expect(notes(page)).toHaveValue(FREE);
      expect(await starts(page)).toEqual([]);
      expect(await entries(page)).toEqual([
        `Fictional: confirm the launch date.${dictating ? ' With Priya.' : ''}`,
      ]);
      // Pressed again, it is for the notes now shown.
      await anyStart(page).click();
      await running(page);
      expect(await startedFrom(page)).toEqual([FREE]);
    });

test('Start pressed after the event shown was removed starts nothing', async ({
  page,
}) => {
  await prepareBoth(page);
  await holdAnswer(page);
  await remove(page, NORTHWIND, false);
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  await anyStart(page).click();
  await answer(page);
  await expect(page.getByRole('alert')).toContainText(
    `The session did not start because ${NORTHWIND} is no longer selected.`,
  );
  expect(await starts(page)).toEqual([]);
});

for (const dictating of [false, true])
  test(`a call prompt answered while Start waits for ${dictating ? 'dictation' : 'a meeting'} is what starts`, async ({
    page,
  }) => {
    await prepareBoth(page);
    if (dictating) await startWhileDictating(page);
    else {
      await holdAnswer(page);
      await row(page, SOLSTICE).click();
      await startCard(page).click();
    }
    await page.evaluate(() => window.calendarTest.triggerStart('Garden tour'));
    if (dictating)
      await page.evaluate(() => window.dictationTest.releaseStop());
    else await answer(page);
    await running(page);
    expect(await starts(page)).toEqual([{ title: 'Garden tour' }]);
    expect(await startedFrom(page)).toEqual([FREE]);
    await expect(page.getByRole('alert')).toHaveCount(0);
  });

test('clicking back to the meeting shown while another opens selects it, and Start is for it', async ({
  page,
}) => {
  await prepareBoth(page);
  await holdAnswer(page);
  await row(page, SOLSTICE).click();
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  await row(page, NORTHWIND).click();
  await answer(page);
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  await expect(preparing(page, NORTHWIND)).toBeVisible();
  await startCard(page).click();
  await running(page);
  expect(await starts(page)).toEqual([{ title: NORTHWIND }]);
  expect(await startedFrom(page)).toEqual([
    'Fictional: confirm the launch date.',
  ]);
});

test('a second click on the selected meeting still unselects it', async ({
  page,
}) => {
  await prepareBoth(page);
  await row(page, NORTHWIND).click();
  await expect(preparing(page, NORTHWIND)).toHaveCount(0);
  await expect(notes(page)).toHaveValue(FREE);
});

for (const fails of [false, true])
  test(`an event removed after Start was sent waits for its answer, which ${fails ? 'is a refusal' : 'starts the session'}`, async ({
    page,
  }) => {
    await page.clock.install();
    await prepareBoth(page);
    await page.evaluate(() => window.captureTest.holdStart());
    await startCard(page).click();
    await expect(anyStart(page)).toHaveCount(0);
    await page.clock.runFor(200);
    await remove(page, NORTHWIND, false);
    await page.clock.runFor(6_000);
    await expect(notes(page)).toHaveJSProperty('readOnly', false);
    await expect(page.getByRole('alert')).toHaveCount(0);
    await expect(notes(page)).toHaveValue(
      'Fictional: confirm the launch date.',
    );
    if (fails)
      await page.evaluate(() =>
        window.captureTest.failStart('The fictional key could not be read.'),
      );
    await page.evaluate(() => window.captureTest.releaseStart());
    if (fails) {
      await expect(page.getByRole('alert')).toContainText(
        'The fictional key could not be read.',
      );
      await expect(notes(page)).toHaveValue(FREE);
      return;
    }
    await page.clock.runFor(1_000);
    await running(page);
    expect(await starts(page)).toEqual([{ title: NORTHWIND }]);
    await expect(page.getByRole('alert')).toHaveCount(0);
  });

test("a call prompt's title shows once the person's own notes have opened", async ({
  page,
}) => {
  await prepareBoth(page);
  await holdAnswer(page);
  await preparing(page, NORTHWIND)
    .getByRole('button', { name: 'Unselect' })
    .click();
  await page.evaluate(() => window.calendarTest.triggerStart('Garden tour'));
  await answer(page);
  await expect(
    page.getByRole('textbox', { name: /^Meeting title/ }),
  ).toHaveValue('Garden tour');
});

test('Unselect works after a deletion clears the text of a meeting that is opening', async ({
  page,
}) => {
  await prepareNorthwind(page);
  await holdAnswer(page);
  await row(page, SOLSTICE).click();
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  await page.evaluate(() =>
    window.liveTest.publish({ clearedWorkingCopy: 77 }),
  );
  await expect(preparing(page, NORTHWIND)).toHaveCount(0);
  // Nor does a calendar update meanwhile take the opening meeting's title.
  await page.evaluate(() =>
    window.calendarTest.emitAgenda({ permission: 'off', agendaEnabled: false }),
  );
  await answer(page);
  await expect(
    page.getByRole('textbox', { name: /^Meeting title/ }),
  ).toHaveValue(SOLSTICE);
  await preparing(page, SOLSTICE)
    .getByRole('button', { name: 'Unselect' })
    .click();
  await expect(preparing(page, SOLSTICE)).toHaveCount(0);
});

test('a short hold dims no button, and a long one leaves the keyboard on it', async ({
  page,
}) => {
  await prepareNorthwind(page);
  await page.evaluate(() => {
    const seen: string[] = [];
    Object.assign(window, { dimmed: seen });
    new MutationObserver((changes) => {
      for (const { target } of changes)
        if ((target as HTMLElement).matches('button:disabled, [data-held]'))
          seen.push((target as HTMLElement).outerHTML);
    }).observe(document.body, {
      subtree: true,
      attributes: true,
      attributeFilter: ['disabled', 'data-held'],
    });
  });
  await row(page, SOLSTICE).click();
  await expect(preparing(page, SOLSTICE)).toBeVisible();
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  expect(
    await page.evaluate(
      () => (window as unknown as { dimmed: string[] }).dimmed,
    ),
  ).toEqual([]);
  const dictate = page.getByRole('button', { name: 'Dictate note' });
  await dictate.focus();
  await holdAnswer(page);
  await page.evaluate(() => window.calendarTest.triggerStart('Garden tour'));
  await expect(dictate).toHaveAttribute('aria-disabled', 'true');
  await expect(dictate).toBeFocused();
  await page.keyboard.press('Enter');
  expect(await page.evaluate(() => window.dictationTest.calls())).toEqual([]);
  await answer(page);
  await expect(dictate).not.toHaveAttribute('aria-disabled', 'true');
  await expect(dictate).toBeFocused();
});

test('a reload while a meeting opens leaves the field editable', async ({
  page,
}) => {
  await prepareNorthwind(page);
  await holdAnswer(page);
  await row(page, SOLSTICE).click();
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  await page.reload();
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  await notes(page).fill('Fictional note.');
  await expect(notes(page)).toHaveValue('Fictional note.');
});

test('words dictated before a switch are saved for the meeting they were spoken into', async ({
  page,
}) => {
  await prepareNorthwind(page);
  await page.getByRole('button', { name: 'Dictate note' }).click();
  await expect(
    page.getByRole('button', { name: 'Stop dictating' }),
  ).toBeVisible();
  await page.evaluate(() =>
    window.dictationTest.lastWords('Bring the garden ladder.'),
  );
  await row(page, SOLSTICE).click();
  await expect(preparing(page, SOLSTICE)).toBeVisible();
  await expect(notes(page)).toHaveValue('');
  expect(await entries(page)).toEqual([
    'Fictional: confirm the launch date. Bring the garden ladder.',
  ]);
});

for (const outcome of ['opens', 'is refused'] as const) {
  test(`the ended meeting’s notes are read-only until Notebook home ${outcome}`, async ({
    page,
  }) => {
    await open(page);
    await notes(page).fill('Fictional free working note.');
    await row(page, NORTHWIND).click();
    await expect(preparing(page, NORTHWIND)).toBeVisible();
    await notes(page).fill('Fictional: confirm the launch date.');
    await preparing(page, NORTHWIND)
      .getByRole('button', { name: 'Start live session' })
      .click();
    await expect(
      page.getByRole('button', { name: 'Stop live session', exact: true }),
    ).toBeEnabled();
    await page.evaluate(async () => {
      await window.liveTest.publish({
        status: 'ended',
        elapsedMs: 600_000,
        cue: null,
      });
      await window.microphoneTest.send({ status: 'off', canStart: true });
    });
    await expect(page.locator('.session-badge.is-saved')).toHaveText('Saved');
    if (outcome === 'opens') await holdAnswer(page);
    else
      await page.evaluate(() =>
        window.preparedTest.refuse('The session is unavailable.'),
      );
    await page
      .getByRole('navigation', { name: 'Main navigation' })
      .getByRole('button', { name: 'Notebook', exact: true })
      .click();
    if (outcome === 'opens') {
      await expect(notes(page)).toHaveJSProperty('readOnly', true);
      await notes(page).focus();
      await page.keyboard.type('Typed too early.');
      await answer(page);
      await expect(notes(page)).toHaveValue('Fictional free working note.');
    } else {
      await expect(page.getByRole('alert')).toContainText(
        'The session is unavailable.',
      );
      await expect(notes(page)).toHaveValue(
        'Fictional: confirm the launch date.',
      );
    }
    await expect(notes(page)).toHaveJSProperty('readOnly', false);
  });
}
