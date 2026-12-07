import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import { firstLine, standIn, startLive } from './fixtures/stand-in';

// Fictional checks that ending a meeting is deliberate: only the notebook
// ends it, behind a question whose safe answer has focus, and the dock's
// Call ended card is the one exception, withdrawn by speech.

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

test('the dock has no Stop or Turn off, and a no-speech card says it saves by itself unless someone speaks', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height: 232 });
  await standIn(page, '/?window=cue&live');
  await startLive(page);
  await expect(
    page.getByRole('button', { name: /Stop|Turn off|End/ }),
  ).toHaveCount(0);
  await page.evaluate(
    (line) =>
      window.liveTest.publish({
        callEndPrompt: { id: 21, reason: 'noSpeech', autoSaveMinutes: 5 },
        transcript: [{ id: 't1-0-0', atMs: 1_500, speaker: 'You', text: line }],
      }),
    firstLine,
  );
  const card = page.getByRole('region', { name: 'No one heard for a while' });
  await expect(card).toBeVisible();
  await expect(card).toHaveAccessibleDescription(
    'Nothing transcribed for 10 min. Saves itself in about 5 min if no one speaks.',
  );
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
  await expect(ended).toContainText(
    'Camera and mic look inactive. Saves itself in about 1 min unless resumed.',
  );
  await page.evaluate(() =>
    window.liveTest.publish({ callEndPrompt: undefined }),
  );
  await expect(ended).toHaveCount(0);
  expect(await page.evaluate(() => window.liveTest.session().status)).toBe(
    'running',
  );
});
