// The Notebook just before and just after a call: what comes first, where the
// keyboard goes and what the page says. Fictional stand-in only: no
// microphone, provider or network.
import { expect, test, type Locator, type Page } from '@playwright/test';
import { doubleClickInPlace } from './fixtures/held-keys';
import type {} from './fixtures/native-meeting-history';
import { standIn, startLive } from './fixtures/stand-in';

const line = { atMs: 4_000, text: 'Fictional: the gate needs a new latch.' };
const button = (page: Page, name: string) =>
  page.getByRole('button', { name, exact: true });
const offer = (page: Page) =>
  page.getByRole('region', { name: 'Keep this meeting?' });
const black = (page: Page) => page.locator('.primary-button:visible');
const count = (page: Page, command: string) =>
  page.evaluate(
    (name) =>
      window.microphoneTest.calls.filter((call) => call === name).length,
    command,
  );
/** Longer than a second press is taken for the first. */
const settled = (page: Page) => page.waitForTimeout(650);

/** A fictional session with one line, running. */
async function running(page: Page, mode: 'auto' | 'ask' | 'off' = 'auto') {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await standIn(page, '/?live');
  await page.evaluate(
    (mode) => window.historyTest.setAfterSessionKeep(mode),
    mode,
  );
  await startLive(page);
  await page.evaluate(
    (said) =>
      window.liveTest.publish({
        transcript: [{ id: 't1', speaker: 'You', ...said }],
      }),
    line,
  );
}
/** Ended with the keyboard, by the notebook's own question. */
async function endAndSave(page: Page) {
  await button(page, 'Stop live session').click();
  await button(page, 'End and save').focus();
  await page.keyboard.press('Enter');
}
/** Ended by the app itself, so the after-session setting decides. */
const endsByItself = (page: Page) =>
  page.evaluate(() => window.liveTest.publish({ status: 'ended' }));

test.describe('the call that just ended comes first', () => {
  for (const width of [390, 1320])
    test(`a saved call is opened by the one main button, which has the keyboard, at ${width}px`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 880 });
      await running(page);
      await endAndSave(page);
      const open = button(page, 'Open in Meetings');
      await expect(open).toBeFocused();
      await expect(open).toHaveAccessibleDescription(/^Saved “Meeting, .*”$/);
      await expect(button(page, 'Generate notes')).toBeEnabled();
      await expect(black(page)).toHaveText(['Open in Meetings']);
      await expect(button(page, 'Start live session')).toBeInViewport();
      await settled(page);
      await page.keyboard.press('Enter');
      await expect(
        page.getByText('Fictional: the gate needs a new latch.').first(),
      ).toBeVisible();
      await expect(
        page.getByRole('button', { name: 'Meetings', exact: true }),
      ).toHaveAttribute('aria-current', 'page');
      expect(await count(page, 'start_live_session')).toBe(0);
    });

  test('Start is still one press away after a call', async ({ page }) => {
    await running(page);
    await endAndSave(page);
    await expect(button(page, 'Open in Meetings')).toBeFocused();
    await button(page, 'Start live session').click();
    await expect.poll(() => count(page, 'start_live_session')).toBe(1);
  });

  test('before a call Start is the main button', async ({ page }) => {
    await standIn(page, '/?live');
    await expect(black(page)).toHaveText(['Start live session']);
  });

  test('while the choice is open, the button that saves is the main one, and then the saved meeting is', async ({
    page,
  }) => {
    await running(page, 'ask');
    await endsByItself(page);
    await expect(black(page)).toHaveText(['Keep meeting']);
    await button(page, 'Keep meeting').focus();
    await page.keyboard.press('Enter');
    await expect(button(page, 'Open in Meetings')).toBeFocused();
    await expect(black(page)).toHaveText(['Open in Meetings']);
  });

  test('a save that fails leaves the keyboard on the button that saves', async ({
    page,
  }) => {
    await running(page);
    await page.evaluate(() => {
      window.historyTest.setUnsaved({ copyWaits: true });
      window.historyTest.failNext('The meeting could not be saved.');
    });
    await endAndSave(page);
    await expect(button(page, 'Keep meeting')).toBeFocused();
    await expect(black(page)).toHaveText(['Keep meeting']);
  });

  test('a meeting that is only in memory has its export as the main button', async ({
    page,
  }) => {
    await running(page, 'off');
    await endsByItself(page);
    await expect(black(page)).toHaveText(['Export Markdown…']);
    await expect(button(page, 'Start live session')).toHaveClass(
      /secondary-button/,
    );
  });

  test('a double click on Keep meeting does not press what moves under it', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 390, height: 880 });
    await running(page, 'ask');
    await endsByItself(page);
    await expect(button(page, 'Generate notes')).toBeEnabled();
    // Whatever the layout brings under the pointer, the press is not its own.
    await page.evaluate(() => {
      document.body.dataset.presses = '';
      document.addEventListener('click', (event) => {
        const on = (event.target as Element).closest('button');
        document.body.dataset.presses += `${on?.textContent ?? 'page'};`;
      });
    });
    await doubleClickInPlace(page, button(page, 'Keep meeting'));
    await expect(button(page, 'Open in Meetings')).toBeVisible();
    await expect(page.locator('body')).toHaveAttribute(
      'data-presses',
      'Keep meeting;',
    );
  });
});

/** Before it in the document, which is the order of reading and of Tab, and
 * not below it on the screen. */
async function comesBefore(first: Locator, second: Locator) {
  await expect(first).toBeVisible();
  await expect(second).toBeVisible();
  expect(
    await first.evaluate(
      (a, b) =>
        !!(
          a.compareDocumentPosition(b as Node) &
          Node.DOCUMENT_POSITION_FOLLOWING
        ),
      await second.elementHandle(),
    ),
  ).toBe(true);
  const [a, b] = [(await first.boundingBox())!, (await second.boundingBox())!];
  expect(a.y).toBeLessThanOrEqual(b.y + 1);
}

const WAITS =
  'Not saved — a copy stays on this Mac until you save or discard it.';
const IN_MEMORY =
  'In memory until you quit or start another session, unless you save or export it.';

test.describe('a recovery copy that waits is saved or discarded', () => {
  /** Don't save is chosen, and the save that End and save asked for failed.
   * The stand-in tries none under that choice, so it only says what waits. */
  async function waiting(page: Page) {
    await running(page, 'off');
    await page.evaluate(() =>
      window.historyTest.setUnsaved({ copyWaits: true }),
    );
    await endAndSave(page);
    await expect(page.getByText(WAITS)).toBeVisible();
  }
  const keeps = (page: Page) =>
    page.evaluate(
      () =>
        window.historyTest.calls.filter(
          ({ command }) => command === 'keep_meeting_in_history',
        ).length,
    );

  test('under Don’t save it can be saved, and the choice stays', async ({
    page,
  }) => {
    await waiting(page);
    await expect(offer(page)).toBeVisible();
    const footer = page.locator('.notebook-footer');
    await expect(footer).toHaveText(
      'An unencrypted recovery copy stays on this Mac until you save or discard it. It doesn’t include later changes.',
    );
    // Nothing is saved until it is asked for.
    expect(await keeps(page)).toBe(0);
    await offer(page).getByRole('button', { name: 'Keep meeting' }).click();
    await expect(button(page, 'Open in Meetings')).toBeVisible();
    expect(
      await page.evaluate(() => window.historyTest.meetings()),
    ).toHaveLength(1);
    expect(
      await page.evaluate(() =>
        window.historyTest.calls.filter(
          ({ command }) => command === 'set_after_session_keep',
        ),
      ),
    ).toEqual([]);

    // The next one is left unsaved, as chosen, and not offered.
    await page.evaluate(() => window.historyTest.setUnsaved({}));
    await startLive(page);
    await page.evaluate(
      (said) =>
        window.liveTest.publish({
          transcript: [{ id: 't2', speaker: 'You', ...said }],
        }),
      line,
    );
    await endsByItself(page);
    await expect(footer).toHaveText(IN_MEMORY);
    await expect(offer(page)).toHaveCount(0);
    expect(
      await page.evaluate(() => window.historyTest.meetings()),
    ).toHaveLength(1);
  });

  test('under Don’t save it can be discarded, after a question', async ({
    page,
  }) => {
    await waiting(page);
    const discard = offer(page).getByRole('button', { name: 'Discard…' });
    await discard.click();
    const question = page.getByRole('group', {
      name: 'Return to Notebook home?',
    });
    await expect(question).toContainText(
      'deletes its transcript, notes and any audio',
    );
    await question.getByRole('button', { name: 'Stay' }).click();
    await expect(discard).toBeFocused();
    expect(await page.evaluate(() => window.liveTest.homeAnswers())).toEqual(
      [],
    );
    await settled(page);
    await discard.click();
    await settled(page);
    await question
      .getByRole('button', { name: 'Discard & return home' })
      .click();
    await expect(
      page.getByRole('heading', { name: 'Ready for a meeting' }),
    ).toBeVisible();
    expect(await page.evaluate(() => window.liveTest.homeAnswers())).toEqual([
      true,
    ]);
    expect(await page.evaluate(() => window.historyTest.meetings())).toEqual(
      [],
    );
  });

  test('a resumed part that waits updates the meeting it continues', async ({
    page,
  }) => {
    await running(page, 'off');
    await page.evaluate(() =>
      window.historyTest.setUnsaved({ copyWaits: true, updatesSaved: true }),
    );
    await endsByItself(page);
    const part = page.getByRole('region', { name: 'Keep the resumed part?' });
    await expect(part).toContainText('Updates the saved meeting it continues.');
    // That meeting has its title already.
    await expect(part.getByRole('textbox')).toHaveCount(0);
    await expect(part.getByRole('button')).toHaveText([
      'Update saved meeting',
      'Discard…',
    ]);
    await part.getByRole('button', { name: 'Update saved meeting' }).click();
    await expect.poll(() => keeps(page)).toBe(1);
  });
});

test.describe('what needs an answer comes directly under the session', () => {
  for (const width of [390, 1320]) {
    test(`Keep this meeting? comes before the notes card at ${width}px`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 880 });
      await running(page, 'ask');
      await endsByItself(page);
      await comesBefore(page.locator('.session-strip'), offer(page));
      await comesBefore(offer(page), page.locator('.meeting-notes'));
    });

    test(`Unsaved meeting found comes before the calendar at ${width}px`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 880 });
      await page.addInitScript(
        (meeting) => Object.assign(window, { standInRecovery: meeting }),
        {
          title: 'Fictional orchard planning',
          startedAtMs: Date.UTC(2026, 10, 30, 14, 5),
          durationMs: 1_260_000,
          sources: 'microphone',
          transcript: [line],
          notes: '',
          cues: [],
        },
      );
      await standIn(page, '/?live');
      const found = page.getByRole('region', { name: 'Unsaved meeting found' });
      await comesBefore(page.locator('.session-strip'), found);
      await comesBefore(found, page.locator('.calendar-optin-bar'));
    });
  }
});

test.describe('the page says why', () => {
  const EMPTY =
    'That session had no transcript lines or notes, so no meeting was saved.';
  const strip = (page: Page) => page.locator('.session-strip');

  test('a call in which nothing was said says that no meeting was saved, until something else is opened', async ({
    page,
  }) => {
    await standIn(page, '/?live');
    await expect(strip(page)).not.toContainText(EMPTY);
    await startLive(page);
    await endAndSave(page);
    await expect(
      page.getByRole('heading', { name: 'Ready for a meeting' }),
    ).toBeVisible();
    await expect(
      strip(page).getByRole('status').filter({ hasText: EMPTY }),
    ).toBeVisible();
    expect(await page.evaluate(() => window.historyTest.meetings())).toEqual(
      [],
    );
    await button(page, 'Meetings').click();
    await button(page, 'Notebook').click();
    await expect(
      page.getByRole('heading', { name: 'Ready for a meeting' }),
    ).toBeVisible();
    await expect(strip(page)).not.toContainText(EMPTY);
  });

  test('a call with notes and nothing said is saved, and does not say otherwise', async ({
    page,
  }) => {
    await standIn(page, '/?live');
    await startLive(page);
    await page.evaluate(() =>
      window.liveTest.publish({ notes: 'Fictional: bring the latch.' }),
    );
    await endAndSave(page);
    await expect(button(page, 'Open in Meetings')).toBeVisible();
    await expect(strip(page)).not.toContainText(EMPTY);
    // Nor once that meeting is left for the home page.
    await page
      .locator('.breadcrumb')
      .getByRole('button', { name: 'Notebook' })
      .click();
    await expect(
      page.getByRole('heading', { name: 'Ready for a meeting' }),
    ).toBeVisible();
    await expect(strip(page)).not.toContainText(EMPTY);
  });

  test('a start that is cancelled is not a call', async ({ page }) => {
    await standIn(page, '/?live');
    await page.evaluate(() => window.captureTest.holdStart());
    await button(page, 'Start live session').click();
    await button(page, 'Cancel start').click();
    await page.evaluate(() => window.captureTest.releaseStart());
    await expect(button(page, 'Start live session')).toBeEnabled();
    await expect(strip(page)).not.toContainText(EMPTY);
  });

  test('during a microphone check the reason Start waits is on the page, and only then', async ({
    page,
  }) => {
    const why = 'Start is available once the microphone check stops.';
    await standIn(page, '/?live');
    const start = button(page, 'Start live session');
    await expect(start).toBeEnabled();
    await expect(start).toHaveAccessibleDescription('');
    const under = page.locator('.session-start-group > p');
    await expect(under).toHaveCount(0);
    await button(page, 'Settings').click();
    await page
      .getByRole('navigation', { name: 'Settings sections' })
      .getByRole('link', { name: 'Capture & prompts', exact: true })
      .click();
    await page
      .getByRole('button', { name: 'Start microphone', exact: true })
      .click();
    await button(page, 'Notebook').click();
    await expect(start).toBeDisabled();
    await expect(under).toHaveText([why]);
    await expect(under).toBeVisible();
    await expect(start).toHaveAccessibleDescription(why);
    // Long enough after Start that this press is not taken for its second.
    await settled(page);
    await page
      .getByRole('button', { name: 'Stop microphone', exact: true })
      .click();
    await page.evaluate(() =>
      window.microphoneTest.send({ status: 'off', canStart: true }),
    );
    await expect(start).toBeEnabled();
    await expect(under).toHaveCount(0);
  });
});

test.describe('a waiting update', () => {
  async function withUpdate(page: Page, width: number, available = true) {
    await page.setViewportSize({ width, height: 880 });
    await page.addInitScript(
      (value) => Object.assign(window, { standInUpdates: value }),
      available
        ? {
            available: { version: '0.2.0', notes: 'Fictional notes.' },
            phase: 'available',
          }
        : {},
    );
    await standIn(page, '/?live');
  }
  const settings = (page: Page) =>
    page.getByRole('button', { name: /^Settings/ });
  const mark = (page: Page) =>
    page.getByRole('img', { name: 'Update available' });

  for (const width of [390, 760])
    test(`is marked on Settings at ${width}px`, async ({ page }) => {
      await withUpdate(page, width);
      await expect(mark(page)).toBeVisible();
      await expect(settings(page)).toHaveAccessibleName(
        'Settings Update available',
      );
      await expect(page.locator('.build-version-update')).toBeHidden();
      // Inside the button, so it is pressed with it.
      const [on, dot] = [
        (await settings(page).boundingBox())!,
        (await mark(page).boundingBox())!,
      ];
      expect(dot.x).toBeGreaterThanOrEqual(on.x);
      expect(dot.y).toBeGreaterThanOrEqual(on.y);
      expect(dot.x + dot.width).toBeLessThanOrEqual(on.x + on.width);
      // As before a session, it goes while one runs.
      await startLive(page);
      await expect(mark(page)).toHaveCount(0);
      await expect(settings(page)).toHaveAccessibleName('Settings');
    });

  test('has its notice and no second mark on a wide window', async ({
    page,
  }) => {
    await withUpdate(page, 1320);
    await expect(page.locator('.build-version-update')).toBeVisible();
    await expect(mark(page)).toHaveCount(0);
    await expect(settings(page)).toHaveAccessibleName('Settings');
  });

  test('is not claimed on a narrow window without one', async ({ page }) => {
    await withUpdate(page, 390, false);
    await expect(settings(page)).toHaveAccessibleName('Settings');
    await expect(mark(page)).toHaveCount(0);
  });
});
