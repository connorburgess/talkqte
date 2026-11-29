import AxeBuilder from '@axe-core/playwright';
import { test, expect, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const original = '## Decisions\n\n- Check the fictional seed order.';
async function setup(page: Page) {
  await standIn(page);
  await page.evaluate((meetingNotes) => {
    for (const title of ['Garden review', 'Orchard review'])
      window.historyTest.add({
        title,
        startedAtMs: 1_700_000_000_000,
        durationMs: 60_000,
        sources: 'microphone',
        notes: 'Bring labels.',
        meetingNotes,
        cues: [],
        transcript: [{ atMs: 1000, text: 'Check the seed order.' }],
      });
  }, original);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('button', { name: /^Garden review/ }).click();
}
const section = (page: Page) =>
  page.getByRole('region', { name: 'Meeting notes', exact: true });
async function edit(page: Page, text = 'Local correction: check labels too.') {
  await section(page)
    .getByRole('button', { name: 'Edit meeting notes', exact: true })
    .click();
  await page
    .getByRole('textbox', { name: 'Edit saved meeting notes' })
    .fill(text);
}

test('save, reopen and revert preserve original notes and transcript with explicit local provenance', async ({
  page,
}) => {
  await setup(page);
  const before = await page.evaluate(() => window.historyTest.meetings()[0]);
  await edit(page);
  await section(page)
    .getByRole('button', { name: 'Save edit', exact: true })
    .click();
  await expect(
    section(page).getByText('Showing your local edit.'),
  ).toBeVisible();
  await expect(section(page).getByRole('heading')).toBeFocused();
  const after = await page.evaluate(() => window.historyTest.meetings()[0]);
  expect(after.meetingNotes).toBe(original);
  expect(after.transcript).toEqual(before.transcript);
  expect(after.revision).toBe(before.revision + 1);
  await section(page).getByText('Original kept notes', { exact: true }).click();
  await expect(section(page).locator('details pre')).toHaveText(original);
  await page
    .getByRole('button', { name: 'Back to meetings', exact: true })
    .click();
  await page.getByRole('button', { name: /^Garden review/ }).click();
  await section(page).getByRole('button', { name: 'Revert edit…' }).click();
  await expect(
    section(page).getByRole('button', {
      name: 'Revert to original',
      exact: true,
    }),
  ).toBeFocused();
  await section(page)
    .getByRole('button', { name: 'Keep edit', exact: true })
    .click();
  await expect(
    section(page).getByText('Showing your local edit.'),
  ).toBeVisible();
  await section(page).getByRole('button', { name: 'Revert edit…' }).click();
  await section(page)
    .getByRole('button', { name: 'Revert to original', exact: true })
    .click();
  await expect(section(page).getByText('Showing your local edit.')).toHaveCount(
    0,
  );
  await expect(section(page).locator(':scope > pre')).toHaveText(original);
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0]))
      .meetingNotesEdit,
  ).toBeUndefined();
});

test('failed save retains draft and provides recovery without repeat sends', async ({
  page,
}) => {
  await setup(page);
  await edit(page);
  await page.evaluate(() =>
    window.historyTest.failNext('Fictional disk failure. Reopen to check.'),
  );
  await section(page)
    .getByRole('button', { name: 'Save edit', exact: true })
    .click();
  await expect(section(page).getByRole('alert')).toContainText(
    'Fictional disk failure',
  );
  await expect(section(page).getByRole('alert')).toBeFocused();
  await expect(
    page.getByRole('textbox', { name: 'Edit saved meeting notes' }),
  ).toHaveValue('Local correction: check labels too.');
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0]))
      .meetingNotesEdit,
  ).toBeUndefined();
  expect(
    await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (c) => c.command === 'edit_kept_meeting_notes',
        ).length,
    ),
  ).toBe(1);
});

test('a held edit cannot overwrite a newer renamed revision', async ({
  page,
}) => {
  await setup(page);
  await edit(page);
  await page.evaluate(() => window.historyTest.holdNextEdit());
  await section(page)
    .getByRole('button', { name: 'Save edit', exact: true })
    .click();
  // The same native command boundary sees a concurrent revision, not a stale React object.
  await page.evaluate(async () => {
    const { invoke } = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (
            command: string,
            args: Record<string, unknown>,
          ) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const meeting = window.historyTest.meetings()[0];
    await invoke('rename_kept_meeting', {
      id: meeting.id,
      title: 'Garden updated elsewhere',
    });
    window.historyTest.releaseEdit();
  });
  await expect(section(page).getByRole('alert')).toContainText(
    'This meeting changed',
  );
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0]))
      .meetingNotesEdit,
  ).toBeUndefined();
});

test('navigation during held save cannot display its result in another meeting', async ({
  page,
}) => {
  await setup(page);
  await edit(page);
  await page.evaluate(() => window.historyTest.holdNextEdit());
  await section(page)
    .getByRole('button', { name: 'Save edit', exact: true })
    .click();
  await page
    .getByRole('button', { name: 'Back to meetings', exact: true })
    .click();
  await page.getByRole('button', { name: /^Orchard review/ }).click();
  await page.evaluate(() => window.historyTest.releaseEdit());
  await expect(section(page).locator(':scope > pre')).toHaveText(original);
  await expect(
    page.getByText('Meeting notes saved locally.', { exact: true }),
  ).toHaveCount(0);
});

test('deletion while held fails closed without recreating the meeting', async ({
  page,
}) => {
  await setup(page);
  await edit(page);
  await page.evaluate(() => window.historyTest.holdNextEdit());
  await section(page)
    .getByRole('button', { name: 'Save edit', exact: true })
    .click();
  await page.evaluate(async () => {
    const { invoke } = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (
            command: string,
            args: Record<string, unknown>,
          ) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    await invoke('delete_kept_meeting', {
      id: window.historyTest.meetings()[0].id,
    });
    window.historyTest.releaseEdit();
  });
  await expect(section(page)).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: /^Orchard review/ }),
  ).toBeVisible();
  await expect(
    page.getByText('Meeting notes saved locally.', { exact: true }),
  ).toHaveCount(0);
  expect(
    await page.evaluate(() =>
      window.historyTest.meetings().map((m) => m.title),
    ),
  ).toEqual(['Orchard review']);
});

test('unicode character bound and control rejection do not silently shorten or send', async ({
  page,
}) => {
  await setup(page);
  await edit(page, '🌱'.repeat(40_000));
  await expect(
    section(page).getByRole('button', { name: 'Save edit', exact: true }),
  ).toBeEnabled();
  await page
    .getByRole('textbox', { name: 'Edit saved meeting notes' })
    .fill('🌱'.repeat(40_001));
  await expect(
    section(page).getByRole('button', { name: 'Save edit', exact: true }),
  ).toBeDisabled();
  await page
    .getByRole('textbox', { name: 'Edit saved meeting notes' })
    .fill('Control\u0001');
  await expect(
    section(page).getByRole('button', { name: 'Save edit', exact: true }),
  ).toBeDisabled();
  expect(
    await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (c) => c.command === 'edit_kept_meeting_notes',
        ).length,
    ),
  ).toBe(0);
});

test('narrow editor, cancel and original disclosure remain accessible without overflow', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await setup(page);
  await edit(page);
  await expect(
    page.getByRole('textbox', { name: 'Edit saved meeting notes' }),
  ).toBeFocused();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
  expect(
    (await new AxeBuilder({ page }).include('.saved-meeting-notes').analyze())
      .violations,
  ).toEqual([]);
  await section(page).getByRole('button', { name: 'Cancel edit' }).click();
  await expect(
    section(page).getByRole('button', {
      name: 'Edit meeting notes',
      exact: true,
    }),
  ).toBeFocused();
  await expect(section(page).locator(':scope > pre')).toHaveText(original);
});
