// Read-only prepared-notes peek inside the floating companion dock.
// Fictional stand-in fixtures only: verifies Direction C layout, 44x44 targets,
// WCAG contrast, keyboard accessibility, Pause/Stop preservation, active-cue
// coexistence, and zero provider/capture/Ask dispatch when peeking. Native Rust
// CueSnapshot projection and macOS window-height expansion remain separate.
import { expect, test, type Locator, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type { Cue, DockPreparedNotes } from '../src/lib/types';

const samplePrepared: DockPreparedNotes = {
  sessionMode: 'interview',
  focus: ['Queue trade-off', 'Migration rollback'],
  notes:
    'Fictional example: moved batch billing to a bounded worker queue.\nTrade-off was 2 engineer-days of monthly upkeep; cut p99 timeout errors by 64%.',
};

const longPrepared: DockPreparedNotes = {
  sessionMode: 'interview',
  focus: ['Incident trade-off', 'Customer impact', 'Rollback guard'],
  notes: [
    'Situation: nightly sync job stalled during peak billing across three fictional regions.',
    'Contribution: split retries into a bounded dead-letter queue with explicit dry-run verification and clear replay caps.',
    'Trade-off: added two engineer-days of monthly upkeep and required manual operator review before replaying stalled items.',
    'Result: zero missed invoices over two quarters and median recovery dropped from forty minutes to under four minutes.',
  ].join('\n\n'),
};

const sampleCue: Cue = {
  id: 'fictional-peek-cue',
  kind: 'Suggestion',
  question: 'Mention the 2 engineer-days of monthly upkeep trade-off.',
  evidence: 'What trade-off did you accept when moving to the worker queue?',
  sourceId: 'transcript:fictional-1',
  remainingMs: 18_000,
  totalMs: 18_000,
  held: false,
  resolvedBy: null,
  note: null,
  aboutFocus: false,
};

async function openCompanion(page: Page) {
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
  await page.goto('/?window=cue&live');
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());
  return page.locator('header.companion-bar');
}

async function expectFitsViewport(page: Page, label: string) {
  const sizes = await page.evaluate(() => ({
    width: document.documentElement.scrollWidth,
    height: document.querySelector('main')!.scrollHeight,
    innerWidth,
    innerHeight,
  }));
  expect(sizes.width, `${label} width`).toBeLessThanOrEqual(sizes.innerWidth);
  expect(sizes.height, `${label} height`).toBeLessThanOrEqual(
    sizes.innerHeight,
  );
}

const contrastAgainst = (element: Locator, containerSelector: string) =>
  element.evaluate((node, selector) => {
    const channels = (colour: string) =>
      colour
        .match(/[\d.]+/g)!
        .slice(0, 3)
        .map(Number);
    const luminance = (rgb: number[]) => {
      const [r, g, b] = rgb.map((value) => {
        const c = value / 255;
        return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    };
    const bg = luminance(
      channels(getComputedStyle(node.closest(selector)!).backgroundColor),
    );
    const fg = luminance(channels(getComputedStyle(node).color));
    return (Math.max(bg, fg) + 0.05) / (Math.min(bg, fg) + 0.05);
  }, containerSelector);

test('absent or blank preparedNotes keeps the dock bar unchanged', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 76 });
  const bar = await openCompanion(page);
  await expect(
    bar.getByRole('button', { name: 'Prepared notes', exact: true }),
  ).toHaveCount(0);
  await expect(bar.getByRole('button')).toHaveCount(4);

  await page.evaluate(() =>
    window.liveTest.setPreparedNotes({
      notes: '   \n  ',
      focus: ['   '],
      sessionMode: 'interview',
    }),
  );
  await expect(
    bar.getByRole('button', { name: 'Prepared notes', exact: true }),
  ).toHaveCount(0);
  await expect(bar.getByRole('button')).toHaveCount(4);
});

test('dense 6-control live bar with cloud processing and Prepared notes fits 320x76 with 44x44 targets', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 76 });
  const bar = await openCompanion(page);
  await page.evaluate(
    (prepared) =>
      window.liveTest.publish({
        transcription: { provider: 'Deepgram' },
        model: 'on',
        preparedNotes: prepared,
      }),
    samplePrepared,
  );
  await expect(bar.getByRole('button')).toHaveCount(6);
  for (const name of [
    'Pause cues',
    'Turn off processing',
    'Stop live session',
    'Prepared notes',
    'Transcript and Ask',
    'Hide companion',
  ]) {
    const button = bar.getByRole('button', { name, exact: true });
    await expect(button).toBeInViewport({ ratio: 1 });
    const box = (await button.boundingBox())!;
    expect(box.width, `${name} width`).toBeGreaterThanOrEqual(44);
    expect(box.height, `${name} height`).toBeGreaterThanOrEqual(44);
  }
  await expectFitsViewport(page, 'dense 6-control bar');
});

for (const size of ['standard', 'large'] as const)
  test(`opening Prepared notes peek renders Interview focus/notes with zero provider dispatch in ${size} text`, async ({
    page,
  }) => {
    const bar = await openCompanion(page);
    await page.setViewportSize({
      width: 320,
      height: size === 'large' ? 276 : 232,
    });
    await page.evaluate(
      ([prepared, qSize]) =>
        window.liveTest.publish({
          preparedNotes: prepared,
          questionSize: qSize,
        }),
      [samplePrepared, size] as const,
    );

    const toggle = bar.getByRole('button', {
      name: 'Prepared notes',
      exact: true,
    });
    await expect(toggle).toBeVisible();
    await expect(toggle).toHaveAttribute('aria-expanded', 'false');

    const beforeMicCalls = await page.evaluate(
      () => window.microphoneTest.calls.length,
    );
    const beforeQaCalls = await page.evaluate(() => window.qaTest.calls.length);
    const beforeStarts = await page.evaluate(
      () => window.captureTest.liveStarts.length,
    );

    await toggle.click();
    await expect(toggle).toHaveAttribute('aria-expanded', 'true');

    const peek = page.getByRole('region', {
      name: 'Prepared notes',
      exact: true,
    });
    await expect(peek).toBeVisible();
    await expect(peek.getByText('Interview', { exact: true })).toBeVisible();
    await expect(peek.getByText('Local only', { exact: true })).toBeVisible();
    await expect(
      peek.getByRole('list', { name: 'Focus' }).getByRole('listitem'),
    ).toHaveText(['Queue trade-off', 'Migration rollback']);
    await expect(peek).toContainText('moved batch billing');
    await expect(peek).toContainText(
      'Viewing does not share notes with providers.',
    );

    // WCAG contrast on light card and dark toggle.
    expect(
      await contrastAgainst(
        peek.locator('.dock-notes-peek-text'),
        '.dock-notes-peek',
      ),
    ).toBeGreaterThanOrEqual(4.5);
    expect(
      await contrastAgainst(
        peek.locator('.dock-notes-peek-note'),
        '.dock-notes-peek',
      ),
    ).toBeGreaterThanOrEqual(4.5);
    expect(
      await contrastAgainst(toggle, '.companion-shell'),
    ).toBeGreaterThanOrEqual(3);

    // Pause and Stop remain reachable while peeking, and window fits cleanly.
    await expect(
      bar.getByRole('button', { name: 'Pause cues', exact: true }),
    ).toBeInViewport({ ratio: 1 });
    await expect(
      bar.getByRole('button', { name: 'Stop live session', exact: true }),
    ).toBeInViewport({ ratio: 1 });
    await expectFitsViewport(page, `peek ${size}`);

    // Reduced motion runs zero animations.
    expect(
      await peek.evaluate((el) => el.getAnimations({ subtree: true }).length),
    ).toBe(0);

    // Strictly local: viewing prepared notes invokes zero capture/processing/Ask/provider commands.
    const ipcSinceToggle = await page.evaluate(
      (startIndex) => window.microphoneTest.calls.slice(startIndex),
      beforeMicCalls,
    );
    expect(
      ipcSinceToggle.filter((cmd) => !cmd.startsWith('plugin:event|')),
    ).toEqual([]);
    expect(await page.evaluate(() => window.qaTest.calls.length)).toBe(
      beforeQaCalls,
    );
    expect(
      await page.evaluate(() => window.captureTest.liveStarts.length),
    ).toBe(beforeStarts);

    // Bottom-anchored placement keeps bar at bottom and peek cleanly above it.
    await page.evaluate(() => window.liveTest.anchor('bottom'));
    await expectFitsViewport(page, `peek bottom ${size}`);
    const barBox = (await bar.boundingBox())!;
    const peekBox = (await peek.boundingBox())!;
    expect(peekBox.y + peekBox.height).toBeLessThanOrEqual(barBox.y + 1);
  });

test('long notes scroll internally, Escape closes and restores focus, and Pause/Stop keep working', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 232 });
  const bar = await openCompanion(page);
  await page.evaluate(
    (prepared) => window.liveTest.setPreparedNotes(prepared),
    longPrepared,
  );

  const toggle = bar.getByRole('button', {
    name: 'Prepared notes',
    exact: true,
  });
  await toggle.click();
  const peek = page.getByRole('region', {
    name: 'Prepared notes',
    exact: true,
  });
  const scrollRegion = peek.getByRole('region', {
    name: 'Prepared notes text',
  });
  await expect(scrollRegion).toBeVisible();
  await expectFitsViewport(page, 'long peek');

  const overflowsInternally = await scrollRegion.evaluate(
    (el) => el.scrollHeight > el.clientHeight,
  );
  expect(overflowsInternally).toBe(true);
  await scrollRegion.focus();
  await page.keyboard.press('End');
  const scrolledDown = await scrollRegion.evaluate((el) => el.scrollTop > 0);
  expect(scrolledDown).toBe(true);

  // Escape inside peek closes it and returns keyboard focus to Prepared notes.
  await page.keyboard.press('Escape');
  await expect(peek).toHaveCount(0);
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await expect(toggle).toBeFocused();

  // Pause cues works while peek is open without closing peek or losing notes.
  await toggle.click();
  await expect(peek).toBeVisible();
  await bar.getByRole('button', { name: 'Pause cues', exact: true }).click();
  await expect(
    bar.getByRole('button', { name: 'Resume cues', exact: true }),
  ).toBeVisible();
  await expect(peek).toBeVisible();

  // Stop live session ends capture and closes peek automatically.
  await bar
    .getByRole('button', { name: 'Stop live session', exact: true })
    .click();
  await expect(peek).toHaveCount(0);
});

test('a live cue arriving while peeking is preserved and reachable via Show cue', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 232 });
  const bar = await openCompanion(page);
  await page.evaluate(
    (prepared) => window.liveTest.setPreparedNotes(prepared),
    samplePrepared,
  );

  const toggle = bar.getByRole('button', {
    name: 'Prepared notes',
    exact: true,
  });
  await toggle.click();
  const peek = page.getByRole('region', {
    name: 'Prepared notes',
    exact: true,
  });
  await expect(peek).toBeVisible();

  // Cue arrives while user is glancing at prepared notes: peek stays calm,
  // cue is not dismissed, and an explicit Show cue return button appears.
  await page.evaluate((value) => window.liveTest.setCue(value), sampleCue);
  const showCue = peek.getByRole('button', {
    name: 'Live cue waiting · Show cue',
    exact: true,
  });
  await expect(showCue).toBeVisible();
  const showCueBox = (await showCue.boundingBox())!;
  expect(showCueBox.height).toBeGreaterThanOrEqual(44);
  await expectFitsViewport(page, 'peek with waiting cue');

  // Clicking Show cue closes peek and immediately reveals the intact cue.
  await showCue.click();
  await expect(peek).toHaveCount(0);
  const question = page.getByRole('region', { name: 'Suggested question' });
  await expect(question).toBeVisible();
  await expect(question.getByRole('heading')).toContainText(
    'Mention the 2 engineer-days of monthly upkeep trade-off.',
  );
});
