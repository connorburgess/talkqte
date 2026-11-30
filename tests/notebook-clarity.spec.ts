import { expect, test } from '@playwright/test';
import { firstCue, firstLine, standIn } from './fixtures/stand-in';

// Fictional Notebook & live-cue clarity regressions (zero real capture,
// provider requests, or native hardware).

for (const width of [390, 1320]) {
  test(`starting state stays calm and honest in Cues and collapses Change microphone at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await standIn(page, '/?live-from-keys&hold-start');
    await page
      .getByRole('button', { name: 'Start live session', exact: true })
      .click();

    await expect(
      page.getByRole('heading', {
        name: 'Preparing live session',
        exact: true,
      }),
    ).toBeVisible();
    const companion = page.getByRole('complementary', {
      name: 'Question companion',
    });
    await expect(companion).toContainText('Starting session…');
    await expect(companion).not.toContainText('Cues have stopped.');

    // Change microphone starts collapsed inside a disclosure and opens by keyboard.
    const micRegion = page.getByRole('region', {
      name: 'Microphone',
      exact: true,
    });
    const changeMic = micRegion.locator('summary', {
      hasText: 'Change microphone',
    });
    await expect(changeMic).toBeVisible();
    await expect(micRegion.locator('details')).not.toHaveAttribute('open');
    await changeMic.focus();
    await page.keyboard.press('Enter');
    await expect(micRegion.locator('details')).toHaveAttribute('open', '');
    await expect(micRegion).toContainText('System Settings');

    // Premature "No model connection" row stays hidden during Starting.
    await expect(
      page.getByRole('region', { name: 'Cue processing', exact: true }),
    ).toBeHidden();
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(width);
  });
}

for (const width of [390, 1320]) {
  test(`active own-key live header keeps cue visible, suppresses stale quiet telemetry, and discloses billing/sources cleanly at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await standIn(page, '/?live&processor&keys=set');
    await page
      .getByRole('button', { name: 'Start live session', exact: true })
      .click();

    await page.evaluate(
      ([line, question]) => {
        window.captureTest.send({
          phase: 'active',
          capture: 'running',
          processor: {
            id: 'anthropic-api',
            revision: 1,
            name: 'Anthropic (your API key)',
            model: 'claude-sonnet-4-6',
            location: 'hosted',
            destination: 'Anthropic (api.anthropic.com), with your own API key',
            audioDestination:
              'Deepgram (api.deepgram.com), with your own API key',
            dataPolicy: 'Fictional API policy.',
            acceptsNotes: true,
          },
          approved: { conversation: 'newSpeechOnly', notes: [] },
          lastDecision: 'quiet',
        });
        window.liveTest.say(line, question);
      },
      [firstLine, firstCue],
    );

    const panel = page.getByRole('region', {
      name: 'Cue processing',
      exact: true,
    });
    await expect(panel).toHaveClass(/is-unified-inline/);
    await expect(
      page.getByRole('heading', { name: firstCue, exact: true }),
    ).toBeVisible();
    // Never contradict a visible cue with "No cue needed for the latest lines."
    await expect(panel).not.toContainText(
      'No cue needed for the latest lines.',
    );
    // Primary controls stay immediately reachable without opening a disclosure.
    await expect(
      panel.getByRole('button', { name: 'Pause cues', exact: true }),
    ).toBeEnabled();
    await expect(
      panel.getByRole('button', { name: 'Turn off cues', exact: true }),
    ).toBeEnabled();
    await expect(
      page.getByRole('button', { name: 'Stop live session', exact: true }),
    ).toBeEnabled();

    // Verbose hostnames and billing/mic details live in the collapsed disclosure.
    const approved = panel.locator('details.processing-approved');
    await expect(approved).not.toHaveAttribute('open');
    const summary = approved.locator('summary');
    await summary.focus();
    await page.keyboard.press('Enter');
    await expect(approved).toHaveAttribute('open', '');
    await expect(approved).toContainText(
      'Anthropic (your API key) · Hosted by Anthropic (api.anthropic.com)',
    );
    await expect(approved).toContainText(
      "Pause cues and Turn off cues stop cue requests only: the session's audio still goes to Deepgram and is billed to your account until you stop the live session.",
    );
    await expect(approved).toContainText(
      'Pause and Turn off cues leave the microphone and transcript on until Stop.',
    );

    // Paused state hides duplicate cue footnote while keeping Resume/Stop clear.
    await panel
      .getByRole('button', { name: 'Pause cues', exact: true })
      .click();
    await page.evaluate(() => {
      window.liveTest.publish({ cuesPaused: true, cue: null });
    });
    const companion = page.getByRole('complementary', {
      name: 'Question companion',
    });
    await expect(companion).toContainText('Cues are paused.');
    await expect(companion.locator('.companion-footnote')).toHaveCount(0);
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(width);
  });
}

for (const width of [390, 1320]) {
  test(`live transcription and cue-key error stays aligned, honest, and recoverable at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await standIn(page, '/?live-from-keys');
    await page
      .getByRole('button', { name: 'Start live session', exact: true })
      .click();

    await page.evaluate(() => {
      window.liveTest.publish({
        elapsedMs: 65_000,
        transcription: {
          provider: 'Deepgram',
          stopped: 'auth',
        },
      });
      window.captureTest.send({
        phase: 'unavailable',
        issue: 'keyRejected',
        approved: null,
      });
    });

    const openSettings = page.getByRole('button', {
      name: 'Open Settings',
      exact: true,
    });
    await expect(openSettings).toBeVisible();
    if (width <= 520) {
      expect((await openSettings.boundingBox())!.height).toBeGreaterThanOrEqual(
        44,
      );
    }

    const panel = page.getByRole('region', {
      name: 'Cue processing',
      exact: true,
    });
    await expect(panel).toContainText('Anthropic did not accept your API key');
    await expect(panel).not.toContainText(
      'No model cues yet: add an API key for your cue service in Settings → Providers & keys.',
    );

    const companion = page.getByRole('complementary', {
      name: 'Question companion',
    });
    await expect(companion).toContainText('Transcription stopped.');
    await expect(companion).not.toContainText('A little room to think.');
    await expect(companion.locator('.companion-footnote')).toHaveCount(0);

    await openSettings.click();
    await expect(
      page.getByRole('heading', { name: 'Settings', exact: true }),
    ).toBeVisible();
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(width);
  });
}
