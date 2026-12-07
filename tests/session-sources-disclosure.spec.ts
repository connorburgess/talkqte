import { expect, test } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

// With the person's own keys, cues are approved at Start and the processing
// review never shows, so Start, Approved sources and the session's status
// line name what is heard, in the review's own words. A session left with
// its call audio alone says Stop releases that, and Stop is a plain button
// that assistive and automated tools can press. Fictional stand-in only: no
// device, stream, key or provider is involved.

const windowsSystem = 'Windows system audio (all apps except TalkQTE)';

test('Start names the system audio it sends, on Windows and on macOS', async ({
  page,
}) => {
  for (const [query, os] of [
    ['&platform=windows', 'Windows'],
    ['', 'macOS'],
  ] as const) {
    await standIn(page, `/?live-from-keys&start-sources${query}`);
    const session = page.getByRole('region', { name: 'Session', exact: true });
    // Under the heading, in a few words; the full sentence is in the details.
    const details = session.locator('.session-ready-details');
    await expect(
      details
        .locator('summary')
        .getByText(
          'Sends mic and system audio to Deepgram, recent lines to Anthropic',
          {
            exact: true,
          },
        ),
    ).toBeVisible();
    await details.locator('summary').click();
    await expect(
      details.getByText(
        `Start sends your microphone and ${os} system audio (all apps except TalkQTE) to Deepgram; recent lines to Anthropic.`,
        { exact: true },
      ),
    ).toBeVisible();
    await expect(session).not.toContainText('Start sends session audio');
  }
});

test('Approved sources and the status line name the transcription stream, and a call-audio-only session releases the call audio', async ({
  page,
}) => {
  await standIn(page, '/?live&processor&audio&platform=windows');
  await page.evaluate(() => window.liveTest.start());
  await page.evaluate(
    (heard) =>
      Promise.all([
        window.liveTest.publish({
          sources: {
            microphone: true,
            application: 'System audio',
            applicationAttached: true,
            heard,
          },
        }),
        window.liveTest.setProcessing({ audioSources: heard }),
      ]),
    `your microphone and ${windowsSystem}`,
  );
  const session = page.getByRole('region', { name: 'Session', exact: true });
  await expect(session).toContainText(`Your microphone and ${windowsSystem} ·`);
  const approved = page.locator('details.processing-approved');
  await approved
    .getByText('Approved sources for this session', { exact: true })
    .click();
  await expect(approved).toContainText(
    `Transcription · Deepgram: your microphone and ${windowsSystem}`,
  );
  await expect(page.locator('body')).toContainText(
    'Use Stop live session above to release the microphone.',
  );

  // The microphone did not start: only the call audio is heard.
  await page.evaluate(
    (heard) =>
      Promise.all([
        window.liveTest.publish({
          sources: {
            microphone: false,
            application: 'System audio',
            applicationAttached: true,
            microphoneUnavailable: 'not_started',
            heard,
          },
        }),
        window.liveTest.setProcessing({ audioSources: heard }),
      ]),
    windowsSystem,
  );
  await expect(session).toContainText(
    'Call audio only · microphone unavailable',
  );
  await expect(approved).toContainText(
    `Transcription · Deepgram: ${windowsSystem}`,
  );
  await expect(approved).not.toContainText('your microphone and');
  await expect(page.locator('body')).toContainText(
    'Pause and Turn off cues leave the call audio and transcript on until Stop. Use Stop live session above to release the call audio.',
  );
  await expect(page.locator('body')).not.toContainText(
    'release the microphone',
  );
});

test('Stop live session and End meeting are plain, named buttons', async ({
  page,
}) => {
  await standIn(page, '/?live&processor&platform=windows');
  await page.evaluate(() => window.liveTest.start());
  const stop = page.getByRole('button', {
    name: 'Stop live session',
    exact: true,
  });
  await expect(stop).toHaveRole('button');
  await expect(stop).toHaveAccessibleName('Stop live session');
  // aria-expanded makes Windows UI Automation offer ExpandCollapse instead
  // of Invoke, which an automated Stop could not press.
  await expect(stop).not.toHaveAttribute('aria-expanded');
  await expect(stop).not.toHaveAttribute('aria-haspopup');
  await stop.click();
  const question = page.getByRole('group', { name: 'End this meeting?' });
  await expect(question).toBeVisible();
  const keep = question.getByRole('button', {
    name: 'Keep the meeting going',
  });
  await expect(keep).toBeFocused();
  const end = question.getByRole('button', {
    name: /^End (meeting|and save)$/,
  });
  await expect(end).toHaveRole('button');
  await expect(end).not.toHaveAttribute('aria-expanded');
  await end.click();
  await expect(question).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Stop live session' }),
  ).toHaveCount(0);
});
