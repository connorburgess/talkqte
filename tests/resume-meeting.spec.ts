import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

// Resume this meeting and recovery after a crash, with fictional meetings
// only. Merging, the gap marker and the recovery file are tested in Rust.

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

const resume = (page: Page) =>
  page.getByRole('button', { name: 'Resume this meeting', exact: true });

async function endedSession(page: Page, lines: number) {
  await page.evaluate(async (count) => {
    await window.liveTest.publish({
      live: true,
      status: 'running',
      transcript: [],
      cue: null,
    });
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 600_000,
      meetingTitle: 'Fictional garden committee',
      transcript: Array.from({ length: count }, (_, index) => ({
        id: `t1-0-${index}`,
        atMs: 5_000 + index * 1_000,
        speaker: 'You',
        text: 'The fictional greenhouse rota needs two more names.',
      })),
      transcription: { provider: 'Deepgram', stopped: 'network' },
      cue: null,
    });
  }, lines);
}

test('an ended meeting offers Resume this meeting, says what it does, and resumes it', async ({
  page,
}) => {
  await openNative(page);
  await endedSession(page, 2);
  await expect(resume(page)).toBeEnabled();
  await expect(resume(page)).toHaveAccessibleDescription(
    'Resume adds to this saved meeting; new sessions send session audio to Deepgram and lines to Anthropic. Resume adds a marker for the time not transcribed and starts as a new session does: keys are read again, audio goes to transcription again, and earlier lines are never sent to a cue provider.',
  );
  // Start live session stays the first choice for a new meeting.
  await expect(
    page.getByRole('button', { name: 'Start live session', exact: true }),
  ).toBeVisible();
  const axe = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .disableRules(['color-contrast'])
    .analyze();
  expect(axe.violations).toEqual([]);

  await resume(page).click();
  await expect
    .poll(() => page.evaluate(() => window.captureTest.resumes))
    .toEqual(['Fictional garden committee']);
  expect(await page.evaluate(() => window.captureTest.liveStarts)).toEqual([]);
  await expect(
    page.getByRole('button', { name: 'Stop live session', exact: true }),
  ).toBeEnabled();
  await expect(resume(page)).toHaveCount(0);
});

test('an empty ended session has nothing to resume', async ({ page }) => {
  await openNative(page);
  await endedSession(page, 0);
  await expect(resume(page)).toHaveCount(0);
});

const recovered = {
  title: 'Fictional orchard planning',
  startedAtMs: Date.UTC(2026, 10, 30, 14, 5),
  durationMs: 1_260_000,
  sources: 'microphone',
  transcript: [
    { atMs: 4_000, text: 'The fictional orchard gate needs a new latch.' },
    { atMs: 9_000, text: 'Someone can order it by Friday.' },
  ],
  notes: '',
  cues: [],
};

async function withRecovery(page: Page, query?: string) {
  await page.addInitScript((meeting) => {
    (window as unknown as { standInRecovery: unknown }).standInRecovery =
      meeting;
  }, recovered);
  await openNative(page, query);
}

const offer = (page: Page) =>
  page.getByRole('region', { name: 'Unsaved meeting found' });

test('discarding one recovery starts a separate decision for the next', async ({
  page,
}) => {
  await withRecovery(page, '/?live&keys=set&two-recoveries');
  const region = offer(page);
  await expect(region).toContainText('deleted meeting');
  const discard = region.getByRole('button', { name: 'Discard', exact: true });
  await discard.click();
  const confirm = region.getByRole('button', { name: 'Discard for good' });
  await confirm.click();
  await expect(region).toContainText('2 min');
  await expect(region).not.toContainText('deleted meeting');
  await expect(discard).toBeVisible();
  await expect(confirm).toHaveCount(0);
  await expect(region.getByRole('heading')).toBeFocused();
});

test('several unsaved meetings say how many wait and are answered one at a time', async ({
  page,
}) => {
  await withRecovery(page, '/?live&keys=set&waiting-recoveries=2');
  const region = offer(page);
  const keep = region.getByRole('button', { name: 'Keep in Meetings' });
  await expect(region).toHaveCount(1);
  await expect(region).toContainText('21 min');
  await expect(region).toContainText(
    '2 more unsaved meetings are waiting. They are offered one at a time after this one. Each stays on this Mac, with any audio, until you answer.',
  );
  await expect(keep).toHaveAccessibleDescription(/2 more unsaved meetings/);
  await region.getByRole('button', { name: 'Discard', exact: true }).click();
  // Leaving it for now changes nothing.
  await region.getByRole('button', { name: 'Keep it for now' }).click();
  await expect(region).toContainText('2 more unsaved meetings');
  await region.getByRole('button', { name: 'Discard', exact: true }).click();
  await region.getByRole('button', { name: 'Discard for good' }).click();

  await expect(region.getByRole('heading')).toBeFocused();
  await expect(region).toContainText('2 min');
  await expect(region).toContainText(
    '1 more unsaved meeting is waiting. It is offered after this one. Each stays on this Mac, with any audio, until you answer.',
  );
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await keep.click();
  await expect(region).toContainText('1 min');
  await expect(region).not.toContainText('waiting');
  await expect(region).toContainText(
    'It stays on this Mac, with any audio, until you answer.',
  );
  await expect(keep).toHaveAccessibleDescription(/until you answer/);
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await keep.click();
  await expect(region).toHaveCount(0);
  expect(await page.evaluate(() => window.historyTest.meetings())).toHaveLength(
    2,
  );
});

test('a failed recovery decision leaves the next meeting free of the old error', async ({
  page,
}) => {
  await withRecovery(page, '/?live&keys=set&delete-during-recovery');
  const region = offer(page);
  const keep = region.getByRole('button', { name: 'Keep in Meetings' });
  await expect(region).toContainText('updates the saved meeting');
  await keep.click();
  await expect(region).toContainText('2 min · 2 lines');
  await expect(keep).toBeEnabled();
  await expect(region.getByRole('heading')).toBeFocused();
  await expect(region.getByRole('alert')).toHaveCount(0);
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await keep.click();
  await expect(region).toHaveCount(0);
  expect(
    await page.evaluate(() =>
      window.historyTest.meetings().map((m) => m.title),
    ),
  ).toEqual(['Fictional winter planning']);
});

test('an answer refused because the recovery is part of the open meeting is explained', async ({
  page,
}) => {
  await withRecovery(page, '/?live&keys=set&recovery-of-current');
  await offer(page).getByRole('button', { name: 'Keep in Meetings' }).click();
  await expect(offer(page)).toHaveCount(0);
  const explained = page.getByRole('alert').filter({
    hasText: 'part of the meeting open now, so nothing was changed',
  });
  await expect(explained).toBeVisible();
  await expect(explained).toBeFocused();
  expect(await page.evaluate(() => window.historyTest.meetings())).toEqual([]);
});

test('a failed recovery decision keeps the error visible when retrying the same meeting', async ({
  page,
}) => {
  await withRecovery(page, '/?live&keys=set&retry-recovery');
  const region = offer(page);
  const keep = region.getByRole('button', { name: 'Keep in Meetings' });
  await keep.click();
  await expect(region.getByRole('heading')).toBeFocused();
  await expect(region.getByRole('alert')).toContainText(
    'The meeting could not be saved.',
  );
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await keep.click();
  await expect(region).toHaveCount(0);
  expect(
    await page.evaluate(() =>
      window.historyTest.meetings().map((m) => m.title),
    ),
  ).toEqual([recovered.title]);
});

test('after a crash, the unsaved transcript is offered once and Keep adds it to Meetings', async ({
  page,
}) => {
  await withRecovery(page);
  await expect(offer(page)).toBeVisible();
  await expect(offer(page)).toContainText('21 min · 2 lines');
  await expect(offer(page)).toContainText(
    '21 min · 2 lines. This meeting was not saved.',
  );
  // Counts only: never the transcript's words.
  await expect(offer(page)).not.toContainText('orchard gate');
  await offer(page)
    .getByRole('button', { name: 'Keep in Meetings', exact: true })
    .click();
  await expect(offer(page)).toHaveCount(0);
  const meetings = await page.evaluate(() => window.historyTest.meetings());
  expect(meetings.map((meeting) => meeting.title)).toEqual([
    'Fictional orchard planning',
  ]);
  expect(
    (await page.evaluate(() => window.historyTest.calls)).filter(
      (call) => call.command === 'answer_recovery',
    ),
  ).toEqual([{ command: 'answer_recovery', args: { keep: true, offerId: 0 } }]);
});

test('Discard asks first, with the safe answer focused, and keeps nothing', async ({
  page,
}) => {
  await withRecovery(page);
  await offer(page)
    .getByRole('button', { name: 'Discard', exact: true })
    .click();
  const keepForNow = offer(page).getByRole('button', {
    name: 'Keep it for now',
  });
  await expect(keepForNow).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(
    offer(page).getByRole('button', { name: 'Discard', exact: true }),
  ).toBeFocused();
  await offer(page)
    .getByRole('button', { name: 'Discard', exact: true })
    .click();
  await offer(page)
    .getByRole('button', { name: 'Discard for good', exact: true })
    .click();
  await expect(offer(page)).toHaveCount(0);
  expect(await page.evaluate(() => window.historyTest.meetings())).toEqual([]);
});

test('a resumed saved meeting shows where it was not transcribed', async ({
  page,
}) => {
  await page.addInitScript(() => {
    (window as unknown as { standInMeetings: unknown[] }).standInMeetings = [
      {
        title: 'Fictional allotment sync',
        startedAtMs: Date.UTC(2026, 10, 30, 9),
        durationMs: 1_500_000,
        sources: 'microphone',
        transcript: [
          { atMs: 60_000, text: 'Before the break in transcription.' },
          { atMs: 900_000, text: 'After the meeting was resumed.' },
        ],
        notes: '',
        cues: [],
        gaps: [
          {
            atMs: 600_000,
            untilMs: 730_000,
            reason: 'the connection to the transcription service failed.',
          },
        ],
      },
    ];
  });
  await openNative(page, '/');
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: /^Fictional allotment sync/ })
    .click();
  const transcript = page.getByRole('region', { name: /Transcript/ });
  const gap = transcript.getByRole('note');
  await expect(gap).toHaveText(
    '10:00 · Not transcribed for 2:10: the connection to the transcription service failed. The meeting was resumed.',
  );
  // The marker sits between the two parts.
  const order = await transcript.evaluate((section) =>
    [...section.querySelectorAll('.transcript-line, .transcript-gap')].map(
      (node) => node.className,
    ),
  );
  expect(order).toEqual([
    'transcript-line',
    'transcript-gap',
    'transcript-line',
  ]);
});

test('a deleted parent leaves only an explicit new transcript choice', async ({
  page,
}) => {
  await openNative(page, '/?live&keys=set&deleted-continuation');
  await page.evaluate(() => window.historyTest.setAfterSessionKeep('ask'));
  await endedSession(page, 2);
  await expect(
    page.getByRole('heading', { name: 'The earlier meeting was deleted' }),
  ).toBeVisible();
  await expect(resume(page)).toHaveCount(0);
  expect(await page.evaluate(() => window.historyTest.meetings())).toEqual([]);
  await page
    .getByRole('button', { name: 'Start live session', exact: true })
    .press('Enter');
  await expect(
    page.getByRole('button', { name: 'Stay', exact: true }),
  ).toBeFocused();
  const question = page.getByRole('group', { name: 'Start another session?' });
  await expect(question.locator('#return-home-detail')).toHaveText(
    'This session hasn’t been saved to Meetings. Starting another session deletes its transcript, notes and any audio.',
  );
  await expect(question.getByRole('button')).toHaveText([
    'Stay',
    'Discard & start',
  ]);
  expect(await page.evaluate(() => window.captureTest.liveStarts.length)).toBe(
    0,
  );
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Keep new transcript only' }).click();
  await expect(page.locator('.session-badge.is-saved')).toHaveText('Saved');
  const [saved] = await page.evaluate(() => window.historyTest.meetings());
  expect(saved.transcript).toHaveLength(2);
  expect(saved.notes).toBe('');
});

test('deleting the saved session removes Resume and the working copy', async ({
  page,
}) => {
  await openNative(page);
  await expect(
    page.getByRole('button', { name: 'Start live session', exact: true }),
  ).toBeVisible();
  await page.evaluate(() =>
    window.calendarTest.triggerStart('Fictional seed rota'),
  );
  const title = page.getByRole('textbox', { name: 'Meeting title' });
  await expect(title).toHaveValue('Fictional seed rota');
  const notes = page.locator('#meeting-notes');
  const focus = page.getByLabel('Focus · optional', { exact: true });
  const showEditors = async () => {
    await page.getByRole('tab', { name: 'Notes', exact: true }).click();
    for (const selector of ['.context-disclosure', '.focus-disclosure']) {
      const disclosure = page.locator(selector);
      if ((await disclosure.getAttribute('open')) === null)
        await disclosure.locator(':scope > summary').click();
    }
  };
  await showEditors();
  await notes.fill('Bring the fictional seed catalogue');
  await focus.fill('Confirm the fictional garden delivery window');
  await focus.press('Tab');
  await expect
    .poll(() => page.evaluate(() => window.focusTest.current()))
    .toEqual(['Confirm the fictional garden delivery window']);
  await expect(notes).toHaveValue('Bring the fictional seed catalogue');
  await endedSession(page, 2);
  const button = (name: string) =>
    page.getByRole('button', { name, exact: true });
  await expect(resume(page)).toBeVisible();
  await button('Meetings').press('Enter');
  await page.locator('.history-item').press('Enter');
  await button('Delete meeting…').press('Enter');
  await button('Delete meeting').press('Enter');
  await expect(page.getByText('No meetings yet.')).toBeVisible();
  await button('Notebook').first().press('Enter');
  await expect(resume(page)).toHaveCount(0);
  await expect(
    page.getByText('The fictional greenhouse rota needs two more names.'),
  ).toHaveCount(0);
  await showEditors();
  await expect(notes).toHaveValue('');
  await expect(focus).toHaveValue('');
  await expect(title).toHaveCount(0);
  await expect(button('Start live session')).toBeVisible();
});

test('Keep advances to a second recovery without carrying over the warning', async ({
  page,
}) => {
  await withRecovery(page, '/?live&keys=set&two-recoveries');
  const region = offer(page);
  await expect(region).toContainText('deleted meeting');
  const keep = region.getByRole('button', {
    name: 'Keep in Meetings',
    exact: true,
  });
  await keep.click();
  await expect(region).toContainText('2 min');
  await expect(region).not.toContainText('deleted meeting');
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await keep.click();
  await expect(region).toHaveCount(0);
  expect(await page.evaluate(() => window.historyTest.meetings())).toHaveLength(
    2,
  );
});

test('refused Resume explains the deletion record and leaves a fresh start available', async ({
  page,
}) => {
  await openNative(page, '/?live&keys=set&damaged-deletions');
  await endedSession(page, 2);
  await resume(page).click();
  await expect(
    page.getByRole('main').getByText(/cannot verify the deletion record/),
  ).toBeVisible();
  expect(await page.evaluate(() => window.captureTest.resumes)).toEqual([]);
  await expect(
    page.getByRole('button', { name: 'Start live session', exact: true }),
  ).toBeEnabled();
});
