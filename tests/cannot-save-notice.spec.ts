import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-notes';

// Fictional snapshots only. Rust decides whether a meeting can be saved
// (`Availability`); these check that the notebook and the companion say so.
const line = 'We will check the fictional greenhouse door.';
const lines = [{ id: 't1-0-0', atMs: 1_000, speaker: 'You', text: line }];
const include = 'Include transcript and shown cues';
const lost = 'export the transcript and notes after Stop or you lose them.';
const ready = {
  newer: `A newer TalkQTE saved your meetings, so this version can’t save new ones. Open the newer one. If you start here, ${lost}`,
  unavailable: `TalkQTE can’t save meetings: it can’t find its data folder. If you start now, ${lost}`,
};
const running =
  'This meeting can’t be saved. After Stop, export the transcript and notes or you lose them.';
const before = `This meeting can’t be saved. Before you start another session, return home or quit, export it with “${include}” on.`;
const ended = {
  newer: `${before} Then open the newer TalkQTE.`,
  unavailable: before,
};
const states = ['newer', 'unavailable'] as const;

const notice = (page: Page) =>
  page.getByRole('status').filter({ hasText: /can’t (be saved|save)/ });
const footer = (page: Page) => page.locator('.notebook-footer');
const heading = (page: Page, name: string) =>
  page.getByRole('heading', { name, exact: true });

async function open(page: Page, state: string, path = '/?live-from-keys') {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.addInitScript(() => {
    // Before the first status is read, as at launch.
    (window as { standInAvailability?: string }).standInAvailability =
      new URLSearchParams(location.search).get('saving') ?? 'on';
  });
  await standIn(page, `${path}&saving=${state}`);
}
async function start(page: Page) {
  await page.evaluate(async (transcript) => {
    await window.liveTest.start();
    await window.liveTest.publish({
      transcript,
      notes: 'Bring the fictional spare key.',
    });
  }, lines);
  await expect(heading(page, 'Live session in progress')).toBeVisible();
}
async function stop(page: Page) {
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .click();
  await page.getByRole('button', { name: 'End meeting', exact: true }).click();
  await expect(heading(page, 'Live session ended')).toBeVisible();
}

for (const width of [1320, 390]) {
  for (const state of states) {
    test(`${width}px: ${state}: the notebook says before, during and after a session that it cannot be saved`, async ({
      page,
    }) => {
      const shot = async (name: string) => {
        expect(
          await page.evaluate(
            () => document.documentElement.scrollWidth <= innerWidth,
          ),
        ).toBe(true);
        if (process.env.CANNOT_SAVE_QA_DIR)
          await page.screenshot({
            path: `${process.env.CANNOT_SAVE_QA_DIR}/cannot-save-${state}-${name}-${width}.png`,
            fullPage: true,
          });
      };
      await page.setViewportSize({ width, height: 880 });
      await page.clock.setFixedTime(new Date(2026, 11, 3, 9));
      await open(page, state);
      await expect(notice(page)).toHaveText(ready[state]);
      await expect(
        page.getByRole('button', { name: 'Start live session', exact: true }),
      ).toBeEnabled();
      await expect(footer(page)).toHaveText(
        'Notes stay until you quit. Meetings aren’t saved on Stop.',
      );
      await shot('ready');

      await start(page);
      await expect(notice(page)).toHaveText(running);
      await expect(footer(page)).toHaveText(
        'In memory only. Nothing is saved on Stop.',
      );
      await shot('live');

      await page
        .getByRole('button', { name: 'Stop live session', exact: true })
        .click();
      const question = page.getByRole('group', { name: 'End this meeting?' });
      await expect(question).toContainText(
        'and nothing is saved. You can export the transcript and notes afterwards.',
      );
      await shot('stop-question');
      await question
        .getByRole('button', { name: 'End meeting', exact: true })
        .click();
      await expect(heading(page, 'Live session ended')).toBeVisible();
      await expect(notice(page)).toHaveText(ended[state]);
      await expect(page.locator('.session-badge')).toHaveText('In memory');
      await expect(
        page.getByRole('heading', { name: 'Keep this meeting?' }),
      ).toHaveCount(0);
      await expect(footer(page)).toHaveText(
        'In memory until you quit or start another session, unless you export it.',
      );
      await page
        .getByRole('textbox', { name: 'Meeting notes', exact: true })
        .fill('Bring the fictional spare key.');
      await shot('ended');

      // The advice works: the export holds the transcript once included.
      await page.getByRole('button', { name: /^Export Markdown/ }).click();
      const dialog = page.getByRole('dialog', { name: 'Review your export' });
      await expect(dialog.locator('pre')).not.toContainText(line);
      await dialog.getByRole('checkbox', { name: include }).check();
      await expect(dialog.locator('pre')).toContainText(line);
      await expect(dialog.locator('pre')).toContainText('fictional spare key');
    });
  }
}

test('notes without a transcript are exported without mention of one', async ({
  page,
}) => {
  await open(page, 'unavailable');
  await page.evaluate(async () => {
    await window.liveTest.start();
    await window.liveTest.publish({ notes: 'Bring the fictional spare key.' });
  });
  await stop(page);
  await expect(notice(page)).toHaveText(
    'This meeting can’t be saved. Before you start another session, return home or quit, export your notes.',
  );
});

test('where meetings are saved, nothing new is said and Stop offers End and save', async ({
  page,
}) => {
  await open(page, 'on');
  await expect(heading(page, 'Ready for a meeting')).toBeVisible();
  await expect(footer(page)).toContainText('Meetings save locally on Stop');
  await start(page);
  await expect(footer(page)).toContainText('save to Meetings on stop');
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .click();
  await expect(
    page.getByRole('group', { name: 'End this meeting?' }),
  ).toContainText('the transcript so far is saved to Meetings.');
  await page.getByRole('button', { name: 'End and save', exact: true }).click();
  await expect(page.locator('.session-badge.is-saved')).toBeVisible();
  await expect(notice(page)).toHaveCount(0);
});

test('a lab run gets no notice, and its footer does not promise a save', async ({
  page,
}) => {
  await open(page, 'labRun');
  await expect(footer(page)).toHaveText(
    'Notes stay until you quit. Lab runs don’t read or save meetings.',
  );
  await start(page);
  await expect(footer(page)).toHaveText(
    'In memory only. Lab runs don’t read or save meetings.',
  );
  await stop(page);
  await expect(footer(page)).toHaveText(
    'In memory until you quit or start another session, unless you export it.',
  );
  await expect(notice(page)).toHaveCount(0);
});

for (const state of ['newer', 'unavailable', 'labRun'])
  test(`${state}: with audio recording on, no line says that audio is or was recorded`, async ({
    page,
  }) => {
    await open(page, state);
    await page.evaluate(() => window.liveTest.publish({ recordAudio: true }));
    const strip = page.getByRole('region', { name: 'Session', exact: true });
    await expect(strip).toContainText('Audio won’t be recorded');
    await expect(strip).not.toContainText('Saves audio on Start');
    await start(page);
    // As Rust does: the recorder is refused a folder, or never asked for one.
    if (state !== 'labRun')
      await page.evaluate(() =>
        window.liveTest.publish({
          recording: {
            on: false,
            captured: false,
            stopped: 'the recording could not be started on this Mac.',
          },
        }),
      );
    await stop(page);
    await expect(
      page.getByText('Recording stopped.', { exact: true }),
    ).toHaveCount(0);
    await page.getByText('Session details', { exact: true }).click();
    await expect(
      page.getByText(/Audio recording is enabled for new sessions/),
    ).toHaveCount(0);
  });

test('a meeting left by a crash is not offered a Keep that a newer folder refuses', async ({
  page,
}) => {
  await open(page, 'newer');
  await page.evaluate(() =>
    window.historyTest.setRecovery({
      title: 'Fictional greenhouse rota',
      startedAtMs: Date.UTC(2026, 11, 2, 9),
      durationMs: 600_000,
      sources: 'microphone',
      transcribedBy: 'Deepgram',
      transcript: [{ atMs: 1_000, text: 'Check the fictional door.' }],
      notes: '',
      cues: [],
    }),
  );
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  const offer = page.getByRole('region', { name: 'Unsaved meeting found' });
  await expect(offer).toContainText('Open the newer TalkQTE to keep it.');
  await expect(
    offer.getByRole('button', { name: 'Keep in Meetings' }),
  ).toHaveCount(0);
  await expect(offer.getByRole('button', { name: 'Discard' })).toBeVisible();
});

for (const size of ['standard', 'large'] as const)
  test(`the ${size} stop card offers no save it cannot make`, async ({
    page,
  }) => {
    await page.setViewportSize({
      width: 320,
      height: size === 'large' ? 276 : 232,
    });
    await open(page, 'newer', '/?window=cue&live');
    await page.evaluate(async (size) => {
      await window.liveTest.start();
      if (size === 'large') window.liveTest.setQuestionSize('large');
      await window.liveTest.publish({
        callEndPrompt: {
          id: 31,
          reason: 'noSpeech',
          autoSaveMinutes: 5,
          cannotSave: true,
        },
      });
    }, size);
    const missing = page.getByRole('region', {
      name: 'No final transcript lines',
    });
    await expect(missing).toHaveAccessibleDescription(
      'None in 10 min. Transcription may have stalled. Stops without saving after 5 min unless a final line arrives.',
    );
    await expect(
      missing.getByRole('button', { name: 'Stop', exact: true }),
    ).toBeVisible();
    await expect(missing.getByRole('button', { name: /save/i })).toHaveCount(0);
    expect(
      await page
        .locator('.call-end-prompt, .call-end-prompt *')
        .evaluateAll((nodes) =>
          nodes.every((node) => {
            const box = node.getBoundingClientRect();
            return box.right <= innerWidth && box.bottom <= innerHeight;
          }),
        ),
    ).toBe(true);
    if (process.env.CANNOT_SAVE_QA_DIR)
      await page.screenshot({
        path: `${process.env.CANNOT_SAVE_QA_DIR}/cannot-save-companion-${size}.png`,
      });
    await page.evaluate(() =>
      window.liveTest.publish({
        callEndPrompt: {
          id: 32,
          reason: 'callEnded',
          autoSaveMinutes: 1,
          cannotSave: true,
        },
      }),
    );
    await expect(
      page.getByRole('region', { name: 'Call ended' }),
    ).toHaveAccessibleDescription(
      'Camera and mic look inactive. Stops without saving after 45 sec unless activity resumes.',
    );
  });

test('kept meeting notes are not called saved while the meeting is only in memory', async ({
  page,
}) => {
  await open(page, 'newer');
  await start(page);
  await stop(page);
  const notes = page.getByRole('region', {
    name: 'Meeting notes',
    exact: true,
  });
  await notes.getByRole('button', { name: 'Generate notes' }).click();
  await notes.getByRole('button', { name: 'Keep with this meeting' }).click();
  await expect(notes).toContainText('Included when you export');
  await expect(notes.locator('.meeting-notes-chip')).toHaveText('Kept');
  await expect(notice(page)).toHaveText(ended.newer);
});

test('the session’s saving details say that nothing is saved', async ({
  page,
}) => {
  await open(page, 'unavailable');
  await start(page);
  await page.getByText('Routing, input & transcript saving').click();
  await expect(page.locator('.microphone-retention')).toHaveText(
    'Nothing is saved on Stop. Export the transcript and notes afterwards.',
  );
});

for (const [state, kept, foot] of [
  [
    'newer',
    'on this Mac.',
    'stay on this Mac for 30 days after it. Meetings aren’t saved on Stop.',
  ],
  ['unavailable', 'until you quit.', 'for this meeting stay until you quit.'],
] as const)
  test(`${state}: a prepared meeting says how long its notes last`, async ({
    page,
  }) => {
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
    await page.addInitScript((state) => {
      (window as { standInAvailability?: string }).standInAvailability = state;
    }, state);
    await page.goto('/?dcMode=connected&live&keys=set');
    await page
      .locator('.calendar-event-row', {
        hasText: 'Northwind Q4 launch readiness',
      })
      .click();
    await expect(footer(page)).toContainText(foot);
    await expect(page.locator('.calendar-prepared-note').last()).toContainText(
      kept,
    );
    await expect(page.locator('#session-mode-help')).toContainText(
      `Kept for this meeting ${kept}`,
    );
    await expect(page.locator('#meeting-focus-help')).toContainText(kept);
  });

for (const [state, says] of [
  ['on', 'so each session’s audio is also kept on this Mac.'],
  ['newer', 'but nothing is recorded while meetings can’t be saved.'],
  ['unavailable', 'but nothing is recorded while meetings can’t be saved.'],
] as const)
  test(`${state}: Settings details say whether audio is kept`, async ({
    page,
  }) => {
    await open(page, state);
    await page.evaluate(() => window.liveTest.publish({ recordAudio: true }));
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await expect(
      page.locator('#live-transcription').locator('..'),
    ).toContainText(`Local audio recording is on, ${says}`);
  });
