// What a new person meets first, and getting ready for a meeting: where the
// keyboard is after each press, errors that are in sight, and sentences that
// are true. Fictional stand-ins only: no file chooser, account, microphone,
// provider or network request.
import { expect, test, type Page } from '@playwright/test';
import { standIn, startLive } from './fixtures/stand-in';
import type {} from './fixtures/native-microphone';

/** Answers one native command: with a value, or with a refusal. */
const answer = (
  page: Page,
  command: string,
  reply: { value: unknown } | { refusal: string },
) =>
  page.evaluate(
    ([command, reply]) => {
      const internals = (
        window as unknown as {
          __TAURI_INTERNALS__: {
            invoke: (name: string, ...rest: unknown[]) => Promise<unknown>;
          };
        }
      ).__TAURI_INTERNALS__;
      const before = internals.invoke;
      internals.invoke = async (name, ...rest) => {
        if (name !== command) return before(name, ...rest);
        // Long enough for a disabled button to lose the focus.
        await new Promise((resolve) => setTimeout(resolve, 120));
        if ('refusal' in reply) throw reply.refusal;
        return reply.value;
      };
    },
    [command, reply] as const,
  );

for (const width of [1320, 390])
  test.describe(`prior context at ${width}px`, () => {
    test.use({ viewport: { width, height: 844 } });

    const open = async (page: Page) => {
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await standIn(page, '/?live');
      await page.locator('.context-disclosure > summary').press('Enter');
      const panel = page.getByRole('region', { name: 'Prior context' });
      return {
        panel,
        button: (name: string) =>
          panel.getByRole('button', { name, exact: true }),
      };
    };

    test('a cancelled or refused import gives the focus back to what was pressed', async ({
      page,
    }) => {
      const { button } = await open(page);
      await answer(page, 'pick_context_file', { value: null });
      const files = button('Add notes from files');
      await files.press('Enter');
      await expect(files).toBeDisabled();
      await expect(files).toBeEnabled();
      await expect(files).toBeFocused();

      await answer(page, 'list_kept_meetings_for_context', {
        refusal: 'Saved meetings could not be read.',
      });
      const saved = button('Choose saved meetings');
      await saved.press('Enter');
      await expect(saved).toBeDisabled();
      await expect(saved).toBeEnabled();
      await expect(saved).toBeFocused();

      const path = button('Use a local file path');
      await path.press('Enter');
      await button('Cancel file path').press('Enter');
      await expect(path).toBeFocused();
    });

    test('a file path that cannot be read stays in its form with the reason beside it', async ({
      page,
    }) => {
      const { panel, button } = await open(page);
      const path = button('Use a local file path');
      const read = button('Read notes file');
      const field = panel.getByLabel('Local notes file path');
      const alert = panel.getByRole('alert');
      await answer(page, 'read_context_file_path', {
        refusal: 'The file could not be read.',
      });
      await path.press('Enter');
      await field.fill('/fictional/gardn.md');
      // From the field, then from the button, which cannot hold the focus.
      for (const control of [field, read]) {
        await control.press('Enter');
        await expect(read).toBeDisabled();
        await expect(read).toBeEnabled();
        await expect(field).toHaveValue('/fictional/gardn.md');
        await expect(field).toBeFocused();
        await expect(field).toHaveAccessibleDescription(
          'The file could not be read.',
        );
        await expect(alert).toBeInViewport({ ratio: 1 });
        await expect(page.getByRole('alert')).toHaveCount(1);
      }
      const fieldBox = (await field.boundingBox())!;
      const alertBox = (await alert.boundingBox())!;
      const readBox = (await read.boundingBox())!;
      expect(alertBox.y).toBeGreaterThanOrEqual(
        fieldBox.y + fieldBox.height - 1,
      );
      expect(alertBox.y + alertBox.height).toBeLessThanOrEqual(readBox.y + 1);
      // Asking for the form again does not empty it.
      await path.press('Enter');
      await expect(field).toHaveValue('/fictional/gardn.md');
      await expect(field).toBeFocused();

      // Corrected, it lists the notes and the form is gone.
      await answer(page, 'read_context_file_path', {
        value: {
          fileName: 'garden.md',
          notes: [
            {
              sourceId: 'note-0',
              title: 'Orchard gate',
              sourceDate: '',
              excerpt: 'A fictional note.',
              preview: 'A fictional note.',
            },
          ],
          skipped: 0,
          asksForDates: true,
          files: [],
        },
      });
      await field.fill('/fictional/garden.md');
      await field.press('Enter');
      await expect(
        page.getByRole('dialog', { name: 'Choose notes from garden.md' }),
      ).toBeVisible();
      await expect(field).toHaveCount(0);
      await expect(alert).toHaveCount(0);
      await page.keyboard.press('Escape');
      await expect(button('Add notes from files')).toBeFocused();

      // Cancel drops the path and the reason.
      await answer(page, 'read_context_file_path', {
        refusal: 'The file could not be read.',
      });
      await path.press('Enter');
      await expect(field).toHaveValue('');
      await field.fill('/fictional/gardn.md');
      await field.press('Enter');
      await expect(alert).toHaveCount(1);
      await button('Cancel file path').press('Enter');
      await expect(alert).toHaveCount(0);
      await expect(path).toBeFocused();
      await path.press('Enter');
      await expect(field).toHaveValue('');
    });

    test('signing in to Granola keeps the focus on the control that is there', async ({
      page,
    }) => {
      const { button } = await open(page);
      await answer(page, 'connect_granola', {
        refusal: 'Sign-in was cancelled in the browser.',
      });
      await button('Connect Granola').press('Enter');
      await expect(button('Cancel sign-in')).toBeFocused();
      await expect(button('Connect Granola')).toBeFocused();
      await answer(page, 'connect_granola', {
        value: { connected: true, tools: ['list_meetings', 'get_meetings'] },
      });
      await button('Connect Granola').press('Enter');
      await expect(button('Choose Granola notes')).toBeFocused();
    });

    test('an import that fails says so where it was asked for, until the next try', async ({
      page,
    }) => {
      const { panel, button } = await open(page);
      const files = button('Add notes from files');
      await answer(page, 'pick_context_file', {
        refusal: 'Choose between 1 and 20 notes files at a time.',
      });
      await files.press('Enter');
      const alert = panel.getByRole('alert');
      await expect(alert).toHaveText(
        'Choose between 1 and 20 notes files at a time.',
      );
      await expect(alert).toBeInViewport({ ratio: 1 });
      await expect(page.getByRole('alert')).toHaveCount(1);
      await answer(page, 'pick_context_file', { value: null });
      await files.press('Enter');
      await expect(page.getByRole('alert')).toHaveCount(0);
    });
  });

for (const width of [1320, 390])
  test(`at ${width}px why a file was refused is whole, and longer results scroll with the keyboard`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 760 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await standIn(page, '/?live');
    await page.locator('.context-disclosure > summary').press('Enter');
    const notes = ['Orchard gate', 'Spring planting', 'Watering rota'].map(
      (title, index) => ({
        sourceId: `note-${index}`,
        title,
        sourceDate: '',
        excerpt: 'A fictional note.',
        preview: 'A fictional note.',
      }),
    );
    const refused = (count: number) =>
      Array.from({ length: count }, (_, index) => ({
        fileName: `fictional-${index}.json`,
        noteCount: 0,
        error: 'This file could not be read.',
      }));
    const files = page.getByRole('button', { name: 'Add notes from files' });
    const results = page.getByRole('list', { name: 'Selected file results' });
    const pick = async (count: number) => {
      await answer(page, 'pick_context_file', {
        value: {
          fileName: `${count} files`,
          notes,
          skipped: 0,
          asksForDates: true,
          files: refused(count),
        },
      });
      await files.press('Enter');
      await expect(results).toBeVisible();
    };
    await pick(1);
    const inside = await results.evaluate((list) => {
      const reason = list.querySelector('p')!.getBoundingClientRect();
      return list.getBoundingClientRect().bottom - reason.bottom;
    });
    expect(inside).toBeGreaterThanOrEqual(-1);
    await page.keyboard.press('Escape');
    await expect(files).toBeFocused();

    await pick(12);
    await page.getByRole('button', { name: 'Close without importing' }).focus();
    await page.keyboard.press('Tab');
    await expect(results).toBeFocused();
    await page.keyboard.press('End');
    await expect
      .poll(() => results.evaluate((list) => list.scrollTop))
      .toBeGreaterThan(0);
  });

for (const width of [1320, 390])
  test.describe(`picking a calendar meeting at ${width}px`, () => {
    test.use({ viewport: { width, height: 844 } });

    const open = async (page: Page, query: string) => {
      await page.clock.install({ time: new Date(2026, 11, 2, 9, 0, 0) });
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await page.route(/:\d+\/(\?.*)?$/, async (route) => {
        if (route.request().resourceType() !== 'document')
          return route.continue();
        const response = await route.fetch();
        await route.fulfill({
          response,
          body: (await response.text()).replace(
            '/src/main.tsx',
            '/tests/fixtures/native-direct-calendar.ts',
          ),
        });
      });
      await page.goto(`/?dcMode=connected&${query}`);
      const row = page.locator('.calendar-event-row', {
        hasText: 'Northwind Q4 launch readiness',
      });
      await expect(row).toBeVisible();
      return row;
    };

    test('Unselect and Ad-hoc session leave the focus on something that is there', async ({
      page,
    }) => {
      const row = await open(page, 'live&keys=set');
      await row.press('Enter');
      const unselect = page.getByRole('button', { name: 'Unselect' });
      await unselect.press('Enter');
      await expect(unselect).toHaveCount(0);
      await expect(row).toBeFocused();

      const allDay = page.getByRole('button', {
        name: 'Harbor release freeze',
      });
      await allDay.press('Enter');
      await unselect.press('Enter');
      await expect(unselect).toHaveCount(0);
      await expect(allDay).toBeFocused();

      await row.press('Enter');
      const adHoc = page.getByRole('button', { name: 'Ad-hoc session' });
      await adHoc.press('Enter');
      await expect(adHoc).toHaveCount(0);
      await page.clock.runFor(100);
      await expect(
        page.getByRole('heading', { name: 'Ready for a meeting', level: 1 }),
      ).toBeFocused();
    });

    test('without keys a picked meeting does not point at a Start that is not there', async ({
      page,
    }) => {
      const row = await open(page, 'keys=set');
      await row.click();
      await expect(
        page.getByText('Calendar meeting prepared.', { exact: true }),
      ).toBeAttached();
      await expect(
        page.getByRole('button', { name: /^Start live session/ }),
      ).toHaveCount(0);
    });

    test('the agenda and its Start are away during a microphone check', async ({
      page,
    }) => {
      const row = await open(page, 'live&keys=set');
      await row.click();
      const start = page
        .locator('.calendar-agenda-panel')
        .getByRole('button', { name: /^Start/ });
      await expect(start).toBeVisible();
      await page.evaluate(() =>
        window.microphoneTest.send({ status: 'listening', activity: 'quiet' }),
      );
      await expect(row).toHaveCount(0);
      await expect(start).toHaveCount(0);
      await page.evaluate(() =>
        window.microphoneTest.send({ status: 'off', canStart: true }),
      );
      await expect(start).toBeEnabled();
    });

    test('the focus ring on the picked meeting covers none of its preparation', async ({
      page,
    }) => {
      const row = await open(page, 'live&keys=set');
      await row.press('Enter');
      await expect(page.locator('.calendar-prepared-when')).toBeVisible();
      await expect(row).toBeFocused();
      const { ring, line } = await row.evaluate((element) => {
        const { outlineOffset, outlineWidth } = getComputedStyle(element);
        return {
          ring:
            element.getBoundingClientRect().bottom +
            parseFloat(outlineOffset) +
            parseFloat(outlineWidth),
          line: document
            .querySelector('.calendar-prepared-when')!
            .getBoundingClientRect().top,
        };
      });
      expect(ring).toBeLessThanOrEqual(line + 0.5);
    });
  });

for (const width of [1320, 390])
  test.describe(`setup at ${width}px`, () => {
    test.use({ viewport: { width, height: 844 } });

    const press = async (page: Page, name: string) => {
      // A step ignores a second press that comes at once.
      await page.waitForTimeout(650);
      await page.getByRole('button', { name, exact: true }).click();
    };
    const emit = (
      page: Page,
      deepgram: 'notSet' | 'rejected',
      anthropic: 'notSet' | 'rejected',
    ) =>
      page.evaluate(
        ([deepgram, anthropic]) =>
          window.providerKeysTest.emitStatus({
            deepgram: { state: deepgram, verified: false },
            anthropic: { state: anthropic, verified: false },
            anyMissing: true,
          }),
        [deepgram, anthropic] as const,
      );

    test('a refused key is counted among the keys still needed', async ({
      page,
    }) => {
      await standIn(page, '/?live-from-keys&keys=none');
      await press(page, 'Next: Your keys');
      const needed = page.locator('.ob-missing-keys');
      const reason = page.locator('.ob-start-blocked').getByRole('status');
      for (const [deepgram, anthropic, still, start] of [
        [
          'rejected',
          'notSet',
          'Still needed: Anthropic (cues), and a new key for Deepgram (transcription).',
          'Add your Anthropic (cues) API key and replace the rejected Deepgram (transcription) key to start a live session.',
        ],
        [
          'rejected',
          'rejected',
          'Still needed: new keys for Deepgram (transcription) and Anthropic (cues).',
          'Replace the rejected Deepgram (transcription) and Anthropic (cues) keys to start a live session.',
        ],
      ] as const) {
        await emit(page, deepgram, anthropic);
        await expect(needed).toHaveText(still);
        await press(page, 'Next: Permissions');
        await press(page, 'Next: First session');
        await expect(reason).toHaveText(start);
        expect(
          await page.evaluate(
            () => document.documentElement.scrollWidth - innerWidth,
          ),
        ).toBeLessThanOrEqual(0);
        await press(page, 'Add keys in Step 2');
      }
    });

    test('leaving setup without keys does not say it is complete', async ({
      page,
    }) => {
      await standIn(page, '/?live-from-keys&keys=none');
      await press(page, 'Next: Your keys');
      await press(page, 'Next: Permissions');
      await press(page, 'Next: First session');
      await press(page, 'Go to the notebook');
      await expect(
        page.getByText('Setup closed. A session can’t start yet.'),
      ).toBeAttached();
      await expect(page.getByText('Setup complete.')).toHaveCount(0);
    });
  });

for (const width of [1320, 390])
  test(`at ${width}px a session's header says that it is the microphone that is off`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await standIn(page, '/?live');
    await startLive(page);
    await page.evaluate(() =>
      window.microphoneTest.send({ status: 'off', canStart: true }),
    );
    const status = page
      .getByRole('region', { name: 'Microphone', exact: true })
      .locator('.microphone-status');
    await expect(status).toHaveText('Microphone off');
    await expect(status).toBeInViewport({ ratio: 1 });
    expect(
      await status.evaluate((element) => {
        const range = document.createRange();
        range.selectNodeContents(element);
        return {
          lines: new Set(
            [...range.getClientRects()].map((box) => Math.round(box.top)),
          ).size,
          page: document.documentElement.scrollWidth - innerWidth,
        };
      }),
    ).toEqual({ lines: 1, page: 0 });
  });
