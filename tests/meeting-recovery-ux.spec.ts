import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

const ORIGINAL_SUMMARY =
  '## Summary\n\n- Legal review takes two business days.\n- Priya owns the launch checklist draft by Wednesday.';

async function seedAndOpenMeetings(page: Page) {
  await standIn(page);
  await page.evaluate((summary) => {
    window.historyTest.add({
      title: 'Northwind Q4 launch readiness',
      startedAtMs: Date.UTC(2026, 10, 28, 15, 0),
      durationMs: 28 * 60_000,
      sources: 'both',
      application: 'Fictional Call',
      transcribedBy: 'Deepgram',
      notes: 'Confirm legal review SLA before Friday announcement.',
      meetingNotes: summary,
      meetingNotesEdit: `${summary}\n- Added reminder: confirm staging links.`,
      meetingNotesGeneration: {
        provider: 'Anthropic',
        model: 'claude-sonnet-4-5',
        sourceRevision: 1,
        checkedMarkdown: summary,
        personEdited: true,
      },
      cues: [
        {
          atMs: 248_000,
          kind: 'You could ask',
          question: 'Will the launch checklist draft be ready Wednesday?',
          evidence: 'We should have the draft ready sometime mid-week.',
        },
      ],
      cueOutcomes: {
        registered: true,
        dispatched: 4,
        pending: 0,
        quiet: 2,
        shown: 1,
        resolved: 0,
        withdrawn: 0,
        suppressed: 1,
        stale: 0,
        cancelled: 0,
        errors: 0,
        blocked: 0,
        lastIssue: null,
      },
      transcript: [
        {
          atMs: 12_000,
          label: 'you',
          text: 'Can we commit to Friday for the launch note?',
        },
        {
          atMs: 24_000,
          label: 'them',
          speakerId: 0,
          text: 'Earlier legal said review takes two days.',
        },
      ],
    });
    window.historyTest.add({
      title: 'Harbor onboarding check-in',
      startedAtMs: Date.UTC(2026, 10, 27, 17, 30),
      durationMs: 15 * 60_000,
      sources: 'microphone',
      notes: 'Check sample workspace import.',
      cues: [],
      transcript: [
        {
          atMs: 5_000,
          label: 'you',
          text: 'Let us verify the sample workspace.',
        },
      ],
    });
  }, ORIGINAL_SUMMARY);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
}

test('saved meeting puts Meeting notes ahead of Regenerate and tucks developer diagnostics into collapsed disclosures', async ({
  page,
}) => {
  await seedAndOpenMeetings(page);
  await page
    .getByRole('button', { name: /^Northwind Q4 launch readiness/ })
    .click();

  // Reading hierarchy: Meeting notes renders above Regenerate meeting notes.
  const notesHeading = page.getByRole('heading', {
    name: 'Meeting notes',
    exact: true,
  });
  const regenHeading = page.getByRole('heading', {
    name: 'Regenerate meeting notes',
    exact: true,
  });
  const notesBox = await notesHeading.boundingBox();
  const regenBox = await regenHeading.boundingBox();
  expect(notesBox && regenBox && notesBox.y < regenBox.y).toBe(true);

  // Model/source revision details stay tucked inside collapsed Note details.
  const notesRegion = page.getByRole('region', {
    name: 'Meeting notes',
    exact: true,
  });
  await expect(notesRegion.getByText('claude-sonnet-4-5')).toBeHidden();
  await notesRegion.getByText('Note details', { exact: true }).click();
  await expect(notesRegion.getByText('claude-sonnet-4-5')).toBeVisible();
  await expect(notesRegion.getByText('Source revision')).toBeVisible();

  // Session cue outcomes telemetry stays tucked inside collapsed Meeting diagnostics below Transcript.
  const diagnosticsToggle = page.getByText('Meeting diagnostics', {
    exact: true,
  });
  await expect(
    page.getByRole('region', { name: 'Session cue outcomes' }),
  ).toBeHidden();
  const transcriptBox = await page
    .getByRole('heading', { name: /^Transcript/ })
    .boundingBox();
  const diagBox = await diagnosticsToggle.boundingBox();
  expect(transcriptBox && diagBox && diagBox.y > transcriptBox.y).toBe(true);
  await diagnosticsToggle.click();
  await expect(
    page.getByRole('region', { name: 'Session cue outcomes' }),
  ).toBeVisible();
});

test('delete confirmation, delete failure retry, rename Escape, and Back to meetings preserve keyboard focus cleanly', async ({
  page,
}) => {
  await seedAndOpenMeetings(page);

  const openBtn = page.getByRole('button', {
    name: /^Northwind Q4 launch readiness/,
  });
  await openBtn.click();
  await expect(
    page.getByRole('button', { name: 'Back to meetings', exact: true }),
  ).toBeFocused();

  // Back to meetings returns focus to the opened meeting's list button.
  await page
    .getByRole('button', { name: 'Back to meetings', exact: true })
    .click();
  await expect(openBtn).toBeFocused();

  // Reopen, test Rename Escape returns focus to Rename button.
  await openBtn.click();
  await page.getByRole('button', { name: 'Rename', exact: true }).click();
  const titleInput = page.getByRole('textbox', {
    name: 'Meeting title',
    exact: true,
  });
  await expect(titleInput).toBeFocused();
  await titleInput.fill('Unsaved title edit');
  await titleInput.press('Escape');
  await expect(
    page.getByRole('button', { name: 'Rename', exact: true }),
  ).toBeFocused();
  await expect(
    page.getByRole('heading', {
      name: 'Northwind Q4 launch readiness',
      exact: true,
    }),
  ).toBeVisible();

  // Delete confirmation takes focus, cancels via Escape back to Delete meeting….
  await page
    .getByRole('button', { name: 'Delete meeting…', exact: true })
    .click();
  const deleteGroup = page.getByRole('group', {
    name: /Delete “Northwind Q4 launch readiness”/,
  });
  await expect(deleteGroup).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(deleteGroup).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Delete meeting…', exact: true }),
  ).toBeFocused();

  // Failed delete focuses error alert, keeps confirmation open with Retry delete,
  // and succeeds on retry with focus moved to the Meetings search box.
  await page
    .getByRole('button', { name: 'Delete meeting…', exact: true })
    .click();
  await page.evaluate(() =>
    window.historyTest.failNext('Fictional permission error: file is busy.'),
  );
  await page
    .getByRole('button', { name: 'Delete meeting', exact: true })
    .click();
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('file is busy');
  await expect(alert).toBeFocused();
  const retryBtn = page.getByRole('button', {
    name: 'Retry delete',
    exact: true,
  });
  await expect(retryBtn).toBeVisible();

  // Meeting was NOT deleted on failure.
  expect(await page.evaluate(() => window.historyTest.meetings().length)).toBe(
    2,
  );

  // Retrying succeeds and moves focus cleanly to the Meetings search input.
  await retryBtn.click();
  await expect(
    page.getByRole('searchbox', { name: 'Search meetings' }),
  ).toBeFocused();
  expect(
    await page.evaluate(() =>
      window.historyTest.meetings().map((m) => m.title),
    ),
  ).toEqual(['Harbor onboarding check-in']);
});

test('save failure offers Copy draft recovery and conflict reconciliation returns focus cleanly to editor', async ({
  page,
}) => {
  await seedAndOpenMeetings(page);
  await page
    .getByRole('button', { name: /^Northwind Q4 launch readiness/ })
    .click();

  const notesRegion = page.getByRole('region', {
    name: 'Meeting notes',
    exact: true,
  });
  await notesRegion
    .getByRole('button', { name: 'Edit meeting notes', exact: true })
    .click();
  const editor = notesRegion.getByRole('textbox', {
    name: 'Edit saved meeting notes',
  });
  await editor.fill('Draft with important timing correction.');

  // Trigger a save failure and verify actionable Copy draft recovery button.
  await page.evaluate(() => {
    window.historyTest.failNext('Fictional disk error: read-only volume.');
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        writeText: async (text: string) => {
          (window as unknown as { __copiedDraft?: string }).__copiedDraft =
            text;
        },
      },
    });
  });
  await notesRegion
    .getByRole('button', { name: 'Save edit', exact: true })
    .click();
  await expect(notesRegion.getByRole('alert')).toBeFocused();
  await notesRegion
    .getByRole('button', { name: 'Copy draft', exact: true })
    .click();
  await expect(notesRegion).toContainText('Draft copied to clipboard.');
  expect(
    await page.evaluate(
      () => (window as unknown as { __copiedDraft?: string }).__copiedDraft,
    ),
  ).toBe('Draft with important timing correction.');

  // Rename while editing creates a conflict; reconciling keeps draft & returns focus to editor.
  await page.getByRole('button', { name: 'Rename', exact: true }).click();
  await page
    .getByRole('textbox', { name: 'Meeting title', exact: true })
    .fill('Northwind Q4 launch readiness (updated)');
  await page.getByRole('button', { name: 'Save title', exact: true }).click();
  const reconcile = notesRegion.getByRole('group', {
    name: 'Reconcile changed meeting',
  });
  await expect(reconcile).toBeVisible();
  await expect(reconcile).toContainText('Latest saved notes');
  await reconcile
    .getByRole('button', { name: 'Use latest revision, keep draft' })
    .click();
  await expect(editor).toBeFocused();
  await expect(editor).toHaveValue('Draft with important timing correction.');
});

test('initial list load failure shows Try again recovery and reloads meetings cleanly', async ({
  page,
}) => {
  await standIn(page);
  await page.evaluate(() => {
    window.historyTest.add({
      title: 'Recovered meeting',
      startedAtMs: Date.UTC(2026, 10, 28, 15, 0),
      durationMs: 12 * 60_000,
      sources: 'microphone',
      notes: 'Notes survive transient read error.',
      cues: [],
      transcript: [],
    });
    const internals = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (
            cmd: string,
            args?: Record<string, unknown>,
          ) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const originalInvoke = internals.invoke;
    (window as unknown as { __failListLoad?: boolean }).__failListLoad = true;
    internals.invoke = async (cmd, args) => {
      if (
        cmd === 'kept_meetings' &&
        (window as unknown as { __failListLoad?: boolean }).__failListLoad
      ) {
        throw new Error('Fictional storage read timeout.');
      }
      return originalInvoke(cmd, args);
    };
  });

  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('storage read timeout');
  const retry = alert.getByRole('button', { name: 'Try again', exact: true });
  await expect(retry).toBeVisible();

  await page.evaluate(() => {
    (window as unknown as { __failListLoad?: boolean }).__failListLoad = false;
  });
  await retry.click();
  await expect(
    page.getByRole('button', { name: /^Recovered meeting/ }),
  ).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('Meetings recovery states pass axe-core with zero horizontal overflow at 1280px and 390px', async ({
  page,
}) => {
  for (const viewport of [
    { width: 1280, height: 900 },
    { width: 390, height: 844 },
  ]) {
    await page.setViewportSize(viewport);
    await seedAndOpenMeetings(page);
    await page
      .getByRole('button', { name: /^Northwind Q4 launch readiness/ })
      .click();

    // Open editor + conflict + save error + delete failure together to verify layout & contrast.
    const notesRegion = page.getByRole('region', {
      name: 'Meeting notes',
      exact: true,
    });
    await notesRegion
      .getByRole('button', { name: 'Edit meeting notes', exact: true })
      .click();
    await notesRegion
      .getByRole('textbox', { name: 'Edit saved meeting notes' })
      .fill('Unsaved recovery check.');
    await page.evaluate(() =>
      window.historyTest.failNext('Fictional write error.'),
    );
    await notesRegion
      .getByRole('button', { name: 'Save edit', exact: true })
      .click();
    await page.getByRole('button', { name: 'Archive', exact: true }).click();

    const overflow = await page.evaluate(
      () =>
        document.documentElement.scrollWidth -
        document.documentElement.clientWidth,
    );
    expect(overflow, `overflow at ${viewport.width}px`).toBe(0);

    const axe = await new AxeBuilder({ page })
      .include('.history')
      .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
      .analyze();
    expect(axe.violations, `axe at ${viewport.width}px`).toEqual([]);
  }
});
