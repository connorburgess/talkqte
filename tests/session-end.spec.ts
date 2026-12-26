import { expect, test, type Page } from '@playwright/test';
import { holdKey } from './fixtures/held-keys';
import type {} from './fixtures/native-microphone';
import { firstLine, standIn, startLive } from './fixtures/stand-in';

// Fictional checks for the notebook confirmation and companion stop prompts.

async function notebook(page: Page) {
  await page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-microphone.ts',
      ),
    });
  });
  await page.goto('/?live&keys=set');
  await page
    .getByRole('button', { name: 'Start live session', exact: true })
    .click();
  await expect(stop(page)).toBeEnabled();
}
const stop = (page: Page) =>
  page.getByRole('button', { name: 'Stop live session', exact: true });
const question = (page: Page) =>
  page.getByRole('group', { name: 'End this meeting?' });
const keep = (page: Page) =>
  page.getByRole('button', { name: 'Keep the meeting going', exact: true });
const end = (page: Page) =>
  page.getByRole('button', { name: /^End (and save|meeting)$/ });
const calls = (page: Page) => page.evaluate(() => window.microphoneTest.calls);

test('Stop live session asks first; the safe answer has focus, and Keep or Escape leave the meeting running', async ({
  page,
}) => {
  await notebook(page);
  await stop(page).click();
  await expect(question(page)).toBeVisible();
  await expect(question(page)).toContainText(
    'Transcription and cues stop for the rest of the call',
  );
  await expect(question(page)).toContainText('use Pause cues');
  // A plain button: no aria-expanded, so Windows UI Automation offers Invoke.
  await expect(stop(page)).not.toHaveAttribute('aria-expanded');
  // A stray Enter keeps the meeting going.
  await expect(keep(page)).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(question(page)).toHaveCount(0);
  await expect(stop(page)).toBeFocused();
  expect(await calls(page)).not.toContain('stop_capture');

  // Escape does the same.
  await stop(page).click();
  await expect(keep(page)).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(question(page)).toHaveCount(0);
  await expect(stop(page)).toBeFocused();
  expect(await calls(page)).not.toContain('stop_capture');
  await expect(page.locator('.session-strip')).toContainText(
    'Live session in progress',
  );
});

test('End and save stops the session through the scoped Stop and keeps the meeting', async ({
  page,
}) => {
  await notebook(page);
  await stop(page).click();
  await end(page).click();
  await expect
    .poll(() => page.evaluate(() => window.captureTest.stopSaves))
    .toEqual([true]);
  const sent = await calls(page);
  expect(sent).toContain('stop_capture');
  expect(sent).not.toContain('stop_live_session');
  await expect(
    page.getByRole('button', { name: 'Start live session', exact: true }),
  ).toBeEnabled();
});

test('the menu bar Stop session… opens the question in the notebook and never ends the meeting by itself', async ({
  page,
}) => {
  await notebook(page);
  await page.evaluate(() => window.captureTest.menuBarStop());
  await expect(question(page)).toBeVisible();
  await expect(keep(page)).toBeFocused();
  expect(await calls(page)).not.toContain('stop_capture');
  await keep(page).click();
  await expect(question(page)).toHaveCount(0);
});

for (const place of ['Settings', 'Meetings'] as const) {
  test(`the menu bar Stop session… asks once when ${place} is open`, async ({
    page,
  }) => {
    await notebook(page);
    const open = (name: string) =>
      page.getByRole('button', { name, exact: true }).click();
    const strip = page.getByRole('region', { name: 'Session', exact: true });
    await expect(strip).toHaveClass(/is-unified/);
    await open(place);
    // The notebook's own Stop is gone; Meetings shows another one.
    await expect(page.locator('.session-strip.is-unified')).toHaveCount(0);
    await page.evaluate(() => window.captureTest.menuBarStop());
    await expect(question(page)).toBeVisible();
    await expect(keep(page)).toBeFocused();
    expect(await calls(page)).not.toContain('stop_capture');
    await keep(page).click();
    await expect(question(page)).toHaveCount(0);
    // An answered request does not ask again on the way back.
    await open(place);
    await open('Notebook');
    await expect(stop(page)).toBeVisible();
    await expect(question(page)).toHaveCount(0);
  });
}

test('a menu bar Stop with nothing running does not ask in the next session', async ({
  page,
}) => {
  await notebook(page);
  await stop(page).click();
  await end(page).click();
  const start = page.getByRole('button', {
    name: 'Start live session',
    exact: true,
  });
  await expect(start).toBeEnabled();
  await page.evaluate(() => window.captureTest.menuBarStop());
  await start.click();
  await expect(stop(page)).toBeVisible();
  await expect(question(page)).toHaveCount(0);
});

for (const size of ['standard', 'large'] as const) {
  test(`the ${size} bar has no Stop and the dock explains missing final lines and both stop deadlines`, async ({
    page,
  }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.setViewportSize({
      width: 320,
      height: size === 'large' ? 276 : 232,
    });
    await standIn(page, '/?window=cue&live');
    await startLive(page);
    if (size === 'large')
      await page.evaluate(() => window.liveTest.setQuestionSize('large'));
    async function checkFit() {
      await page.evaluate(() => document.fonts.ready.then(() => true));
      const clipped = await page
        .locator('.call-end-prompt, .call-end-prompt *')
        .evaluateAll((nodes) =>
          nodes
            .filter((node) => {
              const rect = node.getBoundingClientRect();
              return (
                rect.top < 0 ||
                rect.left < 0 ||
                rect.right > innerWidth ||
                rect.bottom > innerHeight ||
                (node instanceof HTMLElement &&
                  (node.scrollWidth > node.clientWidth ||
                    // A fractional line box can round up by one pixel.
                    node.scrollHeight > node.clientHeight + 1))
              );
            })
            .map((node) => node.className),
        );
      expect(clipped).toEqual([]);
    }
    await expect(
      page.getByRole('button', { name: /Stop|Turn off|End/ }),
    ).toHaveCount(0);
    await page.evaluate(
      (line) =>
        window.liveTest.publish({
          callEndPrompt: { id: 21, reason: 'noSpeech', autoSaveMinutes: 5 },
          transcript: [
            { id: 't1-0-0', atMs: 1_500, speaker: 'You', text: line },
          ],
        }),
      firstLine,
    );
    const card = page.getByRole('region', {
      name: 'No final transcript lines',
    });
    await expect(card).toBeVisible();
    await expect(card).toHaveAccessibleDescription(
      'None in 10 min. Transcription may have stalled. Stops and tries to save after 5 min unless a final line arrives.',
    );
    await expect(card.getByRole('status')).toHaveText(
      'No final transcript lines',
    );
    await checkFit();
    // Neither answer takes focus when the card appears.
    await expect(
      card.getByRole('button', { name: 'Stop & save' }),
    ).not.toBeFocused();
    await expect(
      card.getByRole('button', { name: 'Keep recording' }),
    ).not.toBeFocused();
    expect(
      await page.evaluate(
        () =>
          document.querySelector('main')!.scrollHeight <= innerHeight &&
          document.documentElement.scrollWidth <= innerWidth,
      ),
    ).toBe(true);
    // Keep recording is one press.
    await card.getByRole('button', { name: 'Keep recording' }).click();
    await expect(card).toHaveCount(0);
    expect(
      await page.evaluate(() => window.captureTest.callEndPromptAnswers),
    ).toEqual([{ id: 21, answer: 'keepRecording' }]);
    expect(await page.evaluate(() => window.liveTest.session().status)).toBe(
      'running',
    );

    // A Call ended card withdrawn by the native side (call resumed) leaves
    // the session running with nothing answered.
    await page.evaluate(() =>
      window.liveTest.publish({
        callEndPrompt: { id: 22, reason: 'callEnded', autoSaveMinutes: 1 },
      }),
    );
    const ended = page.getByRole('region', { name: 'Call ended' });
    await expect(ended).toHaveAccessibleDescription(
      'Camera and mic look inactive. Stops and tries to save after 45 sec unless activity resumes.',
    );
    await checkFit();
    await page.evaluate(() =>
      window.liveTest.publish({ callEndPrompt: undefined }),
    );
    await expect(ended).toHaveCount(0);
    expect(await page.evaluate(() => window.liveTest.session().status)).toBe(
      'running',
    );
  });
}

test('Enter held on Stop asks once and stays on the safe answer', async ({
  page,
}) => {
  await notebook(page);
  await stop(page).focus();
  // Each repeat used to answer the question or ask it again.
  await page.evaluate(() => {
    const asked = () => !!document.querySelector('#end-session-confirm');
    let last = asked();
    let count = 0;
    new MutationObserver(() => {
      if (asked() === last) return;
      last = !last;
      document.body.dataset.changes = String(++count);
    }).observe(document.body, { childList: true, subtree: true });
  });
  await holdKey(page);
  await expect(keep(page)).toBeFocused();
  await expect(page.locator('body')).toHaveAttribute('data-changes', '1');
  expect(await calls(page)).not.toContain('stop_capture');
});
