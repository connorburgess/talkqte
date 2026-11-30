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
  await expect(
    section(page).locator('details .notes-markdown'),
  ).toHaveAttribute('data-markdown', original);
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
  await expect(
    section(page).locator(':scope > .notes-markdown'),
  ).toHaveAttribute('data-markdown', original);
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
  await expect(
    section(page).locator(':scope > .notes-markdown'),
  ).toHaveAttribute('data-markdown', original);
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
  await expect(
    section(page).locator(':scope > .notes-markdown'),
  ).toHaveAttribute('data-markdown', original);
});

async function renameOpenMeeting(page: Page, title: string) {
  await page.getByRole('button', { name: 'Rename', exact: true }).click();
  await page
    .getByRole('textbox', { name: 'Meeting title', exact: true })
    .fill(title);
  await page.getByRole('button', { name: 'Save title', exact: true }).click();
}

test('rename preserves a dirty draft and requires explicit latest-revision reconciliation', async ({
  page,
}) => {
  await setup(page);
  await edit(page, 'Keep this unsaved correction.');
  await renameOpenMeeting(page, 'Garden renamed while editing');
  await expect(
    page.getByRole('textbox', { name: 'Edit saved meeting notes' }),
  ).toHaveValue('Keep this unsaved correction.');
  const reconcile = page.getByRole('group', {
    name: 'Reconcile changed meeting',
  });
  await expect(reconcile).toContainText('Your draft is kept');
  await expect(
    section(page).getByRole('button', { name: 'Save edit', exact: true }),
  ).toBeDisabled();
  await reconcile
    .getByRole('button', { name: 'Use latest revision, keep draft' })
    .click();
  await section(page)
    .getByRole('button', { name: 'Save edit', exact: true })
    .click();
  await expect(
    section(page).locator(':scope > .notes-markdown'),
  ).toHaveAttribute('data-markdown', 'Keep this unsaved correction.');
  const saved = (await page.evaluate(() => window.historyTest.meetings())).find(
    (m) => m.title === 'Garden renamed while editing',
  )!;
  expect(saved.meetingNotesEdit).toBe('Keep this unsaved correction.');
  expect(saved.meetingNotes).toBe(original);
});

test('archive after failed save preserves draft and error until explicit reconciliation', async ({
  page,
}) => {
  await setup(page);
  await edit(page, 'Keep this failed-save draft.');
  await page.evaluate(() =>
    window.historyTest.failNext('Fictional disk failure.'),
  );
  await section(page)
    .getByRole('button', { name: 'Save edit', exact: true })
    .click();
  await expect(section(page).getByRole('alert')).toContainText(
    'Fictional disk failure',
  );
  await page.getByRole('button', { name: 'Archive', exact: true }).click();
  await expect(
    page.getByRole('textbox', { name: 'Edit saved meeting notes' }),
  ).toHaveValue('Keep this failed-save draft.');
  await expect(section(page).getByRole('alert')).toContainText(
    'Fictional disk failure',
  );
  await expect(
    page.getByRole('group', { name: 'Reconcile changed meeting' }),
  ).toBeVisible();
  await expect(
    section(page).getByRole('button', { name: 'Save edit', exact: true }),
  ).toBeDisabled();
  await page
    .getByRole('button', { name: 'Use saved notes and close editor' })
    .click();
  await expect(
    section(page).locator(':scope > .notes-markdown'),
  ).toHaveAttribute('data-markdown', original);
  await expect(
    page.getByRole('textbox', { name: 'Edit saved meeting notes' }),
  ).toHaveCount(0);
});

test('committed edit with held response and faster rename refetches full notes without revision stamping', async ({
  page,
}) => {
  await setup(page);
  await edit(page, 'This correction committed before rename.');
  await page.evaluate(() => window.historyTest.holdNextEditResponse());
  await section(page)
    .getByRole('button', { name: 'Save edit', exact: true })
    .click();
  await expect
    .poll(() =>
      page.evaluate(() => window.historyTest.meetings()[0].meetingNotesEdit),
    )
    .toBe('This correction committed before rename.');
  await renameOpenMeeting(page, 'Garden metadata wins latest revision');
  await expect(
    page.getByRole('heading', {
      name: 'Garden metadata wins latest revision',
      exact: true,
    }),
  ).toBeVisible();
  await expect(
    page
      .getByRole('group', { name: 'Reconcile changed meeting' })
      .locator('.notes-markdown'),
  ).toHaveAttribute(
    'data-markdown',
    'This correction committed before rename.',
  );
  await page.evaluate(() => window.historyTest.releaseEdit());
  await expect(
    section(page).locator(':scope > .notes-markdown'),
  ).toHaveAttribute(
    'data-markdown',
    'This correction committed before rename.',
  );
  await expect(
    page.getByRole('group', { name: 'Reconcile changed meeting' }),
  ).toHaveCount(0);
  await section(page)
    .getByRole('button', { name: 'Edit meeting notes', exact: true })
    .click();
  await expect(
    page.getByRole('textbox', { name: 'Edit saved meeting notes' }),
  ).toHaveValue('This correction committed before rename.');
  expect(
    (await page.evaluate(() => window.historyTest.meetings()[0])).revision,
  ).toBe(3);
});

for (const action of ['rename-after-error', 'archive-while-dirty'] as const) {
  test(`${action} keeps draft until the person reconciles the new revision`, async ({
    page,
  }) => {
    await setup(page);
    await edit(page, 'Draft survives metadata changes.');
    if (action === 'rename-after-error') {
      await page.evaluate(() =>
        window.historyTest.failNext('Fictional write refused.'),
      );
      await section(page)
        .getByRole('button', { name: 'Save edit', exact: true })
        .click();
      await expect(section(page).getByRole('alert')).toContainText(
        'write refused',
      );
      await renameOpenMeeting(page, 'Garden renamed after error');
      await expect(section(page).getByRole('alert')).toContainText(
        'write refused',
      );
    } else {
      await page.getByRole('button', { name: 'Archive', exact: true }).click();
    }
    await expect(
      page.getByRole('textbox', { name: 'Edit saved meeting notes' }),
    ).toHaveValue('Draft survives metadata changes.');
    await expect(
      section(page).getByRole('button', { name: 'Save edit', exact: true }),
    ).toBeDisabled();
    await page
      .getByRole('button', { name: 'Use latest revision, keep draft' })
      .click();
    await expect(section(page).getByRole('alert')).toHaveCount(0);
    await section(page)
      .getByRole('button', { name: 'Save edit', exact: true })
      .click();
    await expect(
      section(page).locator(':scope > .notes-markdown'),
    ).toHaveAttribute('data-markdown', 'Draft survives metadata changes.');
  });
}

for (const destination of ['other', 'same', 'deleted'] as const) {
  test(`held full save refresh cannot replace selection after ${destination} navigation`, async ({
    page,
  }) => {
    await setup(page);
    await edit(page, 'Committed correction before delayed full read.');
    await page.evaluate(() => window.historyTest.holdNextOpen());
    await section(page)
      .getByRole('button', { name: 'Save edit', exact: true })
      .click();
    await expect
      .poll(() => page.evaluate(() => window.historyTest.openHeld()))
      .toBe(true);
    await page
      .getByRole('button', { name: 'Back to meetings', exact: true })
      .click();
    if (destination === 'deleted') {
      await page.evaluate(async () => {
        const id = window.historyTest
          .meetings()
          .find((m) => m.title === 'Garden review')!.id;
        await (
          window as unknown as {
            __TAURI_INTERNALS__: {
              invoke: (name: string, args: object) => Promise<unknown>;
            };
          }
        ).__TAURI_INTERNALS__.invoke('delete_kept_meeting', { id });
      });
    } else {
      await page
        .getByRole('button', {
          name: destination === 'same' ? /^Garden review/ : /^Orchard review/,
        })
        .click();
    }
    await page.evaluate(() => window.historyTest.releaseOpen());
    if (destination === 'deleted') {
      await expect(section(page)).toHaveCount(0);
    } else {
      await expect(
        page.getByRole('heading', {
          name: destination === 'same' ? 'Garden review' : 'Orchard review',
          exact: true,
        }),
      ).toBeVisible();
      await expect(
        section(page).locator(':scope > .notes-markdown'),
      ).toHaveAttribute(
        'data-markdown',
        destination === 'same'
          ? 'Committed correction before delayed full read.'
          : original,
      );
    }
    await expect(
      page.getByText('Meeting notes saved locally.', { exact: true }),
    ).toHaveCount(0);
  });
}

for (const action of ['rename', 'archive'] as const) {
  test(`held ${action} full refresh cannot reopen source after leaving Meetings`, async ({
    page,
  }) => {
    await setup(page);
    await page.evaluate(() => window.historyTest.holdNextOpen());
    if (action === 'rename') {
      await page.getByRole('button', { name: 'Rename', exact: true }).click();
      await page
        .getByRole('textbox', { name: 'Meeting title', exact: true })
        .fill('Renamed delayed source');
      await page
        .getByRole('button', { name: 'Save title', exact: true })
        .click();
    } else {
      await page.getByRole('button', { name: 'Archive', exact: true }).click();
    }
    await expect
      .poll(() => page.evaluate(() => window.historyTest.openHeld()))
      .toBe(true);
    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    await page.getByRole('button', { name: 'Meetings', exact: true }).click();
    await page.getByRole('button', { name: /^Orchard review/ }).click();
    await page.evaluate(() => window.historyTest.releaseOpen());
    await expect(
      page.getByRole('heading', { name: 'Orchard review', exact: true }),
    ).toBeVisible();
    await expect(
      section(page).locator(':scope > .notes-markdown'),
    ).toHaveAttribute('data-markdown', original);
  });
}

for (const held of ['write', 'full-read'] as const) {
  test(`direct same-ID reopen retires held ${held} busy state without rebasing the draft`, async ({
    page,
  }) => {
    await setup(page);
    await edit(page, 'Draft retained on direct reopen.');
    await page.evaluate((held) => {
      if (held === 'write') window.historyTest.holdNextEdit();
      else window.historyTest.holdNextOpen();
    }, held);
    await section(page)
      .getByRole('button', { name: 'Save edit', exact: true })
      .click();
    if (held === 'full-read')
      await expect
        .poll(() => page.evaluate(() => window.historyTest.openHeld()))
        .toBe(true);
    const previousOpens = await page.evaluate(
      () =>
        window.historyTest.calls.filter(
          (c) => c.command === 'open_kept_meeting',
        ).length,
    );
    await page.evaluate(() =>
      window.historyTest.reopen(window.historyTest.meetings()[0].id),
    );
    await expect
      .poll(() =>
        page.evaluate(
          () =>
            window.historyTest.calls.filter(
              (c) => c.command === 'open_kept_meeting',
            ).length,
        ),
      )
      .toBeGreaterThanOrEqual(previousOpens + 1);
    const editor = page.getByRole('textbox', {
      name: 'Edit saved meeting notes',
    });
    await expect(editor).toBeEnabled();
    await expect(editor).toHaveValue('Draft retained on direct reopen.');
    if (held === 'full-read') {
      await expect(
        page.getByRole('group', { name: 'Reconcile changed meeting' }),
      ).toBeVisible();
      await expect(
        section(page).getByRole('button', { name: 'Save edit', exact: true }),
      ).toBeDisabled();
      await page
        .getByRole('button', { name: 'Use latest revision, keep draft' })
        .click();
      await editor.fill('New explicitly reconciled draft.');
      await page.evaluate(() => window.historyTest.holdNextEdit());
      await section(page)
        .getByRole('button', { name: 'Save edit', exact: true })
        .click();
      await page.evaluate(() => window.historyTest.releaseOpen());
      // An old completion must not clear the new operation's busy state.
      await expect(
        section(page).getByRole('button', { name: 'Saving…', exact: true }),
      ).toBeDisabled();
      await expect(editor).toBeDisabled();
      await page.evaluate(() => window.historyTest.releaseEdit());
      await expect(
        section(page).locator(':scope > .notes-markdown'),
      ).toHaveAttribute('data-markdown', 'New explicitly reconciled draft.');
    } else {
      await page.evaluate(() => window.historyTest.releaseEdit());
      await expect(editor).toBeEnabled();
      await expect(editor).toHaveValue('Draft retained on direct reopen.');
      await expect(
        page.getByText('Meeting notes saved locally.', { exact: true }),
      ).toHaveCount(0);
    }
  });
}

test('direct saved meeting event mounts an openable editor from Notebook', async ({
  page,
}) => {
  await setup(page);
  const id = await page.evaluate(() => window.historyTest.meetings()[0].id);
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await page.evaluate(() => window.historyTest.holdNextOpen());
  await page.evaluate((id) => window.historyTest.reopen(id), id);
  await expect(
    page.getByRole('heading', { name: 'Garden review', exact: true }),
  ).toBeVisible();
  // The replay's replacement read succeeds while the original read is held.
  await renameOpenMeeting(page, 'Garden after replacement read');
  await page.evaluate(() => window.historyTest.releaseOpen());
  await expect(
    page.getByRole('heading', {
      name: 'Garden after replacement read',
      exact: true,
    }),
  ).toBeVisible();
  await edit(page, 'Direct-open draft remains usable.');
  await expect(
    page.getByRole('textbox', { name: 'Edit saved meeting notes' }),
  ).toBeEnabled();
  await section(page)
    .getByRole('button', { name: 'Save edit', exact: true })
    .click();
  await expect(
    section(page).locator(':scope > .notes-markdown'),
  ).toHaveAttribute('data-markdown', 'Direct-open draft remains usable.');
});
