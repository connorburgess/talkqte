import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

// The local audio recording setting and what says it is on. Fictional
// stand-in only: nothing is captured, recorded or written. The recorder
// itself is tested in Rust with synthetic audio.

async function openNative(page: Page, query = '/?live&keys=set') {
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
  await page.goto(query);
}

const CONSENT =
  'recording other people can require their consent, and telling them is your responsibility';

test('the setting is off by default, says where audio is kept and whose responsibility consent is', async ({
  page,
}) => {
  await openNative(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  // Live transcription says whether audio is written to disk, by the setting.
  const transcription = page.locator('#live-transcription').locator('..');
  const notKept =
    'Audio is not written to disk unless local audio recording is on (off by default).';
  const kept =
    'Local audio recording is on, so each session’s audio is also kept on this Mac.';
  await expect(transcription).toContainText(notKept);
  await expect(transcription).not.toContainText('never written to disk');
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts' })
    .click();
  const toggle = page.getByRole('switch', {
    name: 'Keep a local audio recording of each session',
  });
  await expect(toggle).not.toBeChecked();
  await expect(toggle).toHaveAccessibleDescription(new RegExp(CONSENT));
  await expect(toggle).toHaveAccessibleDescription(
    /only on this Mac, never uploaded by TalkQTE, and deleted with the meeting/,
  );
  await toggle.check();
  await expect(toggle).toBeChecked();
  await expect(transcription).toContainText(kept);
  await expect(transcription).not.toContainText(notKept);
  // No dialog and no acknowledgement: the choice is the person's, once.
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.getByRole('alertdialog')).toHaveCount(0);
  const axe = await new AxeBuilder({ page })
    .include('#settings-capture')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .disableRules(['color-contrast'])
    .analyze();
  expect(axe.violations).toEqual([]);
  await toggle.uncheck();
  await expect(toggle).not.toBeChecked();
  await expect(transcription).toContainText(notKept);
});

test('with recording on, idle shows future-tense copy without a live mark, and a live session shows it is recording', async ({
  page,
}) => {
  await openNative(page);
  const details = page.locator('.session-ready-details');
  const summary = details.locator('summary');
  const line = summary.getByText('Saves audio on Start', {
    exact: true,
  });
  await expect(summary).toHaveText('Details');
  await expect(line).toHaveCount(0);
  await expect(page.getByText(/Recording on/)).toHaveCount(0);
  await expect(page.locator('.session-ready-recording-mark')).toHaveCount(0);

  await page.evaluate(() => window.liveTest.publish({ recordAudio: true }));
  await expect(line).toBeVisible();
  await expect(page.getByText(/Recording on/)).toHaveCount(0);
  await expect(page.locator('.session-ready-recording-mark')).toHaveCount(0);
  await expect(page.locator('.session-recording-dot')).toHaveCount(0);
  await expect(
    page.getByText('Recording audio on this Mac', { exact: true }),
  ).toHaveCount(0);
  await summary.click();
  // Said once, under the heading, not repeated in the details.
  await expect(details).toContainText('Start begins capture');
  await expect(details.locator('.session-details-body')).not.toContainText(
    /Audio recording|Recording on|Saves audio on Start/,
  );
  await summary.click();
  await expect(line).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);

  await page.evaluate(() =>
    window.liveTest.publish({
      live: true,
      status: 'running',
      recordAudio: true,
      recording: { on: true },
    }),
  );
  await expect(line).toHaveCount(0);
  await expect(
    page.getByText('Recording audio on this Mac', { exact: true }),
  ).toBeVisible();
  await expect(
    page.locator('.session-recording .session-recording-dot'),
  ).toBeVisible();
  // A write failure is said once, and the session carries on.
  await page.evaluate(() =>
    window.liveTest.publish({
      recording: {
        on: false,
        stopped: "the recording could not be written to this Mac's disk.",
      },
    }),
  );
  await expect(
    page.getByText(
      "Audio recording stopped: the recording could not be written to this Mac's disk. The transcript continues.",
    ),
  ).toBeVisible();
  await expect(
    page.getByText('Recording audio on this Mac', { exact: true }),
  ).toHaveCount(0);
  await expect(page.locator('.session-strip')).toContainText(
    'Live session in progress',
  );
});

test('the dock shows a recording dot and label only while it records', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 76 });
  await openNative(page, '/?window=cue&live');
  await page.evaluate(() => window.liveTest.start());
  await page.evaluate(() =>
    window.microphoneTest.send({ status: 'listening', activity: 'active' }),
  );
  const dot = page.getByRole('img', { name: 'Recording audio on this Mac' });
  await expect(dot).toHaveCount(0);
  await page.evaluate(() => window.liveTest.publish({ recordingAudio: true }));
  await expect(dot).toBeVisible();
  await expect(page.locator('.companion-recording-label')).toHaveText('Rec');
  // A cue-state word takes the room of "Rec"; the dot stays.
  await page.evaluate(() => window.liveTest.publish({ cuesPaused: true }));
  await expect(page.locator('.companion-recording-label')).toHaveCount(0);
  await expect(dot).toBeVisible();
  await page.evaluate(() => window.liveTest.publish({ cuesPaused: false }));
  await page.evaluate(() => window.liveTest.publish({ recordingAudio: false }));
  await expect(dot).toHaveCount(0);
});

test('in Ask mode, the Keep card notes when this session recorded audio', async ({
  page,
}) => {
  await openNative(page, '/');
  await page.evaluate(async () => {
    window.historyTest.setAfterSessionKeep('ask');
    await window.liveTest.publish({
      live: true,
      status: 'running',
      recordAudio: true,
      recording: { on: true, captured: true },
    });
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 60_000,
      transcript: [
        { id: 't1-0-0', atMs: 1_000, speaker: 'You', text: 'Fictional line.' },
      ],
      sources: { microphone: true },
      recording: { on: false, captured: true },
      cue: null,
    });
  });
  const offer = page.getByRole('region', { name: 'Keep this meeting?' });
  await expect(offer).toContainText(
    'Saves the transcript, your notes and Focus lines, the cues shown, any live topics, meeting notes, and this session’s audio recording on this Mac. Note reminders are left out.',
  );
  await expect(offer).not.toContainText('never audio');
});
