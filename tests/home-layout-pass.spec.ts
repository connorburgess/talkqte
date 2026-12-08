// Home at the app's window sizes (src-tauri/tauri.conf.json: 1320 x 880,
// at least 880 x 640): Start and Resume stay at the right edge when they wrap
// under the heading, their explanations read left to right, and a saved
// meeting's confirmation does not borrow the "Asked you" tint. Fictional
// stand-in fixtures only: no microphone, calendar, provider or network.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-history';

async function openNative(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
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
  await page.waitForFunction(() => !!window.liveTest);
}

async function endedSession(page: Page) {
  await page.evaluate(async () => {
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
      transcript: [
        {
          id: 't1-0-0',
          atMs: 5_000,
          speaker: 'You',
          text: 'The fictional greenhouse rota needs two more names.',
        },
      ],
      transcription: { provider: 'Deepgram', stopped: 'network' },
      cue: null,
    });
  });
}

const rightEdge = async (page: Page, selector: string) =>
  page.locator(selector).evaluate((el) => el.getBoundingClientRect().right);

for (const [size, width, height] of [
  ['usual', 1320, 880],
  ['smallest', 880, 640],
] as const) {
  test(`${size} window: Start sits at the strip's right edge and its note reads left to right`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    await openNative(page);
    const start = page.getByRole('button', {
      name: 'Start live session',
      exact: true,
    });
    await expect(start).toBeVisible();
    const strip = await rightEdge(page, '.session-strip');
    const button = (await start.boundingBox())!;
    expect(Math.abs(button.x + button.width - strip)).toBeLessThanOrEqual(1);
    const disclosures = page.locator('.session-start-disclosure');
    await expect(disclosures).not.toHaveCount(0);
    for (const note of await disclosures.all())
      await expect(note).toHaveCSS('text-align', 'left');
    const readySummaryBox = (await page
      .locator('.session-ready-details > summary')
      .boundingBox())!;
    expect(readySummaryBox.height).toBeGreaterThanOrEqual(24);
  });

  test(`${size} window: after a meeting, Resume stays beside Start and the save confirmation is neutral`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    await openNative(page);
    await endedSession(page);
    const resume = page.getByRole('button', {
      name: 'Resume this meeting',
      exact: true,
    });
    const start = page.getByRole('button', {
      name: 'Start live session',
      exact: true,
    });
    await expect(resume).toBeVisible();
    const strip = await rightEdge(page, '.session-strip');
    const startBox = (await start.boundingBox())!;
    const resumeBox = (await resume.boundingBox())!;
    expect(Math.abs(startBox.x + startBox.width - strip)).toBeLessThanOrEqual(
      1,
    );
    // Same row: their centres line up (Start is the taller, primary button).
    const centre = (box: { y: number; height: number }) =>
      box.y + box.height / 2;
    expect(Math.abs(centre(resumeBox) - centre(startBox))).toBeLessThanOrEqual(
      1,
    );
    for (const note of await page.locator('.session-start-disclosure').all())
      await expect(note).toHaveCSS('text-align', 'left');

    const sessionStrip = page.locator('.session-strip');
    await expect(page.locator('.keep-history.is-kept')).toHaveCount(0);
    await expect(sessionStrip.locator('.session-badge.is-saved')).toHaveText(
      'Saved',
    );
    await expect(sessionStrip).toContainText('“Fictional garden committee”');
    await expect(
      sessionStrip.getByRole('button', { name: 'Open in Meetings' }),
    ).toBeVisible();
    await expect(
      sessionStrip.locator('.session-details-disclosure'),
    ).not.toHaveAttribute('open');
    const endedSummaryBox = (await sessionStrip
      .locator('.session-details-disclosure > summary')
      .boundingBox())!;
    expect(endedSummaryBox.height).toBeGreaterThanOrEqual(24);
    await expect(sessionStrip.locator('.session-ended-meta')).not.toHaveText(
      /^\s*·/,
    );
  });
}
