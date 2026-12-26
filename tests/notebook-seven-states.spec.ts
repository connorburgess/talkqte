import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test, type Locator, type Page } from '@playwright/test';
import { firstCue, firstLine, standIn } from './fixtures/stand-in';

// Fictional V4 seven-state Notebook sequence check:
// idle -> starting -> listening -> cue shown -> paused -> stopped -> failed.
// No real microphone, transcription, or provider request runs here.

const SHOT_DIR = process.env.CAPTURE_SEVEN_STATES_SHOTS || '';

const title = (page: Page) => page.getByRole('heading', { level: 1 });
const session = (page: Page) =>
  page.getByRole('region', { name: 'Session', exact: true });
const startBtn = (page: Page) =>
  page.getByRole('button', { name: 'Start live session', exact: true });
const cancelBtn = (page: Page) =>
  page.getByRole('button', { name: 'Cancel start', exact: true });
const stopBtn = (page: Page) =>
  page.getByRole('button', { name: 'Stop live session', exact: true });
const pauseBtn = (page: Page) =>
  page.getByRole('button', { name: 'Pause cues', exact: true });
const resumeBtn = (page: Page) =>
  page.getByRole('button', { name: 'Resume cues', exact: true });
const companion = (page: Page) =>
  page.getByRole('complementary', { name: 'Question companion' });

async function expectNoHorizontalOverflow(
  page: Page,
  width: number,
  stateName: string,
) {
  const scrollWidth = await page.evaluate(
    () => document.documentElement.scrollWidth,
  );
  expect(
    scrollWidth,
    `${stateName} horizontal overflow at ${width}px`,
  ).toBeLessThanOrEqual(width);
}

async function expectWithinViewportWidth(
  page: Page,
  target: Locator,
  label: string,
) {
  await expect(target, `${label} visible`).toBeVisible();
  const box = await target.boundingBox();
  const viewport = page.viewportSize()!;
  expect(box, `${label} bounding box`).not.toBeNull();
  expect(box!.x, `${label} left edge`).toBeGreaterThanOrEqual(0);
  expect(box!.x + box!.width, `${label} right edge`).toBeLessThanOrEqual(
    viewport.width + 1,
  );
}

/**
 * Verifies no visible surface in the Notebook renders a one-sided accent bar
 * (a single side with border-width >= 2px while the other three sides are 0px).
 */
async function expectNoOneSidedAccentBorders(page: Page, stateName: string) {
  const offenders = await page.evaluate(() => {
    const found: string[] = [];
    const nodes = document.querySelectorAll<HTMLElement>(
      'main *, [role="alert"], [role="region"], [role="complementary"]',
    );
    for (const el of nodes) {
      const style = getComputedStyle(el);
      if (style.display === 'none' || style.visibility === 'hidden') continue;
      const rect = el.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      const widths = [
        parseFloat(style.borderTopWidth) || 0,
        parseFloat(style.borderRightWidth) || 0,
        parseFloat(style.borderBottomWidth) || 0,
        parseFloat(style.borderLeftWidth) || 0,
      ];
      const nonZero = widths.filter((w) => w > 0);
      if (nonZero.length === 1 && nonZero[0] >= 2) {
        found.push(
          `${el.tagName.toLowerCase()}.${[...el.classList].join('.')} (${widths.join('/')})`,
        );
      }
    }
    return found;
  });
  expect(offenders, `${stateName} one-sided accent borders`).toEqual([]);
}

async function expectNotImplyingCapture(page: Page, stateName: string) {
  await expect(
    page.locator('.session-clock'),
    `${stateName}: no live session clock`,
  ).toHaveCount(0);
  await expect(
    page.locator('.session-recording'),
    `${stateName}: no active recording badge`,
  ).toHaveCount(0);
  await expect(stopBtn(page), `${stateName}: no Stop live session`).toHaveCount(
    0,
  );
  await expect(cancelBtn(page), `${stateName}: no Cancel start`).toHaveCount(0);
  await expect(
    session(page),
    `${stateName}: never says Live session in progress`,
  ).not.toContainText('Live session in progress');
  await expect(
    session(page),
    `${stateName}: never says Audio is being kept`,
  ).not.toContainText('Audio is being kept');
}

async function captureShot(page: Page, prefix: string, name: string) {
  if (!SHOT_DIR) return;
  mkdirSync(SHOT_DIR, { recursive: true });
  await page.screenshot({
    path: join(SHOT_DIR, `${prefix}-${name}.png`),
    fullPage: false,
  });
}

for (const viewport of [
  { label: 'desktop', width: 1320, height: 880 },
  { label: 'narrow', width: 390, height: 844 },
]) {
  test(`Notebook moves cleanly through all seven states in one sequence (${viewport.label} ${viewport.width}px)`, async ({
    page,
  }) => {
    await page.setViewportSize({
      width: viewport.width,
      height: viewport.height,
    });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await standIn(page, '/?live&hold-start&keys=set');

    // 1. IDLE (before a session)
    await expect(title(page)).toHaveText('Ready for a meeting');
    await expect(startBtn(page)).toBeEnabled();
    await expectWithinViewportWidth(page, startBtn(page), 'Start live session');
    await expectNotImplyingCapture(page, 'idle');
    await expect(page.locator('.session-state .status-dot')).toHaveCount(0);
    await expect(companion(page)).toContainText(
      'During a session, a cue shows here only when it helps.',
    );
    await expect(
      page.getByRole('button', { name: 'Export Markdown…', exact: true }),
    ).toHaveCount(0);
    await expectNoHorizontalOverflow(page, viewport.width, 'idle');
    await expectNoOneSidedAccentBorders(page, 'idle');

    // Keep a fictional pre-meeting note so the sequence also checks continuity.
    const notes = page.getByRole('textbox', {
      name: 'Meeting notes',
      exact: true,
    });
    await notes.fill('Fictional prep: confirm the welcome guide owner.');
    await captureShot(page, viewport.label, '01-idle');

    // 2. STARTING (keyboard Start -> Cancel start focused and reachable)
    await startBtn(page).focus();
    await page.keyboard.press('Enter');
    await expect(title(page)).toHaveText('Preparing live session');
    await expect(cancelBtn(page)).toBeEnabled();
    await expect(cancelBtn(page)).toBeFocused();
    await expectWithinViewportWidth(page, cancelBtn(page), 'Cancel start');
    await expect(startBtn(page)).toHaveCount(0);
    await expect(page.locator('.session-clock')).toHaveCount(0);
    await expect(
      page.getByRole('region', { name: 'Microphone', exact: true }),
    ).toContainText('Cancel start to prevent capture.');
    await expectNoHorizontalOverflow(page, viewport.width, 'starting');
    await expectNoOneSidedAccentBorders(page, 'starting');
    await captureShot(page, viewport.label, '02-starting');

    // 3. LISTENING (release start -> active session, no cue yet, Stop reachable)
    await page.evaluate(() => window.captureTest.releaseStart());
    await expect(title(page)).toHaveText('Live session in progress');
    await expect(page.locator('.session-clock')).toHaveText('0:00');
    await expect(session(page)).toContainText(
      'Your microphone · audio not recorded',
    );
    await expect(stopBtn(page)).toBeEnabled();
    await expect(stopBtn(page)).toBeFocused();
    await expectWithinViewportWidth(page, stopBtn(page), 'Stop live session');
    await expect(pauseBtn(page)).toBeEnabled();
    await expectWithinViewportWidth(page, pauseBtn(page), 'Pause cues');
    await expect(cancelBtn(page)).toHaveCount(0);
    await expect(startBtn(page)).toHaveCount(0);
    await expect(page.getByRole('heading', { name: firstCue })).toHaveCount(0);
    await expectNoHorizontalOverflow(page, viewport.width, 'listening');
    await expectNoOneSidedAccentBorders(page, 'listening');
    await captureShot(page, viewport.label, '03-listening');

    // 4. CUE SHOWN (fictional speech raises one cue with inspectable source)
    await page.evaluate(
      ([text, question]) => window.liveTest.say(text, question),
      [firstLine, firstCue],
    );
    await expect(title(page)).toHaveText('Live session in progress');
    await expect(page.locator('.session-clock')).toHaveText('0:01');
    const cueHeading = page.getByRole('heading', { name: firstCue });
    await expect(cueHeading).toBeVisible();
    await expect(companion(page)).toContainText(firstLine);
    const holdBtn = companion(page).getByRole('button', {
      name: 'Hold',
      exact: true,
    });
    const dismissBtn = companion(page).getByRole('button', {
      name: 'Dismiss',
      exact: true,
    });
    await expect(holdBtn).toBeEnabled();
    await expect(dismissBtn).toBeEnabled();
    await holdBtn.focus();
    await expect(holdBtn).toBeFocused();
    // Hold's 44px focus target must sit cleanly between the cue heading and source label.
    const [headingBox, holdBox, sourceBox] = await Promise.all([
      cueHeading.boundingBox(),
      holdBtn.boundingBox(),
      companion(page).locator('.cue-source').boundingBox(),
    ]);
    expect(headingBox && holdBox && sourceBox).toBeTruthy();
    expect(holdBox!.y).toBeGreaterThanOrEqual(
      headingBox!.y + headingBox!.height,
    );
    expect(holdBox!.y + holdBox!.height).toBeLessThanOrEqual(sourceBox!.y);
    await expect(stopBtn(page)).toBeEnabled();
    await expectWithinViewportWidth(page, stopBtn(page), 'Stop live session');
    await expect(pauseBtn(page)).toBeEnabled();
    await expectNoHorizontalOverflow(page, viewport.width, 'cue-shown');
    await expectNoOneSidedAccentBorders(page, 'cue-shown');
    await captureShot(page, viewport.label, '04-cue-shown');

    // 5. PAUSED (Pause cues clears the cue, keeps audio/transcript truthful, Stop stays reachable)
    await pauseBtn(page).focus();
    await page.keyboard.press('Enter');
    await expect(title(page)).toHaveText('Cues paused · session continues');
    await expect(session(page)).toContainText(
      'Microphone and transcript continue. Stop live session when done.',
    );
    await expect(cueHeading).toHaveCount(0);
    await expect(resumeBtn(page)).toBeEnabled();
    await expectWithinViewportWidth(page, resumeBtn(page), 'Resume cues');
    await expect(stopBtn(page)).toBeEnabled();
    await expectWithinViewportWidth(page, stopBtn(page), 'Stop live session');
    await expectNoHorizontalOverflow(page, viewport.width, 'paused');
    await expectNoOneSidedAccentBorders(page, 'paused');
    await captureShot(page, viewport.label, '05-paused');

    // 6. STOPPED (Stop -> deliberate confirmation -> End and save -> Live session ended)
    await stopBtn(page).focus();
    await page.keyboard.press('Enter');
    const endGroup = page.getByRole('group', { name: 'End this meeting?' });
    await expect(endGroup).toBeVisible();
    await expect(
      endGroup.getByRole('button', {
        name: 'Keep the meeting going',
        exact: true,
      }),
    ).toBeFocused();
    await endGroup
      .getByRole('button', { name: /^End (and save|meeting)$/ })
      .press('Enter');
    await expect(title(page)).toHaveText('Live session ended');
    await expectNotImplyingCapture(page, 'stopped');
    await expect(session(page).locator('.session-badge.is-saved')).toHaveText(
      'Saved',
    );
    await expect(
      session(page).getByRole('button', { name: 'Open in Meetings' }),
    ).toBeVisible();
    await expect(companion(page)).toContainText('Cues have stopped.');
    await expect(startBtn(page)).toBeEnabled();
    await expectWithinViewportWidth(page, startBtn(page), 'Start live session');
    await expect(
      page.getByRole('button', { name: 'Export Markdown…', exact: true }),
    ).toBeEnabled();
    await expect(notes).toHaveValue(
      'Fictional prep: confirm the welcome guide owner.',
    );
    await expectNoHorizontalOverflow(page, viewport.width, 'stopped');
    await expectNoOneSidedAccentBorders(page, 'stopped');
    await captureShot(page, viewport.label, '06-stopped');

    // 7. FAILED (next Start fails with a clear alert, truthful non-capturing state, retryable)
    const failureText =
      'Microphone access was denied. Check System Settings and try again.';
    await page.evaluate(
      (msg) => window.captureTest.failStart(msg),
      failureText,
    );
    // Long enough after the last press there that this one is a new one.
    await page.waitForTimeout(650);
    await startBtn(page).focus();
    await page.keyboard.press('Enter');
    const alert = page.getByRole('alert').filter({ hasText: failureText });
    await expect(alert).toBeVisible();
    await expectNotImplyingCapture(page, 'failed');
    await expect(startBtn(page)).toBeEnabled();
    await expectWithinViewportWidth(page, startBtn(page), 'Start live session');
    await expectNoHorizontalOverflow(page, viewport.width, 'failed');
    await expectNoOneSidedAccentBorders(page, 'failed');
    await captureShot(page, viewport.label, '07-failed');
  });
}
