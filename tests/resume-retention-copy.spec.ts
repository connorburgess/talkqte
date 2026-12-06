import { expect, test } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

// Fictional IPC only. Resume is a continuation command, not a Keep action.
// Native merging and persistence are verified separately in Rust/native checks.
for (const width of [1320, 390]) {
  for (const mode of ['auto', 'ask', 'off', 'kept'] as const) {
    test(`${width}px: ${mode} Resume describes the actual saved state without saving on click`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height: 880 });
      await page.clock.setFixedTime(new Date(2026, 11, 3, 9));
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await standIn(page, '/?live-from-keys');
      await page.evaluate(async (mode) => {
        window.historyTest.setAfterSessionKeep(mode === 'kept' ? 'ask' : mode);
        await window.liveTest.publish({
          live: true,
          status: 'running',
          transcript: [],
          cue: null,
        });
        await window.liveTest.publish({
          status: 'ended',
          recordAudio: true,
          recording: { on: false, captured: true },
          elapsedMs: 180000,
          meetingTitle: 'Fictional greenhouse rota',
          notes: 'Fictional: confirm the Friday volunteer.',
          transcript: [
            {
              id: 't1-0-0',
              atMs: 4000,
              speaker: 'You',
              text: 'Fictional: the Friday slot is open.',
            },
          ],
          cue: null,
        });
      }, mode);
      if (mode === 'kept') {
        await expect(page.locator('.session-badge')).toHaveText('In memory');
        await expect(page.locator('#resume-meeting-summary')).toContainText(
          'this meeting in memory',
        );
        // The offer first renders with an empty title (so Keep is disabled)
        // and fills the title in an effect; focusing then would land nowhere.
        const keep = page.getByRole('button', {
          name: 'Keep meeting',
          exact: true,
        });
        await expect(keep).toBeEnabled();
        await keep.focus();
        await expect(keep).toBeFocused();
        await page.keyboard.press('Enter');
      }
      const saved = mode === 'auto' || mode === 'kept';
      await expect(page.locator('.session-badge')).toHaveText(
        saved ? 'Saved' : 'In memory',
      );
      const keptBefore = await page.evaluate(() =>
        window.historyTest.meetings(),
      );
      expect(keptBefore).toHaveLength(saved ? 1 : 0);
      const session = page.getByRole('region', {
        name: 'Session',
        exact: true,
      });
      await expect(
        session.getByText('Recording stopped.', { exact: true }),
      ).toBeVisible();
      await expect(session).not.toContainText('Audio is being kept');
      const details = session.locator('.session-details-disclosure');
      await details.locator('summary').focus();
      await page.keyboard.press('Enter');
      await expect(details).toHaveAttribute('open', '');
      if (mode === 'ask' && process.env.RESUME_QA_DIR) {
        await page.screenshot({
          path: `${process.env.RESUME_QA_DIR}/${width}.png`,
          fullPage: true,
        });
      }
      const continuation = saved
        ? 'Resume adds to this saved meeting;'
        : 'Resume continues this meeting in memory;';
      await expect(session).toContainText(
        `${continuation} new sessions send session audio to Deepgram and lines to Anthropic.`,
      );
      const resume = page.getByRole('button', {
        name: 'Resume this meeting',
        exact: true,
      });
      await expect(resume).toHaveAccessibleDescription(
        `${continuation} new sessions send session audio to Deepgram and lines to Anthropic. Resume adds a marker for the time not transcribed and starts as a new session does: keys are read again, audio goes to transcription again, and earlier lines are never sent to a cue provider.`,
      );
      if (!saved) await expect(session).not.toContainText('saved meeting');
      await expect(
        page.getByRole('heading', { name: 'Keep this meeting?', exact: true }),
      ).toHaveCount(mode === 'ask' ? 1 : 0);
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth > innerWidth,
        ),
      ).toBe(false);
      const callsBefore = await page.evaluate(
        () => window.historyTest.calls.length,
      );
      await resume.focus();
      await page.keyboard.press('Enter');
      await expect
        .poll(() => page.evaluate(() => window.captureTest.resumes))
        .toEqual(['Fictional greenhouse rota']);
      expect(await page.evaluate(() => window.captureTest.liveStarts)).toEqual(
        [],
      );
      expect(await page.evaluate(() => window.historyTest.meetings())).toEqual(
        keptBefore,
      );
      const writes = await page.evaluate(
        (before) =>
          window.historyTest.calls
            .slice(before)
            .filter((call) =>
              [
                'keep_meeting_in_history',
                'update_kept_session_meeting',
                'delete_kept_meeting',
              ].includes(call.command),
            ),
        callsBefore,
      );
      expect(writes).toEqual([]);
      await expect(
        page.getByRole('button', { name: 'Stop live session', exact: true }),
      ).toBeEnabled();
    });
  }
}

test('an ended snapshot that still reports recording on never claims recording stopped', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await page.evaluate(async () => {
    await window.liveTest.publish({
      live: true,
      status: 'running',
      recordAudio: true,
      recording: { on: true },
    });
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 2000,
      notes: 'Fictional orchard: confirm the Friday volunteer.',
      recording: { on: true },
    });
  });
  const session = page.getByRole('region', { name: 'Session', exact: true });
  await expect(
    session.getByText('Recording audio on this Mac.', { exact: true }),
  ).toBeVisible();
  await expect(
    session.getByText('Recording stopped.', { exact: true }),
  ).toHaveCount(0);
  await page.evaluate(() =>
    window.liveTest.publish({ recording: { on: false } }),
  );
  await expect(
    session.getByText('Recording stopped.', { exact: true }),
  ).toBeVisible();
});
