// What a new person meets first, and getting ready for a meeting: where the
// keyboard is after each press, errors that are in sight, and sentences that
// are true. Fictional stand-ins only: no file chooser, account, microphone,
// provider or network request.
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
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
      await expect(files).toBeFocused();

      await answer(page, 'list_kept_meetings_for_context', {
        refusal: 'Saved meetings could not be read.',
      });
      const saved = button('Choose saved meetings');
      await saved.press('Enter');
      await expect(saved).toBeDisabled();
      await expect(saved).toBeFocused();

      const path = button('Use a local file path');
      await path.press('Enter');
      await button('Cancel file path').press('Enter');
      await expect(path).toBeFocused();
      await answer(page, 'read_context_file_path', {
        refusal: 'The file could not be read.',
      });
      await path.press('Enter');
      const field = page.getByLabel('Local notes file path');
      await field.fill('/fictional/garden.md');
      await field.press('Enter');
      await expect(path).toBeDisabled();
      await expect(path).toBeFocused();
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
