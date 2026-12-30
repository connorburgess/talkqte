// A Start after a prepared meeting has ended opens the person's own notes
// again. They must be on screen, and the ended meeting's text must not vanish
// if it is stored nowhere. Fictional fixtures only: no calendar account,
// microphone, provider or network request.
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-direct-calendar';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-prepared-meetings';

const NORTHWIND = 'Northwind Q4 launch readiness';
const OTHER = 'Solstice partner architecture review';
const OWN = 'Fictional free working note.';
const MEETING = 'Fictional: confirm the launch date.';
const OWN_FOCUS = 'Water the greenhouse tomatoes';
const MEETING_FOCUS = 'Agree the launch plan';
const notes = (page: Page) =>
  page.getByRole('textbox', { name: 'Meeting notes' });
const focus = (page: Page) => page.locator('#meeting-focus');
const start = (page: Page) =>
  page.getByRole('button', { name: 'Start live session' }).first();
const running = (page: Page) =>
  expect(
    page.getByRole('button', { name: 'Stop live session', exact: true }),
  ).toBeEnabled();
const native = (page: Page) =>
  page.evaluate(() => {
    const { notes, focus } = window.liveTest.session();
    return { notes, focus };
  });
const end = async (page: Page) => {
  // A meeting is longer than a double click: the next Start is a new press.
  await page.waitForTimeout(650);
  await page.evaluate(async () => {
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 600_000,
      cue: null,
    });
    await window.microphoneTest.send({ status: 'off', canStart: true });
  });
};
const unsaved = (field: 'notes' | 'focus') =>
  field === 'notes'
    ? `These notes are from ${NORTHWIND} and were not saved. This session has its own notes.`
    : `This focus is from ${NORTHWIND} and was not saved. This session has its own focus.`;

/** The newest saved meeting's notes, edited in Meetings meanwhile. */
const CHANGED = 'Fictional: edited in Meetings.';
const changeSaved = (page: Page) =>
  page.evaluate((text) => window.historyTest.editNotes(text), CHANGED);
/** Deletes one saved meeting, or all of them, as Meetings does. */
const deleteMeeting = (page: Page, id: string | null) =>
  page.evaluate(
    (id) =>
      (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (name: string, args?: object) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__.invoke(
        id === null ? 'delete_all_kept_meetings' : 'delete_kept_meeting',
        id === null ? {} : { id },
      ),
    id,
  );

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

/** The person's own notes and focus, then a prepared meeting that has ended.
 * `during` is typed in the meeting. */
async function endMeeting(
  page: Page,
  { save = true, during = '' }: { save?: boolean; during?: string } = {},
) {
  await open(page);
  if (!save)
    await page.evaluate(() => window.historyTest.setAfterSessionKeep('off'));
  await notes(page).fill(OWN);
  await page.locator('.focus-disclosure > summary').press('Enter');
  await focus(page).fill(OWN_FOCUS);
  await notes(page).focus();
  await page.locator('.calendar-event-row', { hasText: NORTHWIND }).click();
  await expect(notes(page)).toHaveValue('');
  await notes(page).fill(MEETING);
  await focus(page).fill(MEETING_FOCUS);
  await notes(page).focus();
  await start(page).click();
  await running(page);
  if (during) await notes(page).fill(during);
  await end(page);
  await expect(start(page)).toBeEnabled();
  if (save)
    await expect(page.locator('.session-badge.is-saved')).toHaveText('Saved');
}

test('the next Start shows the person’s own notes and focus, and a key adds to them', async ({
  page,
}) => {
  await endMeeting(page);
  await start(page).click();
  await running(page);
  await expect(notes(page)).toHaveValue(OWN);
  await expect(focus(page)).toHaveValue(OWN_FOCUS);
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  await expect(page.getByText(/not saved/i)).toHaveCount(0);
  await notes(page).press('ControlOrMeta+End');
  await notes(page).pressSequentially(' More.');
  await expect
    .poll(() => native(page))
    .toEqual({ notes: `${OWN} More.`, focus: [OWN_FOCUS] });
});

test('a session started from the companion shows them too', async ({
  page,
}) => {
  await endMeeting(page);
  await page.evaluate(() => window.captureTest.startElsewhere());
  await running(page);
  await expect(notes(page)).toHaveValue(OWN);
  await expect(focus(page)).toHaveValue(OWN_FOCUS);
});

test('Notes and Focus are read-only while that Start is pending, and free if it is cancelled', async ({
  page,
}) => {
  await endMeeting(page);
  await page.evaluate(() => window.captureTest.holdStart());
  await start(page).click();
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  await expect(focus(page)).toHaveJSProperty('readOnly', true);
  await expect(notes(page)).toHaveAccessibleDescription(
    'Read-only while the session starts.',
  );
  await notes(page).focus();
  await page.keyboard.type('late');
  await page.getByRole('button', { name: 'Cancel start' }).click();
  await page.evaluate(() => window.captureTest.releaseStart());
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  await expect(notes(page)).toHaveValue(MEETING);
  // Nothing typed meanwhile reaches the next session either.
  await page.waitForTimeout(650);
  await page.evaluate(() => window.captureTest.holdStart());
  await start(page).click();
  await notes(page).focus();
  await page.keyboard.type('late');
  await page.evaluate(() => window.captureTest.releaseStart());
  await running(page);
  await expect(notes(page)).toHaveValue(OWN);
  expect((await native(page)).notes).toBe(OWN);
  await expect(notes(page)).toBeFocused();
});

test('a Start that carries the text on does not hold the fields', async ({
  page,
}) => {
  await endMeeting(page);
  await page.evaluate(() => window.captureTest.holdStart());
  await page.getByRole('button', { name: 'Resume this meeting' }).click();
  await expect(
    page.getByRole('button', { name: 'Cancel start' }),
  ).toBeVisible();
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  await page.evaluate(() => window.captureTest.releaseStart());
  await running(page);
  await expect(notes(page)).toHaveValue(MEETING);
});

test('a line added after the meeting was saved goes into its saved meeting', async ({
  page,
}) => {
  await endMeeting(page);
  await notes(page).fill(`${MEETING} Ask Priya.`);
  await start(page).click();
  await running(page);
  await expect(notes(page)).toHaveValue(OWN);
  await expect(page.getByText(/not saved\. This/)).toHaveCount(0);
  const saved = await page.evaluate(() => window.historyTest.meetings());
  expect(saved.map((meeting) => meeting.notes)).toEqual([
    `${MEETING} Ask Priya.`,
  ]);
});

test('if that saved meeting was changed since, the line stays on screen, and the notes current now are one click away', async ({
  page,
}) => {
  await endMeeting(page);
  await changeSaved(page);
  await notes(page).fill(`${MEETING} Ask Priya.`);
  await start(page).click();
  await running(page);
  await expect(notes(page)).toHaveValue(`${MEETING} Ask Priya.`);
  await expect(notes(page)).toHaveJSProperty('readOnly', true);
  await expect(notes(page)).toHaveAccessibleDescription(unsaved('notes'));
  await expect(page.locator('.editor-footer-label')).toHaveText('Not saved');
  await expect(
    page.getByRole('status').filter({ hasText: unsaved('notes') }),
  ).toHaveCount(1);
  // Its focus was saved with the meeting, so that field has moved on.
  await expect(focus(page)).toHaveValue(OWN_FOCUS);
  expect((await native(page)).notes).toBe(OWN);
  const axe = await new AxeBuilder({ page }).include('#notes-panel').analyze();
  expect(axe.violations).toEqual([]);
  await page.getByRole('button', { name: 'Show current notes' }).click();
  await expect(notes(page)).toHaveValue(OWN);
  await expect(notes(page)).toBeFocused();
  await page.keyboard.type(' More.');
  await expect
    .poll(async () => (await native(page)).notes)
    .toBe(`${OWN} More.`);
  await expect(page.getByText(unsaved('notes'))).toHaveCount(0);
  const saved = await page.evaluate(() => window.historyTest.meetings());
  expect(saved.map((meeting) => meeting.notes)).toEqual([CHANGED]);
});

test('a key pressed as a session starts by itself never reaches the notes it opens', async ({
  page,
}) => {
  await endMeeting(page);
  await page.evaluate(() => window.captureTest.holdNotes());
  await notes(page).fill(`${MEETING} Late.`);
  await page.evaluate(() => window.captureTest.startElsewhere());
  await running(page);
  await expect(notes(page)).toHaveValue(`${MEETING} Late.`);
  await expect(notes(page)).toHaveAccessibleDescription(unsaved('notes'));
  await page.evaluate(() => window.captureTest.releaseNotes());
  await expect
    .poll(() => page.evaluate(() => window.captureTest.refusedSaves()))
    .toBe(1);
  expect((await native(page)).notes).toBe(OWN);
  await page.getByRole('button', { name: 'Show current notes' }).click();
  await page.keyboard.type(' More.');
  await expect
    .poll(async () => (await native(page)).notes)
    .toBe(`${OWN} More.`);
  await expect(page.getByText('Other notes are open now.')).toHaveCount(0);
});

test('nor does Focus submitted then, and its late answer changes nothing', async ({
  page,
}) => {
  await endMeeting(page);
  await page.evaluate(() => window.focusTest.hold());
  await focus(page).fill('Review the printing budget');
  await notes(page).focus();
  await page.evaluate(() => window.captureTest.startElsewhere());
  await running(page);
  await expect(focus(page)).toHaveValue('Review the printing budget');
  await page.evaluate(() => window.focusTest.release());
  await page.getByRole('button', { name: 'Show current focus' }).click();
  await expect(focus(page)).toHaveValue(OWN_FOCUS);
  await expect(page.locator('#meeting-focus-error')).toHaveCount(0);
  expect((await native(page)).focus).toEqual([OWN_FOCUS]);
  // The same words are saved when they are meant for this text.
  await focus(page).fill('Review the printing budget');
  await notes(page).focus();
  await expect
    .poll(async () => (await native(page)).focus)
    .toEqual(['Review the printing budget']);
});

test('Focus lines that were refused stay when another meeting opens', async ({
  page,
}) => {
  await open(page);
  const row = (title: string) =>
    page.locator('.calendar-event-row', { hasText: title });
  await row(NORTHWIND).click();
  await page.locator('.focus-disclosure > summary').press('Enter');
  await focus(page).fill('budget');
  await notes(page).focus();
  await expect(page.locator('#meeting-focus-error')).toBeVisible();
  await row(OTHER).click();
  await expect(focus(page)).toHaveValue('budget');
  await expect(focus(page)).toHaveJSProperty('readOnly', true);
  await expect(page.locator('#focus-unsaved')).toHaveText(
    `This focus is from ${NORTHWIND} and was not saved. The notebook has its own focus.`,
  );
  await page.getByRole('button', { name: 'Show current focus' }).click();
  await expect(focus(page)).toHaveValue('');
  // The heading, notes and saves are all the other meeting's.
  await notes(page).fill('Fictional review note.');
  await row(NORTHWIND).click();
  await expect(notes(page)).toHaveValue('');
  await expect(page.locator('#focus-unsaved')).toHaveCount(0);
});

test('typing while a prepared meeting’s Start is pending, and just after, stays', async ({
  page,
}) => {
  await open(page);
  await page.locator('.calendar-event-row', { hasText: NORTHWIND }).click();
  await notes(page).fill(MEETING);
  await page.evaluate(() => window.captureTest.holdStart());
  await start(page).click();
  await notes(page).press('ControlOrMeta+End');
  await page.keyboard.type(' During.');
  await page.evaluate(() => window.captureTest.releaseStart());
  await page.keyboard.type(' After.');
  await running(page);
  await page.keyboard.type(' Later.');
  await expect(notes(page)).toHaveValue(`${MEETING} During. After. Later.`);
  await expect
    .poll(async () => (await native(page)).notes)
    .toBe(`${MEETING} During. After. Later.`);
});

test('unsaved text of two meetings keeps each one’s name, and deleting one leaves the other', async ({
  page,
}) => {
  await endMeeting(page);
  await changeSaved(page);
  await notes(page).fill(`${MEETING} Ask Priya.`);
  const first = await page.evaluate(() => window.historyTest.meetings()[0].id);
  await start(page).click();
  await running(page);
  await end(page);
  // Its notes stay up while another prepared meeting runs and loses its focus.
  await page.getByRole('button', { name: 'Notebook' }).first().click();
  await page.locator('.calendar-event-row', { hasText: OTHER }).click();
  await expect(
    page.getByRole('textbox', { name: 'Meeting title' }),
  ).toHaveValue(OTHER);
  await start(page).click();
  await running(page);
  await end(page);
  await focus(page).fill('Review the printing budget');
  await notes(page).focus();
  await start(page).click();
  await running(page);
  await expect(page.locator('#notes-unsaved')).toContainText(NORTHWIND);
  await expect(page.locator('#focus-unsaved')).toContainText(OTHER);
  await end(page);
  await deleteMeeting(page, first);
  await expect(page.locator('#notes-unsaved')).toHaveCount(0);
  // Returning home had cleared the person's own notes.
  await expect(notes(page)).toHaveValue('');
  await expect(focus(page)).toHaveValue('Review the printing budget');
});

test('Copy text copies the unsaved notes', async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'clipboard', {
      value: {
        writeText: async (text: string) => Object.assign(window, { text }),
      },
    });
  });
  await endMeeting(page, { save: false, during: `${MEETING} Ask Priya.` });
  await start(page).click();
  await running(page);
  await page.getByRole('button', { name: 'Copy text' }).click();
  await expect(page.getByText('Copied to clipboard.')).toBeVisible();
  expect(
    await page.evaluate(() => (window as unknown as { text: string }).text),
  ).toBe(`${MEETING} Ask Priya.`);
});

test('if copying is refused, the unsaved text itself is selected', async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'clipboard', { value: undefined });
  });
  await endMeeting(page, { save: false, during: `${MEETING} Ask Priya.` });
  await start(page).click();
  await running(page);
  await page.getByRole('button', { name: 'Copy text' }).click();
  await expect(
    page.getByText(
      'Copying is blocked here. The text is selected, so you can copy it yourself.',
    ),
  ).toBeVisible();
  await expect(notes(page)).toBeFocused();
  expect(
    await notes(page).evaluate((field) => {
      const { value, selectionStart, selectionEnd } =
        field as HTMLTextAreaElement;
      return value.slice(selectionStart, selectionEnd);
    }),
  ).toBe(`${MEETING} Ask Priya.`);
});

test('when both fields are unsaved, both are announced', async ({ page }) => {
  await endMeeting(page);
  await changeSaved(page);
  await notes(page).fill(`${MEETING} Ask Priya.`);
  await focus(page).fill('Review the printing budget');
  await notes(page).focus();
  await start(page).click();
  await running(page);
  await expect(
    page
      .getByRole('status')
      .filter({ hasText: `${unsaved('notes')} ${unsaved('focus')}` }),
  ).toHaveCount(1);
});

test('a field the person emptied is emptied in the saved meeting', async ({
  page,
}) => {
  await endMeeting(page);
  await notes(page).fill('');
  await start(page).click();
  await running(page);
  await expect(notes(page)).toHaveValue(OWN);
  const saved = await page.evaluate(() => window.historyTest.meetings());
  expect(saved.map((meeting) => meeting.notes)).toEqual(['']);
});

test('a held, unsaved or refused field never saves itself as empty', async ({
  page,
}) => {
  await endMeeting(page);
  // Refused lines leave the stored focus alone.
  await focus(page).fill('budget');
  await notes(page).focus();
  await expect(page.locator('#meeting-focus-error')).toBeVisible();
  await page.evaluate(() => window.captureTest.holdStart());
  await start(page).click();
  await focus(page).focus();
  await notes(page).focus();
  await page.evaluate(() => window.captureTest.releaseStart());
  await running(page);
  await expect(focus(page)).toHaveValue('budget');
  await focus(page).focus();
  await notes(page).focus();
  const sent = await page.evaluate(() => window.focusTest.submissions);
  expect(sent.filter((lines) => lines.length === 0)).toEqual([]);
  const saved = await page.evaluate(() => window.historyTest.meetings());
  expect(saved.map((meeting) => meeting.notes)).toEqual([MEETING]);
  expect(await native(page)).toEqual({ notes: OWN, focus: [OWN_FOCUS] });
});

for (const all of [false, true])
  test(`deleting the ended meeting${all ? ' with all others' : ''} brings the person’s own notes back`, async ({
    page,
  }) => {
    await endMeeting(page);
    const saved = await page.evaluate(
      () => window.historyTest.meetings()[0].id,
    );
    await deleteMeeting(page, all ? null : saved);
    await expect(notes(page)).toHaveValue(OWN);
    await expect(focus(page)).toHaveValue(OWN_FOCUS);
    await notes(page).press('ControlOrMeta+End');
    await page.keyboard.type(' More.');
    await expect
      .poll(async () => (await native(page)).notes)
      .toBe(`${OWN} More.`);
  });

test('refused Focus lines stay on returning home, and Delete all takes them away', async ({
  page,
}) => {
  await endMeeting(page);
  await focus(page).fill('budget');
  await notes(page).focus();
  await expect(page.locator('#meeting-focus-error')).toBeVisible();
  await page.getByRole('button', { name: 'Notebook' }).first().click();
  const kept = `This focus is from ${NORTHWIND} and was not saved. The notebook has its own focus.`;
  await expect(
    page
      .getByRole('status')
      .filter({ hasText: `Returned to Notebook home. ${kept}` }),
  ).toHaveCount(1);
  await expect(focus(page)).toHaveValue('budget');
  await expect(page.locator('#focus-unsaved')).toHaveText(kept);
  await expect(notes(page)).toHaveValue(OWN);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Meetings & storage', exact: true })
    .click();
  await page.getByRole('button', { name: 'Delete all meetings…' }).click();
  await page
    .getByRole('button', { name: 'Delete all meetings', exact: true })
    .click();
  await expect(page.getByText('All saved meetings deleted.')).toBeVisible();
  await page.getByRole('button', { name: 'Notebook' }).first().click();
  await expect(focus(page)).toHaveValue(OWN_FOCUS);
  await expect(page.locator('#focus-unsaved')).toHaveCount(0);
  await expect(notes(page)).toHaveValue(OWN);
});

test('deleting the meeting refused Focus lines are from takes them off after returning home, and deleting another does not', async ({
  page,
}) => {
  await endMeeting(page);
  await page.evaluate(() =>
    window.historyTest.add({
      ...window.historyTest.meetings()[0],
      title: 'Fictional orchard walk',
    }),
  );
  await focus(page).fill('budget');
  await notes(page).focus();
  await expect(page.locator('#meeting-focus-error')).toBeVisible();
  await page.getByRole('button', { name: 'Notebook' }).first().click();
  await expect(page.locator('#focus-unsaved')).toContainText(NORTHWIND);
  for (const [title, left] of [
    ['Fictional orchard walk', 1],
    [NORTHWIND, 0],
  ] as const) {
    await page.getByRole('button', { name: 'Meetings', exact: true }).click();
    await page.getByRole('button', { name: new RegExp(`^${title}`) }).click();
    await page.getByRole('button', { name: 'Delete meeting…' }).click();
    await page
      .getByRole('button', { name: 'Delete meeting', exact: true })
      .click();
    await expect(page.getByText(`Deleted “${title}”.`)).toBeVisible();
    await page.getByRole('button', { name: 'Notebook' }).first().click();
    await expect(page.locator('#focus-unsaved')).toHaveCount(left);
  }
  await expect(focus(page)).toHaveValue(OWN_FOCUS);
});

/** A meeting with nothing prepared, stopped before anything was heard. */
async function emptySession(page: Page, typedFocus = '') {
  await open(page);
  await notes(page).fill(OWN);
  await page.locator('.focus-disclosure > summary').press('Enter');
  await focus(page).fill(OWN_FOCUS);
  await notes(page).focus();
  await page.locator('.calendar-event-row', { hasText: NORTHWIND }).click();
  await expect(notes(page)).toHaveValue('');
  await start(page).click();
  await running(page);
  if (typedFocus) {
    await focus(page).fill(typedFocus);
    await notes(page).focus();
    await expect
      .poll(async () => (await native(page)).focus)
      .toEqual([typedFocus]);
  }
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .click();
  await page.getByRole('button', { name: 'End and save', exact: true }).click();
  await expect(start(page)).toBeEnabled();
}

test('after a session that heard nothing, the person’s own notes are back and choosing another meeting keeps them', async ({
  page,
}) => {
  await emptySession(page);
  await expect(notes(page)).toHaveValue(OWN);
  await expect(focus(page)).toHaveValue(OWN_FOCUS);
  await expect(page.getByText(/not saved\. The/)).toHaveCount(0);
  await page.locator('.calendar-event-row', { hasText: OTHER }).click();
  await expect(notes(page)).toHaveValue('');
  await page.getByRole('button', { name: 'Unselect' }).first().click();
  await expect(notes(page)).toHaveValue(OWN);
  await notes(page).fill(`${OWN} More.`);
  await start(page).click();
  await running(page);
  await expect(notes(page)).toHaveValue(`${OWN} More.`);
  await expect(notes(page)).toHaveJSProperty('readOnly', false);
  expect((await native(page)).notes).toBe(`${OWN} More.`);
});

test('Focus typed in a session that heard nothing stays on screen', async ({
  page,
}) => {
  await emptySession(page, MEETING_FOCUS);
  await expect(notes(page)).toHaveValue(OWN);
  await expect(focus(page)).toHaveValue(MEETING_FOCUS);
  await expect(page.locator('#focus-unsaved')).toHaveText(
    `This focus is from ${NORTHWIND} and was not saved. The notebook has its own focus.`,
  );
  await expect(
    page.getByRole('status').filter({
      hasText: /^Live session ended\. .* The notebook has its own focus\.$/,
    }),
  ).toHaveCount(1);
  await page.getByRole('button', { name: 'Show current focus' }).click();
  await expect(focus(page)).toHaveValue(OWN_FOCUS);
});

for (const [meetingNotes, discard] of [
  [undefined, 'Discard changes'],
  ['draft', 'Discard & return home'],
  ['writing', 'Discard & return home'],
] as const) {
  test(`a refused update says what can be done there – meeting notes ${meetingNotes ?? 'settled'}`, async ({
    page,
  }) => {
    await endMeeting(page);
    await changeSaved(page);
    await notes(page).fill(`${MEETING} Ask Priya.`);
    if (meetingNotes)
      await page.evaluate(
        (phase) => window.liveTest.publish({ meetingNotes: phase }),
        meetingNotes,
      );
    await page.getByRole('button', { name: 'Update saved meeting' }).click();
    // It names no button: the one there depends on the meeting notes.
    await expect(
      page.getByRole('alert').filter({ hasText: 'Copy your text from here' }),
    ).toHaveText(
      'The saved meeting has been changed since, so it was left as it is. Copy your text from here to keep it, or return to Notebook and discard your changes.',
    );
    await expect(notes(page)).toHaveValue(`${MEETING} Ask Priya.`);
    await page.getByRole('button', { name: 'Notebook' }).first().click();
    await page.getByRole('button', { name: discard, exact: true }).click();
    await expect(notes(page)).toHaveValue(OWN);
    expect(
      await page.evaluate(() => window.historyTest.meetings()[0].notes),
    ).toBe(CHANGED);
  });
}

test('focus stored nowhere stays in its own field', async ({ page }) => {
  await endMeeting(page);
  await changeSaved(page);
  await focus(page).fill(`${MEETING_FOCUS}\nReview the printing budget`);
  await notes(page).focus();
  await start(page).click();
  await running(page);
  await expect(notes(page)).toHaveValue(OWN);
  await expect(focus(page)).toHaveValue(
    `${MEETING_FOCUS}\nReview the printing budget`,
  );
  await expect(focus(page)).toHaveJSProperty('readOnly', true);
  await expect(page.locator('#focus-unsaved')).toHaveText(unsaved('focus'));
  expect((await native(page)).focus).toEqual([OWN_FOCUS]);
  await page.getByRole('button', { name: 'Show current focus' }).click();
  await expect(focus(page)).toHaveValue(OWN_FOCUS);
  await expect(focus(page)).toBeFocused();
});

test('with Don’t keep, notes still stored in the preparation are not called unsaved', async ({
  page,
}) => {
  await endMeeting(page, { save: false });
  await start(page).click();
  await running(page);
  await expect(notes(page)).toHaveValue(OWN);
  await expect(page.getByText(/not saved\. This/)).toHaveCount(0);
});

for (const all of [false, true])
  test(`deleting ${all ? 'every meeting' : 'the meeting'} takes its unsaved text off the screen`, async ({
    page,
  }) => {
    await endMeeting(page);
    await changeSaved(page);
    await notes(page).fill(`${MEETING} Ask Priya.`);
    const saved = await page.evaluate(
      () => window.historyTest.meetings()[0].id,
    );
    await start(page).click();
    await running(page);
    await end(page);
    await expect(notes(page)).toHaveValue(`${MEETING} Ask Priya.`);
    await deleteMeeting(page, all ? null : saved);
    await expect(notes(page)).not.toHaveValue(`${MEETING} Ask Priya.`);
    await expect(page.getByText(unsaved('notes'))).toHaveCount(0);
  });
