// D2 / U7 keyboard access across the Companion Dock's own buttons, peek
// drawers (Live transcript, Live list, Prepared notes), and cue Hold/Dismiss
// controls. Fictional stand-in fixtures only; native OS window activation and
// screen-reader checks remain separate real-device gates.
import { expect, test, type Locator, type Page } from '@playwright/test';
import {
  cue,
  firstCue,
  firstLine,
  standIn,
  startLive,
} from './fixtures/stand-in';
import type { DockPreparedNotes, LiveList, Segment } from '../src/lib/types';

const DARK_FOCUS_RING = 'rgb(235, 180, 91)'; // --companion-focus (#ebb45b)
const LIGHT_FOCUS_RING = 'rgb(135, 85, 0)'; // --focus (#875500)

const preparedNotes: DockPreparedNotes = {
  sessionMode: 'interview',
  focus: ['Queue trade-off', 'Rollback guard'],
  notes:
    'Fictional example: bounded worker queue cut p99 timeout errors by 64%.',
  priorNotes: [
    {
      provider: 'granola',
      sourceId: 'g-fictional-kb-1',
      title: 'Billing queue retro',
      sourceDate: '2026-11-04',
      excerpt: 'Dry-run replay cap prevented duplicate invoices.',
      revision: 2,
    },
  ],
};

const liveList: LiveList = {
  phase: 'updated',
  updatedAtMs: 130_000,
  sections: ['action', 'topic'],
  items: [
    {
      id: 'kb-l1',
      section: 'action',
      text: 'Book the fictional potting benches',
      owner: 'You',
      you: true,
      due: 'Friday',
      state: 'open',
      addedAtMs: 120_000,
      changedAtMs: 120_000,
      citations: [],
    },
    {
      id: 'kb-l2',
      section: 'topic',
      text: 'Seed swap schedule',
      current: true,
      state: 'open',
      addedAtMs: 125_000,
      changedAtMs: 125_000,
      citations: [],
    },
  ],
};

const transcriptLines: Segment[] = [
  {
    id: 'kb-t1',
    atMs: 5_000,
    speaker: 'Speaker 1',
    text: 'Fictional: shall we confirm the seed swap date?',
  },
  {
    id: 'kb-t2',
    atMs: 12_000,
    speaker: 'You',
    text: 'Friday afternoon works for the fictional orchard team.',
  },
];

const tabKey = (browserName: string) =>
  browserName === 'webkit' ? 'Alt+Tab' : 'Tab';
const shiftTabKey = (browserName: string) =>
  browserName === 'webkit' ? 'Alt+Shift+Tab' : 'Shift+Tab';

async function openLiveDock(page: Page, height = 76) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height });
  await standIn(page, '/?window=cue&live');
  await startLive(page);
  await page.evaluate(
    ([prepared, list, transcript]) =>
      window.liveTest.publish({
        transcription: { provider: 'Deepgram' },
        model: 'on',
        preparedNotes: prepared,
        liveList: list,
        elapsedMs: 150_000,
        transcript,
      } as never),
    [preparedNotes, liveList, transcriptLines] as const,
  );
  return page.locator('header.companion-bar');
}

async function expectFocusRing(
  locator: Locator,
  expectedColor: string,
  expectedOffset?: string,
) {
  await expect(locator).toBeFocused();
  const ring = await locator.evaluate((el) => {
    const style = getComputedStyle(el);
    return {
      style: style.outlineStyle,
      width: parseFloat(style.outlineWidth),
      color: style.outlineColor,
      offset: style.outlineOffset,
    };
  });
  expect(ring.style).toBe('solid');
  expect(ring.width).toBeGreaterThanOrEqual(3);
  expect(ring.color).toBe(expectedColor);
  if (expectedOffset !== undefined) {
    expect(ring.offset).toBe(expectedOffset);
  }
}

test('compact 320x76 unavailable bar stays unchanged with no buttons', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height: 76 });
  await standIn(page, '/?window=cue');
  await expect(
    page.getByText(
      'Start a live session in your notebook, or check your microphone in Settings.',
    ),
  ).toBeVisible();
  await expect(page.getByRole('button')).toHaveCount(0);
  const fits = await page.evaluate(() => ({
    width: document.documentElement.scrollWidth <= innerWidth,
    height: document.querySelector('main')!.scrollHeight <= innerHeight,
  }));
  expect(fits).toEqual({ width: true, height: true });
});

test('every dock bar button is reachable by Tab and Shift+Tab with Direction C focus rings, accurate ARIA, and no Stop button', async ({
  page,
  browserName,
}) => {
  const bar = await openLiveDock(page, 76);

  // Never add a Stop button to the live dock bar.
  await expect(bar.getByRole('button', { name: /stop/i })).toHaveCount(0);

  const expectedNames = [
    'Pause cues',
    'Prepared notes',
    'Live list, 2 new items',
    'Live transcript, 2 lines',
    'Transcript and Ask',
    'Hide companion',
  ];
  await expect(bar.locator('.companion-control')).toHaveCount(
    expectedNames.length,
  );

  // Start from body: the status area comes first, as it takes a press to
  // show its words; then Tab forward across all six dock controls.
  await page.mouse.click(1, 1);
  await page.keyboard.press(tabKey(browserName));
  await expect(
    bar.getByRole('button', { name: 'Status in words', exact: true }),
  ).toBeFocused();
  for (const name of expectedNames) {
    await page.keyboard.press(tabKey(browserName));
    const btn = bar.getByRole('button', { name, exact: true });
    await expectFocusRing(btn, DARK_FOCUS_RING);
    await expect(btn).toHaveAttribute('type', 'button');
    await expect(btn).not.toHaveAttribute('aria-pressed');
  }

  // Shift+Tab walks cleanly back in reverse order.
  for (const name of [...expectedNames].slice(0, -1).reverse()) {
    await page.keyboard.press(shiftTabKey(browserName));
    const btn = bar.getByRole('button', { name, exact: true });
    await expectFocusRing(btn, DARK_FOCUS_RING);
  }

  // Peek toggles advertise aria-expanded="false" while closed.
  for (const name of [
    'Prepared notes',
    'Live list, 2 new items',
    'Live transcript, 2 lines',
  ]) {
    const toggle = bar.getByRole('button', { name, exact: true });
    await expect(toggle).toHaveAttribute('aria-expanded', 'false');
    await expect(toggle).not.toHaveAttribute('aria-controls');
  }

  // Pause cues activates with Enter and resumes with Space, updating its name
  // without aria-pressed.
  const pause = bar.getByRole('button', { name: 'Pause cues', exact: true });
  await expect(pause).toBeFocused();
  await page.keyboard.press('Enter');
  const resume = bar.getByRole('button', { name: 'Resume cues', exact: true });
  await expect(resume).toBeVisible();
  await expect(resume).not.toHaveAttribute('aria-pressed');
  await expectFocusRing(resume, DARK_FOCUS_RING);

  await page.keyboard.press('Space');
  await expect(pause).toBeVisible();
  await expect(pause).not.toHaveAttribute('aria-pressed');
  await expectFocusRing(pause, DARK_FOCUS_RING);
});

test('Live transcript, Live list, and Prepared notes peeks open via Enter/Space, show Direction C light-surface focus rings, and close on Escape with focus return', async ({
  page,
  browserName,
}) => {
  const bar = await openLiveDock(page, 232);

  // 1. Prepared notes peek: open via Enter, Escape from dock button closes and
  // keeps focus on triggering button; re-open via Space, Tab inside, Escape
  // from inside closes and returns focus to triggering button.
  const notesToggle = bar.getByRole('button', {
    name: 'Prepared notes',
    exact: true,
  });
  await notesToggle.focus();
  await page.keyboard.press('Enter');
  const notesPeek = page.getByRole('region', {
    name: 'Prepared notes',
    exact: true,
  });
  await expect(notesPeek).toBeVisible();
  await expect(notesToggle).toHaveAttribute('aria-expanded', 'true');
  await expect(notesToggle).toHaveAttribute('aria-controls', 'dock-notes-peek');

  // Escape immediately while focus is still on the dock button closes the peek.
  await page.keyboard.press('Escape');
  await expect(notesPeek).toHaveCount(0);
  await expect(notesToggle).toHaveAttribute('aria-expanded', 'false');
  await expectFocusRing(notesToggle, DARK_FOCUS_RING);

  // Re-open with Space, Tab to Close, scroll region, and Details summary.
  await page.keyboard.press('Space');
  await expect(notesPeek).toBeVisible();
  const notesClose = notesPeek.getByRole('button', {
    name: 'Close prepared notes',
    exact: true,
  });
  await notesClose.focus();
  await page.keyboard.press(shiftTabKey(browserName));
  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(notesClose, LIGHT_FOCUS_RING, '-3px');

  await page.keyboard.press(tabKey(browserName));
  const notesScroll = notesPeek.locator('.dock-notes-peek-scroll');
  await expectFocusRing(notesScroll, LIGHT_FOCUS_RING, '-3px');

  await page.keyboard.press(tabKey(browserName));
  const notesSummary = notesPeek.locator('.dock-notes-peek-details > summary');
  await expectFocusRing(notesSummary, LIGHT_FOCUS_RING, '-3px');

  // Escape from inside the peek closes it and returns focus to Prepared notes.
  await page.keyboard.press('Escape');
  await expect(notesPeek).toHaveCount(0);
  await expect(notesToggle).toHaveAttribute('aria-expanded', 'false');
  await expectFocusRing(notesToggle, DARK_FOCUS_RING);

  // 2. Live list peek: open via Enter, Escape from dock button, re-open via
  // Space, Tab through header controls + items, toggle Expand via Enter,
  // Escape from inside returns focus to Live list toggle.
  const listToggle = bar.locator('.companion-list-toggle');
  await listToggle.focus();
  await page.keyboard.press('Enter');
  const listPeek = page.getByRole('region', { name: 'Live list' });
  await expect(listPeek).toBeVisible();
  await expect(listToggle).toHaveAttribute('aria-expanded', 'true');
  await expect(listToggle).toHaveAttribute(
    'aria-controls',
    'companion-list-peek',
  );

  await page.keyboard.press('Escape');
  await expect(listPeek).toHaveCount(0);
  await expect(listToggle).toHaveAttribute('aria-expanded', 'false');
  await expectFocusRing(listToggle, DARK_FOCUS_RING);

  await page.keyboard.press('Space');
  await expect(listPeek).toBeVisible();

  const listOpenNotebook = listPeek.getByRole('button', {
    name: 'Open in notebook',
    exact: true,
  });
  const listExpand = listPeek.getByRole('button', {
    name: 'Expand live list',
    exact: true,
  });
  const listClose = listPeek.getByRole('button', {
    name: 'Close live list',
    exact: true,
  });

  await listOpenNotebook.focus();
  await page.keyboard.press(shiftTabKey(browserName));
  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(listOpenNotebook, LIGHT_FOCUS_RING, '-3px');

  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(listExpand, LIGHT_FOCUS_RING, '-3px');
  await page.keyboard.press('Enter');
  const listCompact = listPeek.getByRole('button', {
    name: 'Compact live list',
    exact: true,
  });
  await expect(listCompact).toBeVisible();
  await expect(listCompact).not.toHaveAttribute('aria-pressed');
  await expectFocusRing(listCompact, LIGHT_FOCUS_RING, '-3px');

  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(listClose, LIGHT_FOCUS_RING, '-3px');

  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(
    listPeek.locator('.companion-list-scroll'),
    LIGHT_FOCUS_RING,
    '-3px',
  );

  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(
    listPeek.locator('.companion-list-row').first(),
    LIGHT_FOCUS_RING,
    '-3px',
  );

  await page.keyboard.press('Escape');
  await expect(listPeek).toHaveCount(0);
  await expect(listToggle).toHaveAttribute('aria-expanded', 'false');
  await expectFocusRing(listToggle, DARK_FOCUS_RING);

  // 3. Live transcript peek: open via Enter, Escape from dock button, re-open
  // via Space, Tab through controls, toggle Expand via Space, Close via Enter
  // returns focus to Live transcript toggle.
  const transcriptToggle = bar.getByRole('button', {
    name: 'Live transcript, 2 lines',
    exact: true,
  });
  await transcriptToggle.focus();
  await page.keyboard.press('Enter');
  const transcriptPeek = page.getByRole('region', { name: 'Live transcript' });
  await expect(transcriptPeek).toBeVisible();
  await expect(transcriptToggle).toHaveAttribute('aria-expanded', 'true');
  await expect(transcriptToggle).toHaveAttribute(
    'aria-controls',
    'companion-transcript-peek',
  );

  await page.keyboard.press('Escape');
  await expect(transcriptPeek).toHaveCount(0);
  await expect(transcriptToggle).toHaveAttribute('aria-expanded', 'false');
  await expectFocusRing(transcriptToggle, DARK_FOCUS_RING);

  await page.keyboard.press('Space');
  await expect(transcriptPeek).toBeVisible();

  const transcriptOpenNotebook = transcriptPeek.getByRole('button', {
    name: 'Open in notebook',
    exact: true,
  });
  const transcriptExpand = transcriptPeek.getByRole('button', {
    name: 'Expand transcript height',
    exact: true,
  });
  const transcriptClose = transcriptPeek.getByRole('button', {
    name: 'Close live transcript',
    exact: true,
  });

  await transcriptOpenNotebook.focus();
  await page.keyboard.press(shiftTabKey(browserName));
  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(transcriptOpenNotebook, LIGHT_FOCUS_RING, '-3px');

  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(transcriptExpand, LIGHT_FOCUS_RING, '-3px');
  await page.keyboard.press('Space');
  const transcriptCompact = transcriptPeek.getByRole('button', {
    name: 'Compact transcript height',
    exact: true,
  });
  await expect(transcriptCompact).toBeVisible();
  await expect(transcriptCompact).not.toHaveAttribute('aria-pressed');
  await expectFocusRing(transcriptCompact, LIGHT_FOCUS_RING, '-3px');

  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(transcriptClose, LIGHT_FOCUS_RING, '-3px');

  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(
    transcriptPeek.locator('.companion-transcript-scroll'),
    LIGHT_FOCUS_RING,
    '-3px',
  );

  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(
    transcriptPeek.getByRole('separator', {
      name: 'Resize live transcript height',
    }),
    LIGHT_FOCUS_RING,
    '-3px',
  );

  // Close via Escape from inside the peek returns focus to the toggle.
  await page.keyboard.press('Escape');
  await expect(transcriptPeek).toHaveCount(0);
  await expect(transcriptToggle).toHaveAttribute('aria-expanded', 'false');
  await expectFocusRing(transcriptToggle, DARK_FOCUS_RING);

  // Re-open and close via the Close button with Enter: focus returns to toggle.
  await page.keyboard.press('Enter');
  await expect(transcriptPeek).toBeVisible();
  await transcriptClose.focus();
  await page.keyboard.press('Enter');
  await expect(transcriptPeek).toHaveCount(0);
  await expectFocusRing(transcriptToggle, DARK_FOCUS_RING);
});

test('cue Hold and Dismiss are keyboard-reachable with Direction C focus rings, work via Enter and Space, and return focus to the dock bar on Dismiss', async ({
  page,
  browserName,
}) => {
  const bar = await openLiveDock(page, 232);

  await page.evaluate(
    ([line, question]) => window.liveTest.say(line, question),
    [firstLine, firstCue],
  );
  const card = page.getByRole('region', { name: 'Suggested question' });
  await expect(card).toBeVisible();

  // Tab from Hide companion (last bar button) into Hold, then Dismiss.
  const hide = bar.getByRole('button', {
    name: 'Hide companion',
    exact: true,
  });
  await hide.focus();
  await page.keyboard.press(tabKey(browserName));

  const hold = card.getByRole('button', { name: 'Hold', exact: true });
  await expectFocusRing(hold, LIGHT_FOCUS_RING, '-3px');
  await expect(hold).toHaveAttribute('type', 'button');
  await expect(hold.locator('.cue-hold')).toHaveCSS('opacity', '1');

  // Activate Hold with Enter: label updates to Held and focus stays on button.
  await page.keyboard.press('Enter');
  const held = card.getByRole('button', { name: 'Held', exact: true });
  await expect(held).toBeVisible();
  await expect(held).toHaveAttribute('aria-disabled', 'true');
  await expectFocusRing(held, LIGHT_FOCUS_RING, '-3px');

  // Tab to Dismiss and activate with Enter: card clears and focus returns to
  // the first enabled dock bar button.
  await page.keyboard.press(tabKey(browserName));
  const dismiss = card.getByRole('button', { name: 'Dismiss', exact: true });
  await expectFocusRing(dismiss, LIGHT_FOCUS_RING, '-3px');
  await expect(dismiss).toHaveAttribute('type', 'button');

  await page.keyboard.press('Enter');
  await expect(card).toHaveCount(0);
  await expect(
    bar.getByRole('button', { name: 'Pause cues', exact: true }),
  ).toBeFocused();

  // Verify Space also activates Hold and Dismiss on a second fictional cue.
  await page.evaluate(
    (next) => window.liveTest.setCue(next),
    cue({
      id: 'kb:second',
      kind: 'Open question',
      question: 'Which fictional room holds the afternoon review?',
    }),
  );
  await expect(card).toBeVisible();

  await hide.focus();
  await page.keyboard.press(tabKey(browserName));
  const secondHold = card.getByRole('button', { name: 'Hold', exact: true });
  await expectFocusRing(secondHold, LIGHT_FOCUS_RING, '-3px');
  await page.keyboard.press('Space');
  await expect(
    card.getByRole('button', { name: 'Held', exact: true }),
  ).toBeFocused();

  await page.keyboard.press(tabKey(browserName));
  await expectFocusRing(dismiss, LIGHT_FOCUS_RING, '-3px');
  await page.keyboard.press('Space');
  await expect(card).toHaveCount(0);
  await expect(
    bar.getByRole('button', { name: 'Pause cues', exact: true }),
  ).toBeFocused();
});
