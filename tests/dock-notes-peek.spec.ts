// Read-only prepared-notes peek inside the floating companion dock.
// Fictional stand-in fixtures only: mirrors native Rust validated
// `set_companion_notes_peek` open/close, least-privilege closed snapshots,
// eligible prior-note source/date/revision/withdrawal boundaries, Direction C
// layout, 44x44 targets, WCAG contrast, keyboard accessibility, Pause/Stop
// preservation, new-cue auto-close vs existing-cue return, and zero
// provider/capture/Ask dispatch when peeking. Native macOS focus, Spaces, and
// VoiceOver acceptance remain separate from browser fixtures.
import { expect, test, type Locator, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type { Cue, DockPreparedNotes } from '../src/lib/types';

const samplePrepared: DockPreparedNotes = {
  sessionMode: 'interview',
  focus: ['Queue trade-off', 'Migration rollback'],
  notes:
    'Fictional example: moved batch billing to a bounded worker queue.\nTrade-off was 2 engineer-days of monthly upkeep; cut p99 timeout errors by 64%.',
  priorNotes: [
    {
      provider: 'granola',
      sourceId: 'g-fictional-1',
      title: 'Billing queue retro',
      sourceDate: '2026-11-04',
      excerpt:
        'Dry-run replay cap prevented duplicate invoices during the staging cutover.',
      revision: 2,
    },
  ],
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
  priorNotes: [
    {
      provider: 'file',
      sourceId: 'f-undated-1',
      title: 'Cutover runbook',
      sourceDate: '',
      excerpt:
        'Keep manual replay confirmation enabled until queue depth clears.',
      revision: 1,
      unconfirmed: true,
    },
  ],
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
  // Pause, live transcript, notebook and hide.
  await expect(bar.locator('.companion-control')).toHaveCount(4);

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
  // Pause, live transcript, notebook and hide.
  await expect(bar.locator('.companion-control')).toHaveCount(4);
});

test('dense 5-control live bar with cloud processing and Prepared notes fits 320x76 with 44x44 targets', async ({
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
  // Nothing in the companion ends the session, so the dense bar has five.
  await expect(bar.locator('.companion-control')).toHaveCount(5);
  for (const name of [
    'Pause cues',
    'Prepared notes',
    'Live transcript, 0 lines',
    'Transcript and Ask',
    'Hide companion',
  ]) {
    const button = bar.getByRole('button', { name, exact: true });
    await expect(button).toBeInViewport({ ratio: 1 });
    const box = (await button.boundingBox())!;
    expect(box.width, `${name} width`).toBeGreaterThanOrEqual(44);
    expect(box.height, `${name} height`).toBeGreaterThanOrEqual(44);
  }
  await expectFitsViewport(page, 'dense 5-control bar');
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
    await expect(peek.getByRole('list', { name: 'Prior notes' })).toContainText(
      'Billing queue retro',
    );
    await expect(peek.getByRole('list', { name: 'Prior notes' })).toContainText(
      'Granola · 2026-11-04',
    );
    await expect(
      peek.getByRole('list', { name: 'Prior notes' }),
    ).not.toContainText('rev 2');
    const details = peek.locator('details.dock-notes-peek-details');
    await expect(details).not.toHaveAttribute('open', '');
    await details.locator('summary').click();
    await expect(details).toContainText('Billing queue retro · rev 2');
    await expect(peek).toContainText('Read-only. Viewing sends nothing.');

    // WCAG contrast on light card, prior-note surface, and dark toggle.
    expect(
      await contrastAgainst(
        peek.locator('.dock-notes-peek-text'),
        '.dock-notes-peek',
      ),
    ).toBeGreaterThanOrEqual(4.5);
    expect(
      await contrastAgainst(
        peek.locator('.dock-notes-peek-prior-meta'),
        '.dock-notes-peek-prior-item',
      ),
    ).toBeGreaterThanOrEqual(4.5);
    expect(
      await contrastAgainst(
        peek.locator('.dock-notes-peek-note'),
        '.dock-notes-peek-details-body',
      ),
    ).toBeGreaterThanOrEqual(4.5);
    await details.locator('summary').click();
    expect(
      await contrastAgainst(toggle, '.companion-shell'),
    ).toBeGreaterThanOrEqual(3);

    // Pause and the notebook remain reachable while peeking, and the window
    // fits cleanly.
    await expect(
      bar.getByRole('button', { name: 'Pause cues', exact: true }),
    ).toBeInViewport({ ratio: 1 });
    await expect(
      bar.getByRole('button', { name: 'Transcript and Ask', exact: true }),
    ).toBeInViewport({ ratio: 1 });
    await expectFitsViewport(page, `peek ${size}`);

    // Reduced motion runs zero animations.
    expect(
      await peek.evaluate((el) => el.getAnimations({ subtree: true }).length),
    ).toBe(0);

    // Native-validated peek toggle calls ONLY `set_companion_notes_peek` — zero
    // capture, processing, Ask, or provider commands.
    const ipcSinceToggle = await page.evaluate(
      (startIndex) => window.microphoneTest.calls.slice(startIndex),
      beforeMicCalls,
    );
    expect(
      ipcSinceToggle.filter((cmd) => !cmd.startsWith('plugin:event|')),
    ).toEqual(['set_companion_notes_peek']);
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

test('long notes and undated unconfirmed prior notes scroll internally, Escape closes and restores focus, and Pause/Stop keep working', async ({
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
  await expect(peek.getByRole('list', { name: 'Prior notes' })).toContainText(
    'File · Unknown date',
  );
  await expect(peek.getByRole('list', { name: 'Prior notes' })).toContainText(
    'Not verified',
  );
  await expect(
    peek.getByRole('list', { name: 'Prior notes' }),
  ).not.toContainText('rev 1');
  await expect(peek.locator('details.dock-notes-peek-details')).toContainText(
    'Cutover runbook · rev 1',
  );
  await expectFitsViewport(page, 'long peek');

  const overflowsInternally = await scrollRegion.evaluate(
    (el) => el.scrollHeight > el.clientHeight,
  );
  expect(overflowsInternally).toBe(true);
  await scrollRegion.focus();
  await page.keyboard.press('End');
  const scrolledDown = await scrollRegion.evaluate((el) => el.scrollTop > 0);
  expect(scrolledDown).toBe(true);

  // Escape inside peek closes it via native command and returns focus to Prepared notes.
  await page.keyboard.press('Escape');
  await expect(peek).toHaveCount(0);
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await expect(toggle).toBeFocused();

  // Pause cues works while peek is open without closing peek or losing notes.
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await toggle.click();
  await expect(peek).toBeVisible();
  await bar.getByRole('button', { name: 'Pause cues', exact: true }).click();
  await expect(
    bar.getByRole('button', { name: 'Resume cues', exact: true }),
  ).toBeVisible();
  await expect(peek).toBeVisible();

  // Updating/withdrawing prior notes removes them immediately from the open peek.
  await page.evaluate(
    (prepared) =>
      window.liveTest.setPreparedNotes({ ...prepared, priorNotes: [] }),
    longPrepared,
  );
  await expect(peek.getByRole('list', { name: 'Prior notes' })).toHaveCount(0);

  // The session ending (from the notebook) closes peek automatically.
  await page.evaluate(() =>
    window.liveTest.publish({ status: 'ended', cue: null }),
  );
  await expect(peek).toHaveCount(0);
});

test('a new live cue closes open peek automatically, while opening peek over an existing cue preserves the way back to it', async ({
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

  // When a brand-new cue arrives while peeking, native state closes peek so
  // the new cue is surfaced immediately rather than hidden behind notes.
  await page.evaluate((value) => window.liveTest.setCue(value), sampleCue);
  await expect(peek).toHaveCount(0);
  const question = page.getByRole('region', { name: 'Suggested question' });
  await expect(question).toBeVisible();
  await expect(question.getByRole('heading')).toContainText(
    'Mention the 2 engineer-days of monthly upkeep trade-off.',
  );

  // Explicitly opening peek while that existing cue is visible preserves the
  // cue and offers the explicit way back to it.
  await toggle.click();
  await expect(peek).toBeVisible();
  const showCue = peek.getByRole('button', {
    name: 'Show the current cue',
    exact: true,
  });
  await expect(showCue).toBeVisible();
  const showCueBox = (await showCue.boundingBox())!;
  expect(showCueBox.height).toBeGreaterThanOrEqual(44);
  await expectFitsViewport(page, 'peek with waiting cue');

  // Clicking it closes peek and immediately reveals the intact cue.
  await showCue.click();
  await expect(peek).toHaveCount(0);
  await expect(question).toBeVisible();
  await expect(question.getByRole('heading')).toContainText(
    'Mention the 2 engineer-days of monthly upkeep trade-off.',
  );
});

test('Hide companion and session replacement both reset native peek state closed', async ({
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
  const peek = page.getByRole('region', {
    name: 'Prepared notes',
    exact: true,
  });
  await toggle.click();
  await expect(peek).toBeVisible();

  // Hide companion resets peek closed; showing companion again stays resting.
  await bar
    .getByRole('button', { name: 'Hide companion', exact: true })
    .click();
  await expect(peek).toHaveCount(0);
  await page.evaluate(() => window.liveTest.publish({ overlayEnabled: true }));
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await expect(peek).toHaveCount(0);

  // Opening peek, stopping, and starting a replacement live session stays closed.
  await toggle.click();
  await expect(peek).toBeVisible();
  await page.evaluate(() =>
    window.liveTest.publish({ status: 'ended', cue: null }),
  );
  await expect(peek).toHaveCount(0);
  await page.evaluate(() => window.liveTest.start());
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await expect(peek).toHaveCount(0);
});
