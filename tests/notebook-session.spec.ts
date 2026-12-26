import { expect, test } from '@playwright/test';
import {
  cue,
  firstCue,
  firstLine,
  liveCue,
  standIn,
  startLive,
} from './fixtures/stand-in';

// The notebook before, during and after a session, on the fictional native
// stand-in: no device, model or transcription is involved, so these establish
// what the notebook shows and offers, not capture.

const title = (page: import('@playwright/test').Page) =>
  page.getByRole('heading', { level: 1 });
const session = (page: import('@playwright/test').Page) =>
  page.getByRole('region', { name: 'Session', exact: true });

test('before a session, a build without live transcription says plainly that it cannot show a cue', async ({
  page,
}) => {
  await standIn(page);
  await expect(title(page)).toHaveText('No session yet');
  await expect(session(page)).toContainText(
    'Nothing is captured. This build has no live transcription.',
  );
  await expect(
    page.getByRole('button', { name: 'Start live session' }),
  ).toHaveCount(0);
  await expect(
    page.getByRole('complementary', { name: 'Question companion' }),
  ).toContainText(
    'Live cues are unavailable. Check Settings for provider status and live-session setup requirements.',
  );
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await expect(page.getByRole('tabpanel')).toContainText(
    'No transcript yet.Lines appear here during a live session.',
  );
  await expect(page.locator('.notebook-footer')).toHaveText(
    'Notes stay until you quit. Meetings save locally on Stop; change this in Settings.',
  );
  // No session clock and nothing fictional: this is the person's own notebook.
  await expect(page.locator('.session-clock')).toHaveCount(0);
  await expect(page.locator('.session-state .status-dot')).toHaveCount(0);
  await expect(page.locator('body')).not.toContainText(/demo|fictional/i);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(page.locator('body')).not.toContainText(/demo|fictional/i);
});

test('before a session, the notebook never says nothing is captured while the microphone check or an application source is on', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await expect(title(page)).toHaveText('Ready for a meeting');
  await expect(session(page)).not.toContainText('Nothing is captured');
  await expect(session(page)).not.toContainText('Audio & headphones tip');
  await page.evaluate(() =>
    window.microphoneTest.send({
      status: 'listening',
      activity: 'active',
      canStart: false,
    }),
  );
  await expect(session(page)).toContainText(
    'No live session. Mic check is on; nothing is recorded or transcribed.',
  );
  await expect(session(page)).not.toContainText('Nothing is being captured');
  // A denied permission leaves the check failed and released: Settings
  // says Unavailable, and the notebook hides the active bar and must not call the check on.
  await page.evaluate(() =>
    window.microphoneTest.send({
      status: 'error',
      activity: 'quiet',
      canStart: true,
      message: 'Check microphone permission in System Settings.',
    }),
  );
  await expect(
    page.getByRole('region', { name: 'Microphone', exact: true }),
  ).toHaveCount(0);
  await expect(title(page)).toHaveText('Ready for a meeting');
  await expect(session(page)).not.toContainText('microphone check above is on');
  await expect(session(page)).not.toContainText('Nothing is captured');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  await expect(
    page
      .getByRole('region', { name: 'Microphone', exact: true })
      .getByRole('status'),
  ).toHaveText('Unavailable');
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  // While a failed device is still being released, it is not called off.
  await page.evaluate(() =>
    window.microphoneTest.send({ status: 'error', canStart: false }),
  );
  await expect(session(page)).toContainText(
    'No live session. Releasing microphone; see above.',
  );
  await expect(session(page)).not.toContainText('Nothing is being captured');
  await page.evaluate(() =>
    window.microphoneTest.send({
      status: 'off',
      canStart: true,
      message: null,
    }),
  );
  await expect(title(page)).toHaveText('Ready for a meeting');
  await expect(session(page)).not.toContainText('Nothing is captured');
  await page.evaluate(() =>
    window.captureTest.send({
      source: {
        phase: 'stopping',
        mayBeCapturing: true,
        stalled: false,
        canRetry: false,
        application: 'Fictional player',
        problem: null,
        operation: 'fictional-operation',
        sourceSession: false,
      },
    }),
  );
  await expect(session(page)).toContainText(
    'No live session. Selected app audio may still be capturing; see Cue processing above.',
  );
  await expect(session(page)).not.toContainText('Nothing is being captured');
});

test('a session runs from Start to Stop, and what remains afterwards is stated', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await page
    .getByRole('textbox', { name: 'Meeting notes' })
    .fill('Fictional note: ask about the welcome guide.');
  await expect(title(page)).toHaveText('Ready for a meeting');
  await expect(session(page)).not.toContainText('Nothing is captured');
  await session(page)
    .getByRole('button', { name: 'Start live session' })
    .click();
  await expect(title(page)).toHaveText('Live session in progress');
  await expect(page.locator('.session-clock')).toHaveText('0:00');
  await expect(session(page)).toContainText(
    'Your microphone · audio not recorded',
  );
  await expect(
    session(page).getByRole('button', { name: 'Start live session' }),
  ).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Export Markdown…', exact: true }),
  ).toHaveCount(0);
  await page.evaluate(
    ([text, question]) => window.liveTest.say(text, question),
    [firstLine, firstCue],
  );
  await expect(page.locator('.session-clock')).toHaveText('0:01');
  await expect(page.getByRole('heading', { name: firstCue })).toBeVisible();
  // Notes written before the session are still there during it.
  await expect(
    page.getByRole('textbox', { name: 'Meeting notes' }),
  ).toHaveValue('Fictional note: ask about the welcome guide.');
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .first()
    .click();
  await page.getByRole('button', { name: /^End (and save|meeting)$/ }).click();
  await page.evaluate(() => window.captureTest.finishStop());
  await expect(title(page)).toHaveText('Live session ended');
  await expect(page.locator('.session-clock')).toHaveCount(0);
  await expect(session(page)).not.toContainText('Length ');
  await expect(session(page).locator('.session-badge.is-saved')).toHaveText(
    'Saved',
  );
  await expect(
    session(page).getByRole('button', { name: 'Open in Meetings' }),
  ).toBeVisible();
  await expect(session(page)).not.toContainText(
    'Notes stay here until you start another session or quit.',
  );
  await expect(page.getByRole('heading', { name: firstCue })).toHaveCount(0);
  await expect(
    page.getByRole('complementary', { name: 'Question companion' }),
  ).toContainText('Cues have stopped.');
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await expect(page.getByRole('tabpanel')).toContainText(firstLine);
  await expect(
    page.getByRole('textbox', { name: 'Meeting notes' }),
  ).toHaveCount(0);
  await page.getByRole('tab', { name: 'Notes', exact: true }).click();
  await expect(
    page.getByRole('textbox', { name: 'Meeting notes' }),
  ).toHaveValue('Fictional note: ask about the welcome guide.');
  // After Stop the notes can be exported; the transcript never is.
  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  const review = page.getByRole('dialog', { name: 'Review your export' });
  await expect(review.locator('pre')).toHaveText(
    '# TalkQTE notes\n\nFictional note: ask about the welcome guide.\n',
    { useInnerText: true },
  );
  await expect(review).not.toContainText('first draft');
  await page.keyboard.press('Escape');
  await expect(page.locator('.notebook-footer')).toHaveText(
    'Saved meetings stay on this computer until you delete them. Exports and backups have their own lifecycle.',
  );
  // A new session can be started.
  await expect(
    session(page).getByRole('button', { name: 'Start live session' }),
  ).toBeEnabled();
});

test('a cue is dismissed without any way to save it', async ({ page }) => {
  await standIn(page, '/?live');
  await liveCue(page);
  await expect(page.getByRole('heading', { name: firstCue })).toBeVisible();
  await expect(page.getByRole('button', { name: /Save/ })).toHaveCount(0);
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await expect(
    page.getByRole('region', { name: 'Suggested question' }),
  ).toHaveCount(0);
  await expect(page.getByText('Question dismissed.')).toBeVisible();
});

test('a quoted line shows as a cue and leaves the notes alone', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await startLive(page);
  const line = "A single page sounds right. Let's have it ready by Friday.";
  await page.evaluate((text) => window.liveTest.say(text), line);
  await page.evaluate(
    (value) => window.liveTest.setCue(value),
    cue({
      kind: 'Said',
      question: "Let's have it ready by Friday.",
      evidence: line,
    }),
  );
  const question = page.getByRole('region', { name: 'Suggested question' });
  await expect(question).toContainText('Just said');
  await expect(question.getByRole('heading')).toHaveText(
    "“Let's have it ready by Friday.”",
  );
  // The card offers no way to save the line: the cue is for the moment.
  await expect(question.getByRole('button')).toHaveCount(2);
  await question.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await expect(
    page.getByRole('textbox', { name: 'Meeting notes' }),
  ).toHaveValue('');
});

for (const width of [320, 390, 880]) {
  test(`session and cue controls stay readable and comfortably sized at ${width}px with reduced motion`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await standIn(page, '/?live');
    await liveCue(page);
    await expect(page.getByRole('heading', { name: firstCue })).toBeVisible();
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    ).toBe(true);
    const minHeight = width <= 520 ? 44 : 32;
    for (const name of ['Pause cues', 'Stop live session', 'Dismiss']) {
      const button = page.getByRole('button', { name, exact: true }).first();
      const bounds = await button.boundingBox();
      expect(bounds!.width, name).toBeGreaterThanOrEqual(
        name === 'Dismiss' ? 44 : 44,
      );
      expect(bounds!.height, name).toBeGreaterThanOrEqual(
        name === 'Dismiss' ? 44 : minHeight,
      );
      expect(
        await button.evaluate((el) => el.scrollWidth <= el.clientWidth),
        name,
      ).toBe(true);
    }
    const dismiss = page.getByRole('button', { name: 'Dismiss', exact: true });
    await expect(dismiss).toHaveCSS('transition-duration', '0s');
    await dismiss.click();
    await expect(
      page.getByRole('region', { name: 'Suggested question' }),
    ).toHaveCount(0);
  });
}

test('a simulated replay is labelled in the app’s own words and never as live or as a microphone', async ({
  page,
}) => {
  await standIn(page);
  await page.evaluate(() =>
    window.liveTest.simulate({ title: 'Fictional stand-up' }),
  );
  await expect(title(page)).toHaveText('Simulated session');
  await expect(session(page)).toContainText(
    'Fictional replay · nothing is captured',
  );
  await expect(session(page)).not.toContainText(/Live|microphone|Mic on/);
  await expect(
    page.getByRole('button', { name: 'Start live session' }),
  ).toHaveCount(0);
  await page.evaluate(
    (value) => window.liveTest.setCue(value),
    cue({ kind: 'Owner', question: firstCue, evidence: firstLine }),
  );
  await expect(page.getByRole('heading', { name: firstCue })).toBeVisible();

  const companion = await page.context().newPage();
  await standIn(companion, '/?window=cue');
  await companion.evaluate(() => window.liveTest.simulate());
  await expect(companion.getByRole('status')).toHaveText(
    'Simulated session · Fictional',
  );
  await expect(companion.getByText(/Mic on|Live/)).toHaveCount(0);
  await expect(
    companion.getByRole('button', { name: /Pause|Resume|Stop/ }),
  ).toHaveCount(0);
});

test('with cloud transcription, the notebook names the service, and says plainly when it stopped', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await startLive(page);
  const publish = (value: Record<string, unknown>) =>
    page.evaluate((value) => window.liveTest.publish(value as never), value);
  await publish({ transcription: { provider: 'Deepgram' } });
  await expect(session(page)).toContainText(
    'Your microphone · audio not recorded',
  );
  await expect(page.getByRole('region', { name: 'Microphone' })).toContainText(
    'Your microphone is sent to Deepgram for transcription. TalkQTE does not record audio.',
  );
  await expect(page.locator('body')).not.toContainText('on this device');
  await publish({
    status: 'ended',
    transcription: { provider: 'Deepgram', stopped: 'withdrawn' },
  });
  await expect(session(page).getByRole('alert')).toHaveText(
    'Transcription by Deepgram stopped: the transcription approval for this session ended, so audio stopped being sent. The live session ended; nothing fell back to another transcription service.',
  );
});

test("each way transcription can stop with the person's own key says what happened and what to do", async ({
  page,
}) => {
  await standIn(page, '/?live');
  await startLive(page);
  for (const [stopped, said] of [
    [
      'auth',
      'the service refused the API key or credential. Replace the key in Settings.',
    ],
    [
      'key_unavailable',
      'your Deepgram key could not be read from the Keychain, or it was removed. Check it in Settings.',
    ],
    [
      'quota',
      'the account cannot pay for more audio. Add credit in your Deepgram account.',
    ],
    ['rate_limited', 'the service is limiting requests. Wait a minute.'],
    [
      'network',
      'the connection failed or was lost. Check your internet connection.',
    ],
    ['unavailable', 'the service is having a problem on its side.'],
    ['cap_reached', 'the transcription minute limit was reached.'],
  ]) {
    await page.evaluate(
      (stopped) =>
        window.liveTest.publish({
          status: 'ended',
          transcription: { provider: 'Deepgram', stopped },
        } as never),
      stopped,
    );
    await expect(session(page).getByRole('alert')).toHaveText(
      `Transcription by Deepgram stopped: ${said} The live session ended; nothing fell back to another transcription service.`,
    );
  }
});

test('the notebook says the transcription cap is near before the session ends on it, and announces it once', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await startLive(page);
  const publish = (minutesLeft: number) =>
    page.evaluate(
      (minutesLeft) =>
        window.liveTest.publish({
          transcription: { provider: 'Deepgram', minutesLeft },
        } as never),
      minutesLeft,
    );
  await publish(10);
  const said =
    "About 10 minutes of transcription are left before this session's 480-minute cap; then the session ends.";
  await expect(session(page)).toContainText(said);
  const notice = page.getByRole('status').filter({ hasText: 'cap; then' });
  await expect(notice).toContainText(said);
  await publish(1);
  await expect(session(page)).toContainText(
    "About 1 minute of transcription is left before this session's 480-minute cap",
  );
  // The countdown is shown, not read out again each minute.
  await expect(notice).toContainText('About 10 minutes');
});

test('a live launch says where audio goes in Settings, offers no speech model, and says when a lab run ended or audio was dropped', async ({
  page,
}) => {
  await standIn(page, '/?cloud&model');
  // No speech model is offered or needed for a cloud launch.
  await expect(
    page.getByRole('button', { name: 'Start live session' }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const settings = page.locator('#live-transcription').locator('..');
  await expect(settings).toContainText(
    'TalkQTE does not transcribe on this device. Pressing Start live session sends audio (from your mic and, on macOS 14.2+ and Windows 10 version 2004+, system audio) to Deepgram and recent lines to Anthropic with your keys. Audio is sent until you stop; lines are not sent while cues are paused or off.',
  );
  // The paragraph above states what Start sends where; the status does not
  // repeat it.
  await expect(settings.getByRole('status')).toHaveText('Ready.');
  await expect(page.locator('body')).not.toContainText('Ready on this device');
  await expect(
    page.getByRole('button', { name: 'Download speech model' }),
  ).toHaveCount(0);
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await startLive(page);
  const publish = (value: Record<string, unknown>) =>
    page.evaluate((value) => window.liveTest.publish(value as never), value);
  await publish({
    transcription: { provider: 'Deepgram', droppedAudio: true },
  });
  await expect(session(page)).toContainText(
    'Some audio was not sent to Deepgram because the connection fell behind; lines from it are missing.',
  );
  await publish({
    status: 'ended',
    transcription: { provider: 'Deepgram', stopped: 'lab_ended' },
  });
  await expect(session(page).getByRole('alert')).toHaveText(
    'Transcription by Deepgram stopped: the lab run ended, so audio stopped being sent. The live session ended; nothing fell back to another transcription service.',
  );
  await publish({
    status: 'ended',
    transcription: { provider: 'Deepgram', stopped: 'stalled' },
  });
  await expect(session(page).getByRole('alert')).toHaveText(
    'Transcription by Deepgram stopped: the connection stopped responding. The live session ended; nothing fell back to another transcription service.',
  );
});

test('a continued cloud session discloses reconnect loss until the session stops', async ({
  page,
}) => {
  await standIn(page, '/?cloud&model');
  await startLive(page);
  const publish = (value: Record<string, unknown>) =>
    page.evaluate((value) => window.liveTest.publish(value as never), value);
  await publish({
    transcription: { provider: 'Deepgram', reconnects: 1, lostMs: 2_400 },
  });
  await expect(session(page)).toContainText(
    'Transcription by Deepgram reconnected once after a connection problem. About 2 s of speech was not transcribed.',
  );
  await publish({
    transcription: { provider: 'Deepgram', reconnects: 1, lostMs: 250 },
  });
  await expect(session(page)).toContainText(
    'Less than 1 s of speech was not transcribed.',
  );
  await publish({
    transcription: { provider: 'Deepgram', reconnects: 1, lostMs: 0 },
  });
  await expect(session(page)).toContainText(
    'Transcription by Deepgram reconnected once after a connection problem. No speech was lost.',
  );
  await publish({
    status: 'ended',
    transcription: {
      provider: 'Deepgram',
      reconnects: 1,
      lostMs: 2_400,
      stopped: 'withdrawn',
    },
  });
  await expect(session(page).getByRole('alert')).toContainText(
    'Transcription by Deepgram stopped: the transcription approval for this session ended',
  );
  await expect(session(page)).not.toContainText('reconnected');
});

test('ElevenLabs transcription names ElevenLabs in active, stop, and failure messages', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await startLive(page);
  const publish = (value: Record<string, unknown>) =>
    page.evaluate((value) => window.liveTest.publish(value as never), value);
  await publish({
    transcription: { provider: 'ElevenLabs' },
  });
  await expect(page.getByRole('region', { name: 'Microphone' })).toContainText(
    'Your microphone is sent to ElevenLabs for transcription. TalkQTE does not record audio.',
  );
  await publish({
    transcription: { provider: 'ElevenLabs', reconnects: 1, lostMs: 1_500 },
  });
  await expect(session(page)).toContainText(
    'Transcription by ElevenLabs reconnected once after a connection problem. About 2 s of speech was not transcribed.',
  );
  await publish({
    transcription: { provider: 'ElevenLabs', droppedAudio: true },
  });
  await expect(session(page)).toContainText(
    'Some audio was not sent to ElevenLabs because the connection fell behind; lines from it are missing.',
  );
  await publish({
    status: 'ended',
    transcription: {
      provider: 'ElevenLabs',
      stopped: 'key_unavailable',
    },
  });
  await expect(session(page).getByRole('alert')).toHaveText(
    'Transcription by ElevenLabs stopped: your ElevenLabs key could not be read from the Keychain, or it was removed. Check it in Settings. The live session ended; nothing fell back to another transcription service.',
  );
  await publish({
    status: 'ended',
    transcription: {
      provider: 'ElevenLabs',
      stopped: 'quota',
    },
  });
  await expect(session(page).getByRole('alert')).toHaveText(
    'Transcription by ElevenLabs stopped: the account cannot pay for more audio. Add credit in your ElevenLabs account. The live session ended; nothing fell back to another transcription service.',
  );
});

test('a live session ending with no transcript lines and empty notes returns cleanly to Ready', async ({
  page,
}) => {
  await standIn(page, '/?live&processor');
  await session(page)
    .getByRole('button', { name: 'Start live session' })
    .click();
  await page.evaluate(() => window.liveTest.publish({ elapsedMs: 33_000 }));
  await expect(page.locator('.session-clock')).toHaveText('0:33');

  // Stop with 0 transcript lines and empty notes: returns to Ready.
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .first()
    .click();
  await page.getByRole('button', { name: /^End (and save|meeting)$/ }).click();
  await page.evaluate(() => window.captureTest.finishStop());
  await expect(title(page)).toHaveText('Ready for a meeting');
  await expect(session(page)).not.toContainText('Nothing is captured');
  await expect(page.locator('.session-clock')).toHaveCount(0);
  await expect(
    page.getByRole('region', { name: 'Cue processing', exact: true }),
  ).toBeHidden();
  await expect(page.locator('.breadcrumb')).toHaveText('Notebook');

  // Typing notes afterwards keeps the notebook in the Ready state.
  await page
    .getByRole('textbox', { name: 'Meeting notes' })
    .fill('Fictional follow-up note.');
  await expect(title(page)).toHaveText('Ready for a meeting');

  // Stopping a session that has notes (even with 0 transcript lines) shows Live session ended without the timer.
  await session(page)
    .getByRole('button', { name: 'Start live session' })
    .click();
  await page.evaluate(() => window.liveTest.publish({ elapsedMs: 14_000 }));
  await expect(page.locator('.session-clock')).toHaveText('0:14');
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .first()
    .click();
  await page.getByRole('button', { name: /^End (and save|meeting)$/ }).click();
  await page.evaluate(() => window.captureTest.finishStop());
  await expect(title(page)).toHaveText('Live session ended');
  await expect(page.locator('.session-clock')).toHaveCount(0);
  await expect(
    page.getByRole('region', { name: 'Cue processing', exact: true }),
  ).toBeHidden();
});

test('clicking Notebook (sidebar or breadcrumb) from a saved ended session returns cleanly to Notebook Home', async ({
  page,
}) => {
  await standIn(page, '/?live-from-keys');
  await page.evaluate(async () => {
    await window.liveTest.publish({
      live: true,
      status: 'running',
      transcript: [],
      cue: null,
    });
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 300_000,
      meetingTitle: 'Fictional trail maintenance',
      notes: 'Fictional note: order gravel for the south path.',
      transcript: [
        {
          id: 't1-0-0',
          atMs: 5_000,
          speaker: 'You',
          text: 'Let us confirm the fictional gravel delivery.',
        },
      ],
      sources: {
        microphone: true,
        application: 'System audio',
        echoDropped: 3,
      },
      cue: null,
      meetingNotes: 'none',
    });
  });

  await expect(title(page)).toHaveText('Live session ended');
  await expect(page.locator('.keep-history.is-kept')).toHaveCount(0);
  await expect(session(page).locator('.session-badge.is-saved')).toHaveText(
    'Saved',
  );
  await expect(session(page)).toContainText(
    '3 likely echo lines hidden from cues — review in Transcript.',
  );
  await expect(
    page.getByRole('region', { name: 'Meeting notes' }),
  ).toContainText(
    'Generate a cited summary, decisions, action items, and open questions.',
  );

  // Clicking Notebook in the left sidebar returns immediately to Ready Home
  // while keeping the saved meeting in Meetings.
  await page
    .getByRole('navigation', { name: 'Main navigation' })
    .getByRole('button', { name: 'Notebook', exact: true })
    .click();
  await expect(title(page)).toHaveText('Ready for a meeting');
  await expect(page.locator('.breadcrumb')).toHaveText('Notebook');
  await expect(
    page.getByRole('region', { name: 'Apple Calendar agenda' }),
  ).toBeVisible();
  await expect(
    page.getByRole('textbox', { name: 'Meeting notes' }),
  ).toHaveValue('');
  expect(
    (await page.evaluate(() => window.historyTest.meetings())).map(
      (m) => m.title,
    ),
  ).toEqual(['Fictional trail maintenance']);

  // Breadcrumb "Notebook" segment on an ended session also returns to Ready Home.
  await page.evaluate(async () => {
    await window.liveTest.publish({
      live: true,
      status: 'running',
      transcript: [],
      cue: null,
    });
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 120_000,
      meetingTitle: 'Fictional shed inventory',
      transcript: [
        {
          id: 't2-0-0',
          atMs: 2_000,
          speaker: 'You',
          text: 'Two watering cans need new spouts.',
        },
      ],
      cue: null,
    });
  });
  await expect(title(page)).toHaveText('Live session ended');
  await page
    .locator('.breadcrumb')
    .getByRole('button', { name: 'Notebook', exact: true })
    .click();
  await expect(title(page)).toHaveText('Ready for a meeting');
  await expect(page.locator('.breadcrumb')).toHaveText('Notebook');
  expect(await page.evaluate(() => window.historyTest.meetings())).toHaveLength(
    2,
  );
  // Nothing was asked, so neither return is a Discard.
  expect(await page.evaluate(() => window.liveTest.homeAnswers())).toEqual([
    false,
    false,
  ]);
});

test('returning to Notebook Home asks first when an ended session is unsaved or edited after save', async ({
  page,
}) => {
  await standIn(page, '/?live-from-keys');
  await page.evaluate(() => window.historyTest.setAfterSessionKeep('ask'));
  await page.evaluate(async () => {
    await window.liveTest.publish({
      live: true,
      status: 'running',
      transcript: [],
      cue: null,
    });
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 180_000,
      notes: 'Unsaved fictional note.',
      transcript: [
        {
          id: 't1-0-0',
          atMs: 4_000,
          speaker: 'You',
          text: 'Fictional unkept transcript line.',
        },
      ],
      cue: null,
    });
  });
  await expect(session(page).locator('.session-badge')).toHaveText('In memory');

  await page
    .getByRole('navigation', { name: 'Main navigation' })
    .getByRole('button', { name: 'Notebook', exact: true })
    .click();
  const confirm = page.locator('#return-home-confirm');
  await expect(confirm).toBeVisible();
  await expect(confirm.getByRole('button', { name: 'Stay' })).toBeFocused();
  await confirm.getByRole('button', { name: 'Stay' }).click();
  await expect(confirm).toHaveCount(0);
  await expect(title(page)).toHaveText('Live session ended');

  await page
    .locator('.breadcrumb')
    .getByRole('button', { name: 'Notebook', exact: true })
    .click();
  await expect(confirm).toContainText(
    'deletes its transcript, notes and any audio',
  );
  await confirm.getByRole('button', { name: 'Discard & return home' }).click();
  await expect(title(page)).toHaveText('Ready for a meeting');
  expect(await page.evaluate(() => window.liveTest.homeAnswers())).toEqual([
    true,
  ]);
  expect(await page.evaluate(() => window.historyTest.meetings())).toEqual([]);

  // Edited notes after auto-save offer Save & return home cleanly.
  await page.evaluate(() => window.historyTest.setAfterSessionKeep('auto'));
  await page.evaluate(async () => {
    await window.liveTest.publish({
      live: true,
      status: 'running',
      transcript: [],
      cue: null,
    });
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 180_000,
      meetingTitle: 'Fictional greenhouse rota',
      notes: 'Initial note.',
      transcript: [
        {
          id: 't2-0-0',
          atMs: 4_000,
          speaker: 'You',
          text: 'Fictional rota discussion.',
        },
      ],
      cue: null,
    });
  });
  await page
    .getByRole('textbox', { name: 'Meeting notes' })
    .fill('Initial note. Added action item.');
  await expect(
    page.getByRole('button', { name: 'Update saved meeting' }),
  ).toBeVisible();

  await page
    .getByRole('navigation', { name: 'Main navigation' })
    .getByRole('button', { name: 'Notebook', exact: true })
    .click();
  await expect(confirm).toBeVisible();
  await confirm.getByRole('button', { name: 'Save & return home' }).click();
  await expect(title(page)).toHaveText('Ready for a meeting');
  expect(
    (await page.evaluate(() => window.historyTest.meetings()))[0].notes,
  ).toBe('Initial note. Added action item.');
});

const unsavedText = 'This session hasn’t been saved to Meetings.';
const staysText = 'The saved meeting stays.';
for (const state of [
  {
    name: 'unsaved',
    detail: `${unsavedText} Returning to Notebook home deletes its transcript, notes and any audio.`,
  },
  {
    name: 'unsaved with draft notes',
    meetingNotes: 'draft',
    detail: `${unsavedText} Returning to Notebook home deletes its transcript, notes, draft meeting notes and any audio.`,
  },
  {
    name: 'unsaved while notes are being written',
    meetingNotes: 'writing',
    detail: `${unsavedText} Returning to Notebook home deletes its transcript, notes and any audio, and stops the meeting notes being written.`,
  },
  {
    name: 'saved with draft notes',
    saved: true,
    meetingNotes: 'draft',
    detail: `Returning to Notebook home deletes the draft meeting notes. ${staysText}`,
  },
  {
    name: 'saved while notes are being written',
    saved: true,
    meetingNotes: 'writing',
    detail: `Returning to Notebook home stops the meeting notes being written. ${staysText}`,
  },
  {
    name: 'saved with draft notes and later edits',
    saved: true,
    edited: true,
    meetingNotes: 'draft',
    detail: `Returning to Notebook home deletes the draft meeting notes and your changes since the save. ${staysText}`,
  },
  {
    name: 'saved while notes are being written, with later edits',
    saved: true,
    edited: true,
    meetingNotes: 'writing',
    detail: `Returning to Notebook home stops the meeting notes being written and discards your changes since the save. ${staysText}`,
  },
  {
    name: 'resumed, and the update failed',
    updatesSaved: true,
    discard: 'Discard changes',
    detail: `The resumed part hasn’t been saved. Returning to Notebook home deletes its transcript, notes and any audio. ${staysText}`,
  },
  {
    name: 'resumed, the update failed, with draft notes',
    updatesSaved: true,
    meetingNotes: 'draft',
    discard: 'Discard changes',
    detail: `The resumed part hasn’t been saved. Returning to Notebook home deletes its transcript, notes, draft meeting notes and any audio. ${staysText}`,
  },
] as {
  name: string;
  detail: string;
  saved?: boolean;
  edited?: boolean;
  updatesSaved?: boolean;
  meetingNotes?: 'draft' | 'writing';
  discard?: string;
}[]) {
  test(`the return home question says what goes – ${state.name}`, async ({
    page,
  }) => {
    await standIn(page, '/?live-from-keys');
    await page.evaluate(async ({ saved, updatesSaved, meetingNotes }) => {
      window.historyTest.setAfterSessionKeep(saved ? 'auto' : 'ask');
      window.historyTest.setUnsaved({ updatesSaved, copyWaits: updatesSaved });
      await window.liveTest.publish({
        live: true,
        status: 'running',
        cue: null,
      });
      await window.liveTest.publish({
        status: 'ended',
        elapsedMs: 180_000,
        notes: 'Check the greenhouse.',
        transcript: [
          {
            id: 'g1',
            atMs: 4000,
            speaker: 'You',
            text: 'We need more seed trays.',
          },
        ],
      });
      if (meetingNotes) await window.liveTest.publish({ meetingNotes });
    }, state);
    await expect(session(page).locator('.session-badge')).toHaveText(
      state.saved ? 'Saved' : 'In memory',
    );
    if (state.edited) {
      await page.evaluate(() =>
        window.liveTest.publish({ notes: 'Check the greenhouse twice.' }),
      );
      await expect(session(page)).toContainText('Meeting changed since save.');
    }
    await page
      .locator('.breadcrumb')
      .getByRole('button', { name: 'Notebook', exact: true })
      .click();
    const question = page.getByRole('group', {
      name: 'Return to Notebook home?',
    });
    await expect(question.locator('#return-home-detail')).toHaveText(
      state.detail,
    );
    await expect(question.getByRole('button')).toHaveText([
      'Stay',
      state.discard ?? 'Discard & return home',
    ]);
    await question.getByRole('button').last().click();
    await expect(title(page)).toHaveText('Ready for a meeting');
    expect(await page.evaluate(() => window.liveTest.homeAnswers())).toEqual([
      true,
    ]);
  });
}

test('after a failed save the ended session says that a copy stays', async ({
  page,
}) => {
  await standIn(page, '/?live-from-keys');
  await page.evaluate(async () => {
    window.historyTest.setAfterSessionKeep('ask');
    await window.liveTest.publish({ live: true, status: 'running', cue: null });
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 180_000,
      transcript: [
        { id: 'g1', atMs: 4000, speaker: 'You', text: 'Order seed trays.' },
      ],
    });
  });
  await expect(session(page)).toContainText(
    'Not saved — you can lose it if you start another session, return home or quit.',
  );
  await page.evaluate(() => {
    window.historyTest.setUnsaved({ copyWaits: true });
    window.historyTest.failNext('The meeting could not be saved.');
  });
  await page.getByRole('button', { name: 'Keep meeting' }).click();
  await expect(session(page)).toContainText(
    'Not saved — a copy stays on this Mac until you save or discard it.',
  );
  await expect(session(page)).not.toContainText('you can lose it');

  // What Rust could not check is shown once the meeting has closed.
  const notice =
    'Discarded. TalkQTE could not check for older copies, so one may be offered again.';
  await page.evaluate((text) => window.liveTest.setHomeNotice(text), notice);
  await page
    .locator('.breadcrumb')
    .getByRole('button', { name: 'Notebook', exact: true })
    .click();
  await page.getByRole('button', { name: 'Discard & return home' }).click();
  await expect(title(page)).toHaveText('Ready for a meeting');
  await expect(
    page.getByRole('alert').filter({ hasText: notice }),
  ).toBeVisible();
});

for (const action of ['Update saved meeting', 'Discard changes']) {
  test(`a closing topic alone changes the saved session warning – ${action}`, async ({
    page,
  }) => {
    await standIn(page, '/?live-from-keys');
    await page.evaluate(async () => {
      window.historyTest.setAfterSessionKeep('auto');
      await window.liveTest.publish({
        live: true,
        status: 'running',
        cue: null,
      });
      await window.liveTest.publish({
        status: 'ended',
        elapsedMs: 180_000,
        notes: 'Check the greenhouse.',
        transcript: [
          {
            id: 'g1',
            atMs: 4000,
            speaker: 'You',
            text: 'We need more seed trays.',
          },
        ],
      });
    });
    await expect(session(page).locator('.session-badge')).toHaveText('Saved');
    const update = page.getByRole('button', { name: 'Update saved meeting' });
    await expect(update).toHaveCount(0);
    await page.evaluate(() =>
      window.liveTest.publish({
        liveList: {
          phase: 'ended',
          sections: ['topic'],
          items: [
            {
              id: 'L1',
              section: 'topic',
              state: 'open',
              text: 'Seed trays',
              addedAtMs: 180_000,
              changedAtMs: 180_000,
              citations: [
                { id: 'g1', atMs: 4000, text: 'We need more seed trays.' },
              ],
            },
          ],
        },
      }),
    );
    await expect(page.getByText('Seed trays', { exact: true })).toBeVisible();
    await expect(update).toBeVisible();
    await expect(session(page)).toContainText('Meeting changed since save.');
    await page
      .locator('.breadcrumb')
      .getByRole('button', { name: 'Notebook', exact: true })
      .click();
    const confirm = page.locator('#return-home-confirm');
    await expect(confirm).toBeVisible();
    await expect(confirm).toContainText('updated topics');
    if (action === 'Update saved meeting') {
      await confirm.getByRole('button', { name: 'Stay' }).click();
      await update.click();
      await expect(update).toHaveCount(0);
    } else {
      await confirm.getByRole('button', { name: action }).click();
      await expect(title(page)).toHaveText('Ready for a meeting');
    }
    const updates = await page.evaluate(() =>
      window.historyTest.calls.filter(
        (c) => c.command === 'update_kept_session_meeting',
      ),
    );
    expect(updates).toHaveLength(action === 'Update saved meeting' ? 1 : 0);
    expect(
      (await page.evaluate(() => window.historyTest.meetings()))[0].notes,
    ).toBe('Check the greenhouse.');
  });
}
