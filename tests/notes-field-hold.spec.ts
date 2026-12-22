// Notes and Focus are read-only while other text opens in them, so nothing
// typed for one meeting is saved for another. Fictional fixtures only: no
// calendar account, microphone, provider or network request.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-prepared-meetings';

async function open(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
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
  // The same meeting can be asked for again.
  await row(page, SOLSTICE).click();
  await expect(preparing(page, SOLSTICE)).toBeVisible();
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

test('a meeting that takes too long does not open, even if it answers later', async ({
  page,
}) => {
  await page.clock.install();
  await prepareNorthwind(page);
  await holdAnswer(page);
  await row(page, SOLSTICE).click();
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  await page.clock.runFor(5_100);
  await expect(page.getByRole('alert')).toContainText(
    `${SOLSTICE} did not open. TalkQTE did not answer in time. Try again.`,
  );
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  await notes(page).fill('Fictional: confirm the new date.');
  await answer(page);
  await expect
    .poll(() => entries(page))
    .toEqual(['Fictional: confirm the new date.']);
  await expect(preparing(page, NORTHWIND)).toBeVisible();
  await expect(notes(page)).toHaveValue('Fictional: confirm the new date.');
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
