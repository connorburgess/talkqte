// Opt-in fictional visual evidence only. No provider, device, audio or native run.
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

const sources = {
  base: '228aa20425808c9e8cbf068a2fc7a93246d3b0a4',
  equal: 'dbbadd6105bb320e83bc2c494b68ce57cda9e862',
  summary: '831582ca5d6db31f82d3ff103888e8fb9cd0f7a4',
} as const;
const enabled = process.env.NOTEBOOK_VISUAL_CAPTURE === '1';
// This file is copied unchanged into each exact archive by the opt-in workflow.
// The existing config, fixtures and dependency closure are identical across all
// three revisions; only this evidence spec and a source marker are overlaid.
test.describe.configure({ retries: 0 });
test.use({ trace: 'off', screenshot: 'off', video: 'off' });
test.skip(
  !enabled,
  'Only the explicitly pinned manual capture step enables this case',
);

test('fictional notebook revision capture', async ({ browser }, testInfo) => {
  expect(testInfo.project.name).toBe('chromium');
  const label = process.env.NOTEBOOK_CAPTURE_REVISION as keyof typeof sources;
  expect(Object.keys(sources)).toContain(label);
  const source = sources[label];
  expect(process.env.NOTEBOOK_CAPTURE_SOURCE_SHA).toBe(source);
  expect(readFileSync('.notebook-capture-source', 'utf8').trim()).toBe(source);
  const directory = process.env.NOTEBOOK_CAPTURE_DIR!;
  expect(directory).toBeTruthy();
  const deadline = Number(process.env.NOTEBOOK_CAPTURE_DEADLINE);
  expect(Number.isFinite(deadline)).toBe(true);
  expect(deadline - Date.now()).toBeGreaterThan(0);
  expect(deadline - Date.now()).toBeLessThanOrEqual(120_000);
  test.setTimeout(Math.min(110_000, deadline - Date.now()));
  const sha = (bytes: Buffer) =>
    createHash('sha256').update(bytes).digest('hex');
  const manifestPath = join(directory, `${label}.json`);
  const images: Record<string, unknown>[] = [];
  const manifest = {
    label,
    source,
    comparison:
      label === 'base'
        ? 'unchanged before'
        : `separate PR${label === 'equal' ? '649' : '650'} after`,
    toolSha: process.env.NOTEBOOK_CAPTURE_TOOL_SHA,
    specSha256: sha(readFileSync('tests/notebook-visual-capture.spec.ts')),
    fixtureTree: '9e1d399fcceda5cd2f6b4c6cb0c231eb738465e1',
    browser: browser.version(),
    clock: '2026-12-03T09:00:00.000Z',
    overlays: [
      'tests/notebook-visual-capture.spec.ts',
      '.notebook-capture-source',
    ],
    images,
  };
  const checkBounds = () => {
    expect(Date.now()).toBeLessThan(deadline);
    const names = readdirSync(directory);
    expect(
      names.filter((name) => name.endsWith('.png')).length,
    ).toBeLessThanOrEqual(24);
    expect(
      names.reduce(
        (sum, name) => sum + statSync(join(directory, name)).size,
        0,
      ),
    ).toBeLessThanOrEqual(20 * 1024 * 1024);
  };
  const capture = async (page: Page, width: number, state: string) => {
    checkBounds();
    await expect
      .poll(() => page.evaluate(() => document.documentElement.scrollWidth))
      .toBeLessThanOrEqual(width);
    const session = page.getByRole('region', { name: 'Session', exact: true });
    const ended = state === 'summary-ended-recording-off';
    const snapshot = await page.evaluate(() => window.liveTest.session());
    await expect(
      session.getByRole('heading', {
        name: ended ? 'Live session ended' : 'Ready for a meeting',
        exact: true,
      }),
    ).toBeVisible();
    await expect(
      session.getByRole('heading', {
        name: ended ? 'Ready for a meeting' : 'Live session ended',
        exact: true,
      }),
    ).toHaveCount(0);
    expect(snapshot).toMatchObject({
      live: ended,
      status: ended ? 'ended' : 'ready',
    });
    if (ended) {
      // A stopped empty live snapshot is intentionally rendered as Ready by
      // the app. Assert actual nonempty session content, not just header copy.
      expect(snapshot.transcript.length).toBeGreaterThan(0);
      expect(snapshot.notes.trim().length).toBeGreaterThan(0);
      expect(snapshot.recordAudio).toBe(true);
      expect(snapshot.recording?.on).toBe(false);
    }
    const action = session.getByRole('button', {
      name:
        state === 'summary-ended-recording-off'
          ? 'Resume this meeting'
          : 'Start live session',
      exact: true,
    });
    await expect(action).toBeInViewport();
    await expect(
      page.getByRole('button', { name: 'Stop live session', exact: true }),
    ).toHaveCount(0);
    await expect(
      session.locator('.session-start-disclosure').first(),
    ).toBeInViewport();
    await page.evaluate(() => document.fonts.ready);
    await page.evaluate(
      () =>
        new Promise<void>((resolve) =>
          requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
        ),
    );
    const filename = `${label}-${width}-${state}.png`;
    const bytes = await page.screenshot({
      animations: 'disabled',
      fullPage: false,
    });
    const used = readdirSync(directory).reduce(
      (sum, name) => sum + statSync(join(directory, name)).size,
      0,
    );
    expect(used + bytes.length + 64 * 1024).toBeLessThanOrEqual(
      20 * 1024 * 1024,
    );
    expect(
      readdirSync(directory).filter((name) => name.endsWith('.png')).length,
    ).toBeLessThan(24);
    writeFileSync(join(directory, filename), bytes, { flag: 'wx' });
    const notes = await page.locator('#meeting-editor').boundingBox();
    const focus = await page
      .getByRole('complementary', { name: 'Question companion' })
      .boundingBox();
    images.push({
      state,
      viewport: { width, height: 880 },
      filename,
      bytes: bytes.length,
      sha256: sha(bytes),
      notes,
      focus,
      session: await session.boundingBox(),
      action: await action.boundingBox(),
      disclosure: await session
        .locator('.session-start-disclosure')
        .first()
        .boundingBox(),
      sessionState: {
        live: snapshot.live,
        status: snapshot.status,
        transcriptLines: snapshot.transcript.length,
        nonemptyNotes: !!snapshot.notes.trim(),
        recordAudio: snapshot.recordAudio,
        recordingOn: snapshot.recording?.on,
      },
    });
    writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
    checkBounds();
    return filename;
  };
  const families = label === 'base' ? ['equal', 'summary'] : [label];
  for (const family of families) {
    for (const width of [1320, 390]) {
      checkBounds();
      const context = await browser.newContext({
        baseURL: 'http://127.0.0.1:1420',
        viewport: { width, height: 880 },
        reducedMotion: 'reduce',
        serviceWorkers: 'block',
        timezoneId: 'UTC',
        locale: 'en-GB',
        deviceScaleFactor: 1,
        colorScheme: 'light',
      });
      const page = await context.newPage();
      const outsideRequests: string[] = [];
      await context.route('**/*', (route) => {
        const url = new URL(route.request().url());
        if (url.origin === 'http://127.0.0.1:1420') return route.continue();
        outsideRequests.push(url.origin);
        return route.abort();
      });
      try {
        await page.clock.setFixedTime(new Date('2026-12-03T09:00:00.000Z'));
        await standIn(page, '/?live-from-keys');
        const ready = page.getByRole('heading', {
          name: 'Ready for a meeting',
          exact: true,
        });
        await expect(ready).toBeVisible();
        const session = page.getByRole('region', {
          name: 'Session',
          exact: true,
        });
        const start = session.getByRole('button', {
          name: 'Start live session',
          exact: true,
        });
        await expect(start).toBeEnabled();
        await expect(start).toBeInViewport();
        if (family === 'equal') {
          await page
            .getByRole('textbox', { name: 'Meeting notes', exact: true })
            .fill('Fictional greenhouse rota: confirm the Friday volunteer.');
          const notes = page.locator('#meeting-editor');
          const focus = page.getByRole('complementary', {
            name: 'Question companion',
          });
          if (width === 1320 && label === 'equal') {
            await expect
              .poll(async () =>
                Math.abs(
                  (await notes.boundingBox())!.width -
                    (await focus.boundingBox())!.width,
                ),
              )
              .toBeLessThanOrEqual(1);
          }
          await capture(page, width, 'equal-default');
          // Same saved custom value on every revision, including stacked views.
          await page.addInitScript(() => {
            (
              window as unknown as { standInSavedSettings: unknown }
            ).standInSavedSettings = {
              panels: { sidebarWidth: null, notesRatio: 0.6 },
            };
          });
          await page.reload();
          await expect(ready).toBeVisible();
          await page
            .getByRole('textbox', { name: 'Meeting notes', exact: true })
            .fill('Fictional greenhouse rota: confirm the Friday volunteer.');
          await expect
            .poll(
              async () =>
                (await page.evaluate(() => window.captureTest.savedSettings()))
                  .panels.notesRatio,
            )
            .toBe(0.6);
          await start.focus();
          await capture(page, width, 'equal-custom');
          await page
            .getByRole('button', { name: 'Settings', exact: true })
            .click();
          await page
            .getByRole('navigation', { name: 'Settings sections' })
            .getByRole('link', { name: 'Meetings & storage', exact: true })
            .click();
          await page
            .getByRole('button', { name: 'Reset panel sizes' })
            .press('Enter');
          await page
            .getByRole('button', { name: 'Notebook', exact: true })
            .click();
          await expect
            .poll(
              async () =>
                (await page.evaluate(() => window.captureTest.savedSettings()))
                  .panels.notesRatio,
            )
            .toBeNull();
          if (width === 1320 && label === 'equal') {
            await expect
              .poll(async () =>
                Math.abs(
                  (await notes.boundingBox())!.width -
                    (await focus.boundingBox())!.width,
                ),
              )
              .toBeLessThanOrEqual(1);
          }
          await capture(page, width, 'equal-reset');
        } else {
          await page.evaluate(() =>
            window.liveTest.publish({ recordAudio: true }),
          );
          const details = session.locator('.session-details-disclosure');
          const revised = label === 'summary';
          await expect(session).toContainText(
            revised
              ? 'Audio recording enabled.'
              : 'Audio is being kept on this Mac. Let the others know.',
          );
          const compact = await capture(page, width, 'summary-ready-compact');
          if (revised) {
            const disclosure = details.locator('summary');
            await expect(details).not.toHaveAttribute('open');
            await disclosure.focus();
            await page.keyboard.press('Enter');
            await expect(disclosure).toBeFocused();
            await expect(details).toHaveAttribute('open', '');
            await expect(details).toContainText(
              'Stop the live session in the notebook or the menu bar',
            );
            await expect(details).toBeInViewport();
            await expect(start).toBeInViewport();
            await capture(page, width, 'summary-ready-expanded');
            await page.keyboard.press('Enter');
          } else {
            await expect(details).toHaveCount(0);
            images.push({
              state: 'summary-ready-expanded',
              viewport: { width, height: 880 },
              imageRef: compact,
              unavailable:
                'Baseline has no Ready disclosure; no expansion claimed',
            });
            writeFileSync(
              manifestPath,
              `${JSON.stringify(manifest, null, 2)}\n`,
            );
          }
          // Publish a fictional stopped recording snapshot; never start capture.
          await page.evaluate(async () => {
            window.historyTest.setAfterSessionKeep('off');
            await window.liveTest.publish({
              live: true,
              status: 'running',
              notes: 'Fictional greenhouse rota: confirm the Friday volunteer.',
              transcript: [],
              cue: null,
            });
            await window.liveTest.publish({
              status: 'ended',
              elapsedMs: 180_000,
              meetingTitle: 'Fictional greenhouse rota',
              notes: 'Fictional greenhouse rota: confirm the Friday volunteer.',
              transcript: [
                {
                  id: 't1-0-0',
                  atMs: 4000,
                  speaker: 'You',
                  text: 'Fictional: the Friday slot is open.',
                },
              ],
              recordAudio: true,
              recording: { on: false },
              cue: null,
            });
          });
          await expect(session).toContainText(
            revised
              ? 'Recording stopped.'
              : 'Audio is being kept on this Mac. Let the others know.',
          );
          await expect(
            session.getByRole('button', {
              name: 'Resume this meeting',
              exact: true,
            }),
          ).toBeInViewport();
          await expect(
            page.getByRole('button', {
              name: 'Stop live session',
              exact: true,
            }),
          ).toHaveCount(0);
          await capture(page, width, 'summary-ended-recording-off');
        }
        expect(outsideRequests).toEqual([]);
      } finally {
        await context.close();
      }
    }
  }
  checkBounds();
});
