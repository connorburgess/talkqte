// Focus lines are saved with a meeting: read-only in Meetings, beside the
// notes in its Markdown, absent from older meetings, and moved out of a
// prepared calendar meeting once the saved meeting holds them. Fictional
// fixtures only: no calendar account, microphone, provider or network.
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

test('a saved meeting shows its focus read-only and exports it under its notes; an older meeting shows none', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => {
    window.historyTest.add({
      title: 'Fictional rota review',
      startedAtMs: Date.UTC(2026, 10, 30, 10),
      durationMs: 900_000,
      sources: 'microphone',
      transcript: [{ atMs: 1_500, text: 'Fictional: the rota is full.' }],
      notes: 'Fictional: thank the volunteers.',
      focus: ['Agree the weekend rota', 'Seed order owner'],
      cues: [],
    });
    window.historyTest.add({
      title: 'Fictional older meeting',
      startedAtMs: Date.UTC(2026, 10, 2, 10),
      durationMs: 600_000,
      sources: 'microphone',
      transcript: [{ atMs: 1_000, text: 'Hello.' }],
      notes: '',
      cues: [],
    });
  });
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('button', { name: /^Fictional rota review/ }).click();

  const focus = page.getByRole('region', { name: 'Focus' });
  await expect(focus.getByRole('listitem')).toHaveText([
    'Agree the weekend rota',
    'Seed order owner',
  ]);
  // Read-only: nothing to type into.
  await expect(focus.getByRole('textbox')).toHaveCount(0);

  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  const dialog = page.getByRole('dialog', { name: 'Review your export' });
  const preview = (await dialog.locator('pre').textContent()) ?? '';
  expect(preview).toMatch(
    /## Notes\n\nFictional: thank the volunteers\.\n\n## Focus\n\n- Agree the weekend rota\n- Seed order owner/,
  );
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);

  await page.getByRole('button', { name: 'Back to meetings' }).click();
  await page.getByRole('button', { name: /^Fictional older meeting/ }).click();
  await expect(
    page.getByRole('heading', { name: 'Fictional older meeting', level: 1 }),
  ).toBeVisible();
  await expect(page.getByRole('region', { name: 'Focus' })).toHaveCount(0);
});

test('a prepared meeting’s focus is saved with its meeting, then leaves the preparation', async ({
  page,
}) => {
  await open(page);
  const title = 'Northwind Q4 launch readiness';
  await page.locator('.calendar-event-row', { hasText: title }).click();
  await page.locator('.focus-disclosure > summary').click();
  const focusField = page.getByLabel('Focus · optional', { exact: true });
  await focusField.fill('Northwind launch checklist owner');
  await focusField.blur();
  await expect
    .poll(() =>
      page.evaluate(() =>
        Object.values(window.preparedTest.entries()).map((e) => e.focus),
      ),
    )
    .toEqual([['Northwind launch checklist owner']]);

  // The keep card says focus is saved with the meeting.
  await page
    .getByRole('group', { name: `Preparing ${title}` })
    .getByRole('button', { name: 'Start live session' })
    .click();
  await page.evaluate(() =>
    window.liveTest.publish({ live: true, status: 'running', cue: null }),
  );
  await page.evaluate(() =>
    window.liveTest.publish({
      status: 'ended',
      elapsedMs: 600_000,
      meetingTitle: 'Northwind Q4 launch readiness',
      focus: ['Northwind launch checklist owner'],
      transcript: [
        { id: 't1-0-0', atMs: 5_000, speaker: 'You', text: 'Fictional line.' },
      ],
      cue: null,
    }),
  );
  await expect(page.locator('.session-badge.is-saved')).toHaveText('Saved');
  await expect(page.locator('.keep-history.is-kept')).toHaveCount(0);
  const saved = await page.evaluate(() => window.historyTest.meetings());
  expect(saved[0].focus).toEqual(['Northwind launch checklist owner']);
  await expect
    .poll(() =>
      page.evaluate(() => Object.keys(window.preparedTest.entries()).length),
    )
    .toBe(0);
});
