import AxeBuilder from '@axe-core/playwright';
import { test, expect, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-provider-keys';
const original = 'Original kept fictional summary.';
const region = (page: Page) =>
  page.getByRole('region', { name: 'Regenerate meeting notes', exact: true });
async function setup(page: Page, cut?: boolean, noOriginal = false) {
  await standIn(page);
  await page.evaluate(
    ({ original, cut, noOriginal }) => {
      for (const title of ['Garden review', 'Orchard review'])
        window.historyTest.add({
          title,
          startedAtMs: 1_700_000_000_000,
          durationMs: 60_000,
          sources: 'microphone',
          notes: 'Bring labels.',
          meetingNotes: noOriginal ? undefined : original,
          transcriptCut: cut,
          cues: [],
          transcript: [{ atMs: 1000, text: 'Check the fictional seed order.' }],
        });
    },
    { original, cut, noOriginal },
  );
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('button', { name: /^Garden review/ }).click();
}
async function review(page: Page) {
  await region(page)
    .getByRole('button', { name: 'Review regeneration', exact: true })
    .click();
}
async function send(page: Page) {
  await region(page)
    .getByRole('button', { name: 'Send reviewed request', exact: true })
    .click();
}
async function draft(page: Page) {
  await review(page);
  await send(page);
  await expect(region(page).getByRole('textbox')).toBeVisible();
}

test('review sends nothing; explicit send returns a draft; edited replacement preserves original and transcript', async ({
  page,
}) => {
  await setup(page);
  const before = await page.evaluate(() => window.historyTest.meetings()[0]);
  await review(page);
  await expect(
    region(page).getByText(/Capture completeness is unknown/),
  ).toBeVisible();
  await expect(
    region(page).getByText(/Previous summaries, prior Q&A/),
  ).toBeVisible();
  await expect(
    region(page).getByRole('button', { name: 'Send reviewed request' }),
  ).toBeFocused();
  expect(
    await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (call) => call.command === 'write_saved_notes',
        ).length,
    ),
  ).toBe(0);
  await send(page);
  await expect(region(page).getByRole('textbox')).toBeFocused();
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0]))
      .meetingNotesEdit,
  ).toBeUndefined();
  await region(page)
    .getByRole('textbox')
    .fill('Person-reviewed seed correction.');
  await region(page)
    .getByRole('button', { name: 'Replace saved notes', exact: true })
    .click();
  const after = await page.evaluate(() => window.historyTest.meetings()[0]);
  expect(after.meetingNotes).toBe(original);
  expect(after.transcript).toEqual(before.transcript);
  expect(after.meetingNotesEdit).toBe('Person-reviewed seed correction.');
  expect(after.meetingNotesGeneration?.personEdited).toBe(true);
  await expect(
    page.getByText(/Edited after generation; edits are not citation-validated/),
  ).toBeVisible();
});

test('cancel review and discard draft do not replace or automatically send', async ({
  page,
}) => {
  await setup(page);
  await review(page);
  await region(page).getByRole('button', { name: 'Cancel review' }).click();
  await expect(
    region(page).getByRole('button', { name: 'Review regeneration' }),
  ).toBeFocused();
  await draft(page);
  await region(page)
    .getByRole('button', { name: 'Discard regenerated draft' })
    .click();
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0]))
      .meetingNotesEdit,
  ).toBeUndefined();
  expect(
    await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (call) => call.command === 'write_saved_notes',
        ).length,
    ),
  ).toBe(1);
});

test('held send cancelled then navigation cannot add stale draft or replace another meeting', async ({
  page,
}) => {
  await setup(page);
  await review(page);
  await page.evaluate(() => window.savedNotesTest.hold());
  await send(page);
  await region(page).getByRole('button', { name: 'Stop waiting' }).click();
  await page
    .getByRole('button', { name: 'Back to meetings', exact: true })
    .click();
  await page.getByRole('button', { name: /^Orchard review/ }).click();
  await page.evaluate(() => window.savedNotesTest.release());
  await expect(region(page).getByRole('textbox')).toHaveCount(0);
  expect(
    (await page.evaluate(() => window.historyTest.meetings())).every(
      (meeting) => meeting.meetingNotesEdit === undefined,
    ),
  ).toBe(true);
});

test('failed replacement keeps editable draft and old summary with no resend', async ({
  page,
}) => {
  await setup(page);
  await draft(page);
  await region(page)
    .getByRole('textbox')
    .fill('Preserve my reviewed correction.');
  await page.evaluate(() =>
    window.historyTest.failNext('Fictional disk failure.'),
  );
  await region(page)
    .getByRole('button', { name: 'Replace saved notes' })
    .click();
  await expect(region(page).getByRole('alert')).toContainText(
    'Fictional disk failure',
  );
  await expect(region(page).getByRole('textbox')).toHaveValue(
    'Preserve my reviewed correction.',
  );
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0]))
      .meetingNotesEdit,
  ).toBeUndefined();
  expect(
    await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (call) => call.command === 'write_saved_notes',
        ).length,
    ),
  ).toBe(1);
});

test('known truncated source refuses whole-source regeneration', async ({
  page,
}) => {
  await setup(page, true);
  await expect(
    region(page).getByRole('button', { name: 'Review regeneration' }),
  ).toBeDisabled();
  await expect(
    region(page).getByText(/known to omit earlier lines/),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (call) => call.command === 'saved_notes_plan',
        ).length,
    ),
  ).toBe(0);
});

test('raw citation jump stays scoped through grouped transcript rendering', async ({
  page,
}) => {
  await setup(page);
  await draft(page);
  await region(page).getByText('Where each generated item came from').click();
  await region(page).getByRole('button', { name: 'transcript 00:01' }).click();
  const line = page.locator('[id^="saved-transcript-"][id$="saved-line-0"]');
  await expect(line).toBeFocused();
  await expect(line).toHaveText(/Check the fictional seed order/);
});

for (const width of [390, 1320])
  test(`review/draft/error are accessible without overflow at ${width}`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await setup(page);
    await review(page);
    for (const state of ['review', 'draft', 'error']) {
      if (state === 'draft') {
        await send(page);
        await expect(region(page).getByRole('textbox')).toBeVisible();
      }
      if (state === 'error') {
        await page.evaluate(() =>
          window.historyTest.failNext('Fictional save failure.'),
        );
        await region(page)
          .getByRole('button', { name: 'Replace saved notes' })
          .click();
        await expect(region(page).getByRole('alert')).toBeVisible();
      }
      expect(
        await region(page).evaluate(
          (node) => node.scrollWidth > node.clientWidth + 1,
        ),
      ).toBe(false);
      expect(
        (
          await new AxeBuilder({ page })
            .include('.saved-meeting-notes')
            .analyze()
        ).violations,
      ).toEqual([]);
    }
  });

test('direct same-ID reopen without Back retires held generation and restores controls', async ({
  page,
}) => {
  await setup(page);
  await review(page);
  await page.evaluate(() => window.savedNotesTest.hold());
  await send(page);
  await page.evaluate(() =>
    window.historyTest.reopen(window.historyTest.meetings()[0].id),
  );
  await expect(
    region(page).getByRole('button', { name: 'Review regeneration' }),
  ).toBeEnabled();
  await page.evaluate(() => window.savedNotesTest.release());
  await expect(region(page).getByRole('textbox')).toHaveCount(0);
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0]))
      .meetingNotesEdit,
  ).toBeUndefined();
  await review(page);
  await expect(
    region(page).getByRole('button', { name: 'Send reviewed request' }),
  ).toBeEnabled();
});

test('a metadata revision retires the old reviewed generated draft without replacing summary', async ({
  page,
}) => {
  await setup(page);
  await draft(page);
  await page.getByRole('button', { name: 'Rename', exact: true }).click();
  await page
    .getByRole('textbox', { name: 'Meeting title', exact: true })
    .fill('Garden renamed after draft');
  await page.getByRole('button', { name: 'Save title', exact: true }).click();
  await expect(region(page).getByRole('textbox')).toHaveCount(0);
  await expect(
    region(page).getByRole('button', { name: 'Review regeneration' }),
  ).toBeVisible();
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0])).meetingNotes,
  ).toBe(original);
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0]))
      .meetingNotesEdit,
  ).toBeUndefined();
});

test('repeated Replace activates one CAS and does not resend or overwrite original', async ({
  page,
}) => {
  await setup(page);
  await draft(page);
  await region(page)
    .getByRole('button', { name: 'Replace saved notes' })
    .evaluate((node: HTMLButtonElement) => {
      node.click();
      node.click();
    });
  await expect(
    page.getByText(/Reviewed regeneration · Anthropic/),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (call) => call.command === 'replace_saved_notes',
        ).length,
    ),
  ).toBe(1);
  expect(
    await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (call) => call.command === 'write_saved_notes',
        ).length,
    ),
  ).toBe(1);
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0])).meetingNotes,
  ).toBe(original);
});

for (const failed of [false, true])
  test(`Replace retires old export preview even when failed=${failed}`, async ({
    page,
  }) => {
    await setup(page);
    await draft(page);
    await page.evaluate(async () => {
      const bridge = (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (command: string, args?: unknown) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__;
      await bridge.invoke('kept_meeting_export_preview', {
        id: window.historyTest.meetings()[0].id,
      });
    });
    if (failed)
      await page.evaluate(() =>
        window.historyTest.failNext('Fictional unchanged disk failure.'),
      );
    await region(page)
      .getByRole('button', { name: 'Replace saved notes' })
      .click();
    if (failed) await expect(region(page).getByRole('alert')).toBeVisible();
    else
      await expect(
        page.getByText(/Reviewed regeneration · Anthropic/),
      ).toBeVisible();
    const refusal = await page.evaluate(async () => {
      const bridge = (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (command: string, args?: unknown) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__;
      try {
        await bridge.invoke('export_kept_meeting');
        return '';
      } catch (error) {
        return String(error);
      }
    });
    expect(refusal).toContain('Review the export');
    expect(await page.evaluate(() => window.historyTest.exports())).toEqual([]);
  });

test('unchanged failed replacement retries same reviewed draft without another provider send', async ({
  page,
}) => {
  await setup(page);
  await draft(page);
  await page.evaluate(() =>
    window.historyTest.failNext('Fictional unchanged disk failure.'),
  );
  await region(page)
    .getByRole('button', { name: 'Replace saved notes' })
    .click();
  await expect(region(page).getByRole('alert')).toContainText(
    'retry Replace if the saved revision is unchanged',
  );
  await region(page)
    .getByRole('button', { name: 'Replace saved notes' })
    .click();
  await expect(
    page.getByText(/Reviewed regeneration · Anthropic/),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (call) => call.command === 'write_saved_notes',
        ).length,
    ),
  ).toBe(1);
  expect(
    await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (call) => call.command === 'replace_saved_notes',
        ).length,
    ),
  ).toBe(2);
});

test('failure explains copy-before-reopen because explicit reopening retires the local draft', async ({
  page,
}) => {
  await setup(page);
  await draft(page);
  await region(page)
    .getByRole('textbox')
    .fill('Copy this reviewed wording before reopening.');
  await page.evaluate(() =>
    window.historyTest.failNext('Fictional save failure.'),
  );
  await region(page)
    .getByRole('button', { name: 'Replace saved notes' })
    .click();
  await expect(region(page).getByRole('alert')).toContainText(
    'Copy your draft before reopening; reopening discards it.',
  );
  await expect(region(page).getByRole('textbox')).toHaveValue(
    'Copy this reviewed wording before reopening.',
  );
  await page.evaluate(() =>
    window.historyTest.reopen(window.historyTest.meetings()[0].id),
  );
  await expect(region(page).getByRole('textbox')).toHaveCount(0);
  await expect(
    region(page).getByRole('button', { name: 'Review regeneration' }),
  ).toBeVisible();
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0])).meetingNotes,
  ).toBe(original);
});

test('first generation has effective-notes badge and never invents an original summary', async ({
  page,
}) => {
  await setup(page, undefined, true);
  const first = page.getByRole('region', {
    name: 'Generate meeting notes',
    exact: true,
  });
  await first.getByRole('button', { name: 'Review request' }).click();
  await first.getByRole('button', { name: 'Send reviewed request' }).click();
  await first.getByRole('button', { name: 'Save notes' }).click();
  const notes = page.getByRole('region', {
    name: 'Meeting notes',
    exact: true,
  });
  await expect(notes).toContainText('No earlier kept summary exists');
  await expect(
    notes.getByText('Original kept notes', { exact: true }),
  ).toHaveCount(0);
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0])).meetingNotes,
  ).toBeUndefined();
  await page
    .getByRole('button', { name: 'Back to meetings', exact: true })
    .click();
  await expect(
    page
      .getByRole('button', { name: /^Garden review/ })
      .getByText('Meeting notes', { exact: true }),
  ).toBeVisible();
});

test('source disclosure and citation use visible keyboard focus and shared citation treatment', async ({
  page,
  browserName,
}) => {
  // Safari on macOS moves Tab only between text fields unless Option is
  // held; Option+Tab is its key for reaching every control, buttons included.
  const tabToControl =
    browserName === 'webkit' && process.platform === 'darwin'
      ? 'Alt+Tab'
      : 'Tab';
  await setup(page);
  await draft(page);
  await expect(region(page).getByRole('textbox')).toBeFocused();
  await region(page).getByRole('textbox').press('Tab');
  const disclosure = region(page).locator('summary');
  await expect(disclosure).toBeFocused();
  await expect(disclosure).toHaveCSS('outline-style', 'solid');
  await expect(disclosure).toHaveCSS('outline-width', '3px');
  await disclosure.press('Enter');
  await disclosure.press(tabToControl);
  const citation = region(page).getByRole('button', {
    name: 'transcript 00:01',
  });
  await expect(citation).toBeFocused();
  await expect(citation).toHaveCSS('color', 'rgb(135, 85, 0)');
  expect((await citation.boundingBox())!.height).toBeGreaterThanOrEqual(44);
  await citation.press('Enter');
  await expect(
    page.locator('[id^="saved-transcript-"][id$="saved-line-0"]'),
  ).toBeFocused();
});

test('a retired notes model is answered in the review before it can be sent', async ({
  page,
}) => {
  await setup(page);
  await page.evaluate(() =>
    window.providerKeysTest.setSavedModels('gemini', null, 'gemini-2.5-pro'),
  );
  await review(page);
  const notice = region(page).getByText('You chose gemini-2.5-pro.');
  const sendButton = region(page).getByRole('button', {
    name: 'Send reviewed request',
  });
  const keep = region(page).getByRole('button', { name: 'Keep gemini-helium' });
  await expect(notice).toContainText('now uses gemini-helium');
  await expect(sendButton).toBeDisabled();
  await expect(keep).toBeFocused();
  await keep.click();
  await expect(notice).toHaveCount(0);
  await expect(sendButton).toBeFocused();
  await send(page);
  await expect(region(page).getByRole('textbox')).toBeVisible();
});
