// Notes and focus belong to the selected calendar meeting: saved for it
// (fixture stand-in for prepared_meetings.rs), restored when it is selected
// again, carried into its session and saved meeting, and dropped only once
// that saved meeting holds them. The free working copy is set aside, never
// lost. Fictional fixtures only: no calendar account, microphone, provider
// or network request.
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
const savedNotes = (page: Page) =>
  page.evaluate(() =>
    Object.values(window.preparedTest.entries()).map((e) => e.notes),
  );

test('notes typed while a meeting is selected are kept for it, restored on reselect, and the free copy comes back', async ({
  page,
}) => {
  await open(page);
  await notes(page).fill('Fictional free working note.');

  await row(page, NORTHWIND).click();
  await expect(notes(page)).toHaveValue('');
  await expect(page.locator('.editor-footer-label')).toHaveText(
    'Kept for this meeting',
  );
  await expect(page.locator('.notebook-footer')).toContainText(
    'stay on this Mac until its session is saved to Meetings',
  );
  await notes(page).fill('Fictional: ask who owns the launch checklist.');
  await expect
    .poll(() => savedNotes(page))
    .toEqual(['Fictional: ask who owns the launch checklist.']);

  // Another meeting starts empty; the first keeps its notes.
  await row(page, SOLSTICE).click();
  await expect(notes(page)).toHaveValue('');
  // A quiet marker: "Prepared" now means something is saved.
  await expect(row(page, NORTHWIND)).toContainText('Prepared');
  await expect(row(page, SOLSTICE)).not.toContainText('Prepared');

  await row(page, NORTHWIND).click();
  await expect(notes(page)).toHaveValue(
    'Fictional: ask who owns the launch checklist.',
  );

  // Unselect brings back the free working copy, untouched.
  await page
    .getByRole('group', { name: `Preparing ${NORTHWIND}` })
    .getByRole('button', { name: 'Unselect' })
    .click();
  await expect(notes(page)).toHaveValue('Fictional free working note.');
  await expect(page.locator('.editor-footer-label')).toHaveText('Working copy');
  await expect(row(page, NORTHWIND)).toContainText('Prepared');

  // Ad-hoc session also unselects, and renaming does not.
  await row(page, NORTHWIND).click();
  await page.getByLabel(/Meeting title/).fill('Fictional renamed check-in');
  await expect(notes(page)).toHaveValue(
    'Fictional: ask who owns the launch checklist.',
  );
  await page.getByRole('button', { name: 'Ad-hoc session' }).click();
  await expect(notes(page)).toHaveValue('Fictional free working note.');
});

test('a prepared meeting’s notes go into its session and saved meeting before the preparation drops them', async ({
  page,
}) => {
  await open(page);
  await row(page, NORTHWIND).click();
  await notes(page).fill('Fictional: confirm the launch date.');
  await expect
    .poll(() => savedNotes(page))
    .toEqual(['Fictional: confirm the launch date.']);

  await page
    .getByRole('group', { name: `Preparing ${NORTHWIND}` })
    .getByRole('button', { name: 'Start live session' })
    .click();
  await expect
    .poll(() => page.evaluate(() => window.captureTest.liveStarts))
    .toEqual([{ title: NORTHWIND }]);
  // Running: the preparation is still there while nothing is saved.
  await page.evaluate(() =>
    window.liveTest.publish({ live: true, status: 'running', cue: null }),
  );
  await expect(notes(page)).toHaveValue('Fictional: confirm the launch date.');
  expect(await savedNotes(page)).toEqual([
    'Fictional: confirm the launch date.',
  ]);

  await page.evaluate(() =>
    window.liveTest.publish({
      status: 'ended',
      elapsedMs: 600_000,
      meetingTitle: 'Northwind Q4 launch readiness',
      transcript: [
        {
          id: 't1-0-0',
          atMs: 5_000,
          speaker: 'You',
          text: 'Fictional: the launch date is the ninth.',
        },
      ],
      cue: null,
    }),
  );
  await expect(page.locator('.session-badge.is-saved')).toHaveText('Saved');
  await expect(page.locator('.keep-history.is-kept')).toHaveCount(0);
  // Order: the saved meeting held the notes when the preparation dropped them.
  const drops = await page.evaluate(() => window.preparedTest.drops());
  expect(drops).toHaveLength(1);
  expect(drops[0].savedNotes).toContain('Fictional: confirm the launch date.');
  const kept = await page.evaluate(() => window.historyTest.meetings());
  expect(kept[0].notes).toContain('Fictional: confirm the launch date.');
  expect(await savedNotes(page)).toEqual([]);
});

test('notes deleted during the meeting are not in the saved meeting, so the preparation keeps them', async ({
  page,
}) => {
  await open(page);
  await row(page, SOLSTICE).click();
  await notes(page).fill('Fictional: ask about the partner review.');
  await expect.poll(() => savedNotes(page)).toHaveLength(1);
  await page
    .getByRole('group', { name: `Preparing ${SOLSTICE}` })
    .getByRole('button', { name: 'Start live session' })
    .click();
  await page.evaluate(() =>
    window.liveTest.publish({ live: true, status: 'running', cue: null }),
  );
  await notes(page).fill('');
  await page.evaluate(() =>
    window.liveTest.publish({
      status: 'ended',
      elapsedMs: 600_000,
      transcript: [
        { id: 't1-0-0', atMs: 5_000, speaker: 'You', text: 'Fictional line.' },
      ],
      cue: null,
    }),
  );
  await expect(page.locator('.session-badge.is-saved')).toHaveText('Saved');
  expect(await savedNotes(page)).toEqual([
    'Fictional: ask about the partner review.',
  ]);
});

test('Delete all saved meetings clears every preparation', async ({ page }) => {
  await open(page);
  await row(page, NORTHWIND).click();
  await notes(page).fill('Fictional prepared note.');
  await expect.poll(() => savedNotes(page)).toHaveLength(1);
  await page
    .getByRole('group', { name: `Preparing ${NORTHWIND}` })
    .getByRole('button', { name: 'Unselect' })
    .click();
  await page.evaluate(() =>
    window.historyTest.add({
      title: 'Fictional older meeting',
      startedAtMs: Date.UTC(2026, 10, 2, 9),
      durationMs: 600_000,
      sources: 'microphone',
      transcript: [{ atMs: 1_000, text: 'Hello.' }],
      notes: '',
      cues: [],
    }),
  );
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Meetings & storage', exact: true })
    .click();
  await page
    .getByRole('button', { name: /^Delete all/ })
    .first()
    .click();
  const confirm = page.getByRole('button', { name: /^Delete all/ }).last();
  await confirm.click();
  await expect.poll(() => savedNotes(page)).toEqual([]);
});

test('earlier saved meetings with the same title are offered for review in Prior context', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => {
    window.historyTest.add({
      title: 'Northwind Q4 launch readiness',
      startedAtMs: Date.UTC(2026, 10, 24, 10),
      durationMs: 1_800_000,
      sources: 'microphone',
      transcript: [{ atMs: 1_000, text: 'Fictional earlier line.' }],
      notes: 'Fictional: last time we agreed the checklist owner.',
      cues: [],
    });
  });
  // Selecting ranks earlier saved meetings by the title, as the native
  // select does.
  await row(page, NORTHWIND).click();
  const panel = page.getByRole('group', { name: `Preparing ${NORTHWIND}` });
  await expect(panel).toContainText(
    'Notes, focus, and session type you set now are kept for this meeting on this Mac.',
  );
  await expect(panel).toContainText(
    'An earlier meeting like this is in Prior context.',
  );
  await panel.getByRole('button', { name: 'Review' }).click();
  await expect(
    page.locator('section.context-panel details.context-disclosure'),
  ).toHaveAttribute('open', '');
});

test('session type, focus, and notes persist per prepared calendar meeting and switch cleanly', async ({
  page,
}) => {
  await open(page);
  await page.locator('.focus-disclosure > summary').click();
  const mode = page.getByRole('combobox', { name: 'Session type' });
  const focusField = page.getByLabel('Focus · optional', { exact: true });

  // Session type and Focus have different storage rules.
  await expect(page.locator('#session-mode-help')).toContainText(
    'Session type stays selected until you quit.',
  );
  await expect(page.locator('#meeting-focus-help')).toContainText(
    'Saved meetings and local recovery files can include these topics.',
  );

  // Set scratch working copy before preparing any meeting.
  await notes(page).fill('Fictional scratch note.');
  await focusField.fill('Fictional scratch focus topic');
  await focusField.blur();
  await mode.selectOption('interview');
  await expect(mode).toHaveValue('interview');

  // Selecting NORTHWIND restores its defaults and shows per-meeting helper copy.
  await row(page, NORTHWIND).click();
  await expect(mode).toHaveValue('meeting');
  await expect(notes(page)).toHaveValue('');
  await expect(focusField).toHaveValue('');
  await expect(page.locator('#session-mode-help')).toContainText(
    'Kept for this meeting on this Mac.',
  );
  await expect(page.locator('#meeting-focus-help')).toContainText(
    'word-matched and kept for this meeting on this Mac.',
  );
  await expect(row(page, NORTHWIND)).not.toContainText('Prepared');

  // Set Interview, Focus, and Notes for NORTHWIND.
  await mode.selectOption('interview');
  await focusField.fill('Northwind checklist owner');
  await focusField.blur();
  await notes(page).fill('Fictional Northwind note.');
  await expect(
    row(page, NORTHWIND).locator('.calendar-prepared-tag'),
  ).toHaveAttribute(
    'title',
    'Notes, focus, and session type saved for this meeting',
  );

  // Switch to SOLSTICE and set ONLY Session type -> Interview.
  await row(page, SOLSTICE).click();
  await expect(mode).toHaveValue('meeting');
  await expect(notes(page)).toHaveValue('');
  await expect(focusField).toHaveValue('');
  await mode.selectOption('interview');
  await expect(
    row(page, SOLSTICE).locator('.calendar-prepared-tag'),
  ).toHaveAttribute('title', 'Session type saved for this meeting');

  // Switch back to NORTHWIND: all three prepared fields restore cleanly.
  await row(page, NORTHWIND).click();
  await expect(mode).toHaveValue('interview');
  await expect(focusField).toHaveValue('Northwind checklist owner');
  await expect(notes(page)).toHaveValue('Fictional Northwind note.');

  // Unselect restores the original scratch working copy and "until you quit" copy.
  await page
    .getByRole('group', { name: `Preparing ${NORTHWIND}` })
    .getByRole('button', { name: 'Unselect' })
    .click();
  await expect(mode).toHaveValue('interview');
  await expect(notes(page)).toHaveValue('Fictional scratch note.');
  await expect(focusField).toHaveValue('Fictional scratch focus topic');
  await expect(page.locator('#session-mode-help')).toContainText(
    'Session type stays selected until you quit.',
  );

  // Switching SOLSTICE back to Meeting removes its empty entry & Prepared badge.
  await row(page, SOLSTICE).click();
  await expect(mode).toHaveValue('interview');
  await mode.selectOption('meeting');
  await expect(row(page, SOLSTICE)).not.toContainText('Prepared');

  // Setting SOLSTICE to Interview, starting, and saving to Meetings clears its prepared mode.
  await mode.selectOption('interview');
  await expect(row(page, SOLSTICE)).toContainText('Prepared');
  await page
    .getByRole('group', { name: `Preparing ${SOLSTICE}` })
    .getByRole('button', { name: 'Start live session' })
    .click();
  await page.evaluate(() =>
    window.liveTest.publish({ live: true, status: 'running', cue: null }),
  );
  await page.evaluate(() =>
    window.liveTest.publish({
      status: 'ended',
      elapsedMs: 600_000,
      meetingTitle: 'Solstice partner architecture review',
      transcript: [
        { id: 't1-0-0', atMs: 5_000, speaker: 'You', text: 'Fictional line.' },
      ],
      cue: null,
    }),
  );
  await expect(page.locator('.session-badge.is-saved')).toHaveText('Saved');
  await expect(page.locator('.session-ended-kept')).toContainText(
    'Solstice partner architecture review',
  );
  await expect
    .poll(() => page.evaluate(() => Object.keys(window.preparedTest.entries())))
    .toHaveLength(1);
});

for (const target of ['notes', 'focus'] as const) {
  test(`last words dictated into an ended meeting’s ${target} are saved there, not in the free draft`, async ({
    page,
  }) => {
    await open(page);
    await notes(page).fill('Fictional free working note.');
    await row(page, NORTHWIND).click();
    await notes(page).fill('Fictional: confirm the launch date.');
    await page
      .getByRole('group', { name: `Preparing ${NORTHWIND}` })
      .getByRole('button', { name: 'Start live session' })
      .click();
    const stop = page.getByRole('button', {
      name: 'Stop live session',
      exact: true,
    });
    await expect(stop).toBeEnabled();
    await page.evaluate(async () => {
      await window.liveTest.publish({
        status: 'ended',
        elapsedMs: 600_000,
        cue: null,
      });
      await window.microphoneTest.send({ status: 'off', canStart: true });
    });
    if (target === 'focus')
      await page.locator('.focus-disclosure > summary').press('Enter');
    await page
      .getByRole('button', {
        name: target === 'notes' ? 'Dictate note' : 'Dictate focus',
      })
      .click();
    await expect(
      page.getByRole('button', { name: 'Stop dictating' }),
    ).toBeVisible();
    await page.evaluate(() =>
      window.dictationTest.lastWords('Bring the garden ladder.'),
    );
    await page
      .getByRole('button', { name: 'Start live session', exact: true })
      .click();
    await expect(stop).toBeEnabled();
    const spoken = 'Bring the garden ladder.';
    const ended = 'Fictional: confirm the launch date.';
    expect(
      (await page.evaluate(() => window.dictationTest.startedFrom())).at(-1),
    ).toEqual(
      target === 'notes'
        ? { notes: `${ended} ${spoken}`, focus: [] }
        : { notes: ended, focus: [spoken] },
    );
    const held = await page.evaluate(() => {
      const { notes, focus } = window.liveTest.session();
      return { notes, focus };
    });
    expect(held).toEqual({ notes: 'Fictional free working note.', focus: [] });
  });
}
