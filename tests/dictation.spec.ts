import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { standIn, startLive } from './fixtures/stand-in';

async function openNotebook(page: Page, query = '/?live&keys=set') {
  await standIn(page, query);
  await expect(
    page.getByRole('heading', { name: 'Ready for a meeting', level: 1 }),
  ).toBeVisible();
}

async function axeViolations(page: Page) {
  const result = await new AxeBuilder({ page })
    .withTags([
      'wcag2a',
      'wcag2aa',
      'wcag21a',
      'wcag21aa',
      'wcag22aa',
      'best-practice',
    ])
    .disableRules(['color-contrast'])
    .analyze();
  return result.violations.map(
    (v) => `${v.id}: ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`,
  );
}

test('browser preview disables dictation buttons cleanly', async ({ page }) => {
  await page.goto('/');
  const noteBtn = page.getByRole('button', { name: 'Dictate note' });
  await expect(noteBtn).toBeDisabled();
  await expect(noteBtn).toHaveAttribute('aria-pressed', 'false');
  await expect(noteBtn).toHaveAttribute(
    'title',
    'Dictation is available in the desktop app.',
  );

  await page.locator('.focus-disclosure > summary').press('Enter');
  const focusBtn = page.getByRole('button', { name: 'Dictate focus' });
  await expect(focusBtn).toBeDisabled();
  await expect(focusBtn).toHaveAttribute('aria-pressed', 'false');
});

test('dictating into Notes shows listening state, appends text without clobbering, and stops cleanly', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await openNotebook(page);

  const notes = page.getByRole('textbox', {
    name: 'Meeting notes',
    exact: true,
  });
  await notes.fill('Bring the ladder.');

  const dictateBtn = page.getByRole('button', { name: 'Dictate note' });
  await expect(dictateBtn).toBeEnabled();
  await expect(dictateBtn).toHaveAttribute('aria-pressed', 'false');
  expect(await axeViolations(page), 'idle notebook').toEqual([]);

  await dictateBtn.click();

  const stopBtn = page.getByRole('button', { name: 'Stop dictating' });
  await expect(stopBtn).toBeVisible();
  await expect(stopBtn).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('#notes-panel').getByRole('status')).toContainText(
    'Listening… Speak to dictate.',
  );

  // Confirm uniform borders on the active listening button (no one-sided border).
  const borders = await stopBtn.evaluate((el) => {
    const cs = getComputedStyle(el);
    return {
      top: cs.borderTopWidth,
      right: cs.borderRightWidth,
      bottom: cs.borderBottomWidth,
      left: cs.borderLeftWidth,
    };
  });
  expect(borders.top).toBe(borders.left);
  expect(borders.right).toBe(borders.left);
  expect(borders.bottom).toBe(borders.left);

  // Focus dictation button is disabled while dictating Notes.
  await page.locator('.focus-disclosure > summary').press('Enter');
  const focusBtn = page.getByRole('button', { name: 'Dictate focus' });
  await expect(focusBtn).toBeDisabled();
  await expect(focusBtn).toHaveAttribute(
    'title',
    'Stop dictating before switching fields.',
  );

  expect(await axeViolations(page), 'listening notes').toEqual([]);

  await page.evaluate(async () => {
    await window.dictationTest.deliverText(
      'notes',
      'Check the greenhouse key with Priya.',
    );
    await window.dictationTest.deliverText('notes', 'Confirm Friday handover.');
  });

  await expect(notes).toHaveValue(
    'Bring the ladder. Check the greenhouse key with Priya. Confirm Friday handover.',
  );

  await stopBtn.click();
  await expect(
    page.getByRole('button', { name: 'Dictate note' }),
  ).toHaveAttribute('aria-pressed', 'false');
  await expect(focusBtn).toBeEnabled();
});

test('dictating into Focus appends cleanly and saves on stop', async ({
  page,
}) => {
  await openNotebook(page);
  await page.locator('.focus-disclosure > summary').press('Enter');

  const focus = page.getByLabel('Focus · optional', { exact: true });
  await focus.fill('Confirm greenhouse');

  const focusBtn = page.getByRole('button', { name: 'Dictate focus' });
  await expect(focusBtn).toBeEnabled();
  await focusBtn.click();

  const stopBtn = page.getByRole('button', { name: 'Stop dictating' });
  await expect(stopBtn).toHaveAttribute('aria-pressed', 'true');
  await expect(
    page.getByRole('button', { name: 'Dictate note' }),
  ).toBeDisabled();

  await page.evaluate(async () => {
    await window.dictationTest.deliverText('focus', 'key handover with Priya');
  });
  await expect(focus).toHaveValue('Confirm greenhouse key handover with Priya');

  await stopBtn.click();
  await expect(
    page.getByRole('button', { name: 'Dictate focus' }),
  ).toHaveAttribute('aria-pressed', 'false');
  await expect
    .poll(() => page.evaluate(() => window.focusTest.current()))
    .toEqual(['Confirm greenhouse key handover with Priya']);
});

test('dictation is disabled during a live session and during microphone monitoring', async ({
  page,
}) => {
  await openNotebook(page);
  await page.locator('.focus-disclosure > summary').press('Enter');

  const noteBtn = page.getByRole('button', { name: 'Dictate note' });
  const focusBtn = page.getByRole('button', { name: 'Dictate focus' });

  // Active microphone check (started from Settings) disables dictation on Notebook.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  await page.getByRole('button', { name: 'Start microphone' }).click();
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  if (!(await focusBtn.isVisible())) {
    await page.locator('.focus-disclosure > summary').press('Enter');
  }
  await expect(noteBtn).toBeDisabled();
  await expect(noteBtn).toHaveAttribute(
    'title',
    'Stop the microphone check before dictating.',
  );
  await expect(focusBtn).toBeDisabled();
  await expect(focusBtn).toHaveAttribute(
    'title',
    'Stop the microphone check before dictating.',
  );

  // Release microphone check from Notebook's active-mic bar.
  await page.getByRole('button', { name: 'Stop microphone' }).click();
  await page.evaluate(() =>
    window.microphoneTest.send({ status: 'off', canStart: true }),
  );
  await expect(noteBtn).toBeEnabled();
  await expect(focusBtn).toBeEnabled();

  // Active live session disables dictation.
  await startLive(page);
  await expect(noteBtn).toBeDisabled();
  await expect(noteBtn).toHaveAttribute(
    'title',
    'Stop the live session before dictating.',
  );
  await expect(focusBtn).toBeDisabled();
  await expect(focusBtn).toHaveAttribute(
    'title',
    'Stop the live session before dictating.',
  );
});

const startButton = (page: Page) =>
  page.getByRole('button', { name: 'Start live session', exact: true });
const stopDictating = (page: Page) =>
  page.getByRole('button', { name: 'Stop dictating' });
const field = (page: Page, target: 'notes' | 'focus') =>
  page.locator(`#meeting-${target}`);
const running = (page: Page) =>
  expect(
    page.getByRole('button', { name: 'Stop live session', exact: true }),
  ).toBeEnabled();
async function dictateInto(page: Page, target: 'notes' | 'focus') {
  await openNotebook(page);
  await page.locator('.focus-disclosure > summary').press('Enter');
  await field(page, target).fill('Confirm greenhouse');
  await page
    .getByRole('button', {
      name: target === 'notes' ? 'Dictate note' : 'Dictate focus',
    })
    .click();
  await expect(stopDictating(page)).toBeVisible();
}

for (const reason of [
  'The application changed. Review it again.',
  'A live session is already running.',
  'The fictional key could not be read.',
]) {
  test(`a Start refused with “${reason}” leaves dictation listening`, async ({
    page,
  }) => {
    await dictateInto(page, 'notes');
    await page.evaluate((why) => window.captureTest.failStart(why), reason);
    await startButton(page).click();
    await expect(page.getByRole('alert')).toContainText(reason);
    await expect(stopDictating(page)).toBeVisible();
    await page.evaluate(() =>
      window.dictationTest.deliverText('notes', 'key handover'),
    );
    await expect(field(page, 'notes')).toHaveValue(
      'Confirm greenhouse key handover',
    );
    expect(
      await page.evaluate(() => ({
        commands: window.dictationTest.calls().map((call) => call.command),
        starts: window.captureTest.liveStarts.length,
      })),
    ).toEqual({ commands: ['start_note_dictation'], starts: 0 });
  });
}

for (const target of ['notes', 'focus'] as const) {
  test(`an admitted Start saves the last words in ${target} once, before the session begins`, async ({
    page,
  }) => {
    await dictateInto(page, target);
    await page.evaluate(() => window.dictationTest.lastWords('key handover'));
    await startButton(page).click();
    await running(page);
    const all = 'Confirm greenhouse key handover';
    await expect(field(page, target)).toHaveValue(all);
    expect(
      await page.evaluate(() => window.dictationTest.startedFrom()),
    ).toEqual([
      target === 'notes'
        ? { notes: all, focus: [] }
        : { notes: '', focus: [all] },
    ]);
    expect(
      await page.evaluate(() => ({
        checks: window.dictationTest.startChecks(),
        starts: window.captureTest.liveStarts.length,
      })),
    ).toEqual({ checks: 1, starts: 1 });
  });

  test(`dictated ${target} words deleted before Start stay deleted`, async ({
    page,
  }) => {
    await dictateInto(page, target);
    await page.evaluate(
      (into) => window.dictationTest.deliverText(into, 'key handover'),
      target,
    );
    await stopDictating(page).click();
    await expect(stopDictating(page)).toHaveCount(0);
    await field(page, target).fill('');
    await startButton(page).click();
    await running(page);
    expect(
      await page.evaluate(() => window.dictationTest.startedFrom()),
    ).toEqual([{ notes: '', focus: [] }]);
    // Nothing was listening, so there was nothing to ask about first.
    expect(await page.evaluate(() => window.dictationTest.startChecks())).toBe(
      0,
    );
  });
}

test('Start waits for a dictation the person already stopped, with the cursor back in Focus', async ({
  page,
}) => {
  await dictateInto(page, 'focus');
  await page.evaluate(() => {
    window.dictationTest.lastWords('key handover');
    window.dictationTest.holdStop();
  });
  await stopDictating(page).click();
  await startButton(page).click();
  await field(page, 'focus').click();
  await expect
    .poll(() => page.evaluate(() => window.dictationTest.startChecks()))
    .toBe(1);
  expect(await page.evaluate(() => window.captureTest.liveStarts)).toEqual([]);
  await page.evaluate(() => window.dictationTest.releaseStop());
  await running(page);
  expect(await page.evaluate(() => window.dictationTest.startedFrom())).toEqual(
    [{ notes: '', focus: ['Confirm greenhouse key handover'] }],
  );
});

test('a Start refused after it was asked about still keeps the last words', async ({
  page,
}) => {
  await dictateInto(page, 'notes');
  await page.evaluate(() => {
    window.dictationTest.lastWords('key handover');
    window.dictationTest.holdStop();
  });
  await startButton(page).click();
  await expect
    .poll(() => page.evaluate(() => window.dictationTest.state().status))
    .toBe('stopping');
  await page.evaluate(() => {
    window.captureTest.failStart('A live session is already running.');
    window.dictationTest.releaseStop();
  });
  await expect(page.getByRole('alert')).toContainText('already running');
  await expect(stopDictating(page)).toHaveCount(0);
  await expect(field(page, 'notes')).toHaveValue(
    'Confirm greenhouse key handover',
  );
});

test('Resume asks before it ends dictation, as Start does', async ({
  page,
}) => {
  await openNotebook(page);
  await startLive(page);
  await page.evaluate(async () => {
    await window.liveTest.publish({
      status: 'ended',
      elapsedMs: 600_000,
      cue: null,
      transcript: [
        { id: 't1-0-0', atMs: 5_000, speaker: 'You', text: 'Fictional line.' },
      ],
    });
    await window.microphoneTest.send({ status: 'off', canStart: true });
  });
  await page.getByRole('button', { name: 'Dictate note' }).click();
  await expect(stopDictating(page)).toBeVisible();
  await page.evaluate(() => {
    window.dictationTest.lastWords('Bring the ladder.');
    window.captureTest.failStart('The meeting changed.');
  });
  const resume = page.getByRole('button', { name: 'Resume this meeting' });
  await resume.click();
  await expect(page.getByRole('alert')).toContainText('The meeting changed.');
  await expect(stopDictating(page)).toBeVisible();
  expect(await page.evaluate(() => window.captureTest.resumes)).toEqual([]);

  await resume.click();
  await running(page);
  expect(await page.evaluate(() => window.captureTest.resumes)).toHaveLength(1);
  expect(
    (await page.evaluate(() => window.dictationTest.startedFrom())).at(-1)
      ?.notes,
  ).toBe('Bring the ladder.');
});

const cancelStart = (page: Page) =>
  page.getByRole('button', { name: 'Cancel start', exact: true });

for (const name of ['Start live session', 'Resume this meeting']) {
  const begin = (page: Page) => page.getByRole('button', { name, exact: true });
  /** Dictating into Notes, with this test's start or resume on offer. */
  async function dictating(page: Page) {
    await openNotebook(page);
    if (name === 'Resume this meeting') {
      await startLive(page);
      await page.evaluate(async () => {
        await window.liveTest.publish({
          status: 'ended',
          elapsedMs: 600_000,
          cue: null,
          transcript: [
            { id: 't1-0-0', atMs: 5_000, speaker: 'You', text: 'Fictional.' },
          ],
        });
        await window.microphoneTest.send({ status: 'off', canStart: true });
      });
    }
    await page.getByRole('button', { name: 'Dictate note' }).click();
    await expect(stopDictating(page)).toBeVisible();
    await page.evaluate(() =>
      window.dictationTest.lastWords('Bring the ladder.'),
    );
    return sent(page);
  }
  const sent = (page: Page) =>
    page.evaluate(
      () =>
        window.captureTest.liveStarts.length +
        window.captureTest.resumes.length,
    );
  /** Nothing began, nothing is reported as wrong, and it can begin again. */
  async function notStarted(page: Page, before: number) {
    await expect(begin(page)).toBeEnabled();
    expect(await sent(page)).toBe(before);
    await expect(page.getByRole('alert')).toHaveCount(0);
  }

  test(`${name}: Cancel while the question still shows as loading is not lost`, async ({
    page,
  }) => {
    const before = await dictating(page);
    await page.evaluate(() => {
      window.captureTest.holdStart();
      window.dictationTest.holdStop();
    });
    await begin(page).click();
    await expect(cancelStart(page)).toBeEnabled();
    // The question ends, and the window has not heard yet.
    await page.evaluate(() => {
      window.captureTest.holdStatus();
      window.captureTest.releaseStart();
    });
    await expect
      .poll(() => page.evaluate(() => window.dictationTest.state().status))
      .toBe('stopping');
    await cancelStart(page).click();
    await expect(
      page.getByRole('button', { name: 'Cancelling…' }),
    ).toBeDisabled();
    await page.evaluate(async () => {
      await window.captureTest.releaseStatus();
      window.dictationTest.releaseStop();
    });
    await notStarted(page, before);
    await expect(field(page, 'notes')).toHaveValue('Bring the ladder.');

    // Long enough after the last press there that this one is a new one.
    await page.waitForTimeout(650);
    await begin(page).click();
    await running(page);
    expect(await sent(page)).toBe(before + 1);
    expect(
      (await page.evaluate(() => window.dictationTest.startedFrom())).at(-1)
        ?.notes,
    ).toBe('Bring the ladder.');
  });

  test(`${name}: Cancel during the question leaves dictation listening`, async ({
    page,
  }) => {
    const before = await dictating(page);
    await page.evaluate(() => window.captureTest.holdStart());
    await begin(page).click();
    await cancelStart(page).click();
    await page.evaluate(() => window.captureTest.releaseStart());
    await notStarted(page, before);
    await expect(stopDictating(page)).toBeVisible();
  });

  test(`${name}: Cancel while the last words are being saved keeps them`, async ({
    page,
  }) => {
    const before = await dictating(page);
    await page.evaluate(() => window.captureTest.holdNotes());
    await begin(page).click();
    await expect(field(page, 'notes')).toHaveValue('Bring the ladder.');
    await expect(stopDictating(page)).toHaveCount(0);
    await cancelStart(page).click();
    await page.evaluate(() => window.captureTest.releaseNotes());
    await notStarted(page, before);
    // Long enough after the last press there that this one is a new one.
    await page.waitForTimeout(650);
    await begin(page).click();
    await running(page);
    expect(
      (await page.evaluate(() => window.dictationTest.startedFrom())).at(-1)
        ?.notes,
    ).toBe('Bring the ladder.');
  });

  test(`${name}: once sent, Cancel waits until the status shows that start`, async ({
    page,
  }) => {
    const before = await dictating(page);
    await page.evaluate(() => {
      window.captureTest.holdStart();
      window.dictationTest.holdStop();
    });
    await begin(page).click();
    await expect(cancelStart(page)).toBeEnabled();
    await page.evaluate(() => {
      window.captureTest.holdStatus();
      window.captureTest.releaseStart();
    });
    await expect
      .poll(() => page.evaluate(() => window.dictationTest.state().status))
      .toBe('stopping');
    await page.evaluate(() => {
      window.captureTest.holdStart();
      window.dictationTest.releaseStop();
    });
    await expect.poll(() => sent(page)).toBe(before + 1);
    await expect(cancelStart(page)).toBeDisabled();
    await page.evaluate(() => window.captureTest.releaseStatus());
    await cancelStart(page).click();
    await expect(
      page.getByRole('button', { name: 'Cancelling…' }),
    ).toBeDisabled();
    await page.evaluate(() => window.captureTest.releaseStart());
    await notStarted(page, before + 1);
  });
}

test('a dictation that never finishes stopping ends the Start with a plain message', async ({
  page,
}) => {
  await dictateInto(page, 'notes');
  await page.evaluate(() => window.dictationTest.holdStop());
  await startButton(page).click();
  await expect(page.getByRole('alert')).toContainText(
    'Dictation is still stopping. Wait a moment and try starting again.',
    { timeout: 10_000 },
  );
  expect(await page.evaluate(() => window.captureTest.liveStarts)).toEqual([]);
  await page.evaluate(() => window.dictationTest.releaseStop());
  await expect(stopDictating(page)).toHaveCount(0);
  await startButton(page).click();
  await running(page);
});

test('missing Deepgram key disables dictation with a plain explanation', async ({
  page,
}) => {
  // Only Anthropic key stored -> Deepgram key is missing.
  await standIn(page, '/?keys=anthropic');
  await expect(
    page.getByRole('heading', { name: 'No session yet', level: 1 }),
  ).toBeVisible();

  const noteBtn = page.getByRole('button', { name: 'Dictate note' });
  await expect(noteBtn).toBeDisabled();
  await expect(noteBtn).toHaveAttribute(
    'title',
    'Add your Deepgram API key in Settings to dictate.',
  );
  await expect(page.locator('#notes-dictation-hint')).toHaveText(
    'Add your Deepgram API key in Settings to dictate.',
  );

  await page.locator('.focus-disclosure > summary').press('Enter');
  const focusBtn = page.getByRole('button', { name: 'Dictate focus' });
  await expect(focusBtn).toBeDisabled();
  await expect(page.locator('#focus-dictation-hint')).toHaveText(
    'Add your Deepgram API key in Settings to dictate.',
  );
  expect(await axeViolations(page), 'missing key').toEqual([]);
});

test('switching away from Notes stops active dictation cleanly', async ({
  page,
}) => {
  await openNotebook(page);
  await page.getByRole('button', { name: 'Dictate note' }).click();
  await expect(
    page.getByRole('button', { name: 'Stop dictating' }),
  ).toBeVisible();

  await page.getByRole('tab', { name: /Transcript/ }).click();
  await expect
    .poll(() =>
      page.evaluate(() =>
        window.dictationTest.calls().map((call) => call.command),
      ),
    )
    .toEqual(['start_note_dictation', 'stop_note_dictation']);
});

test('dictation controls fit without horizontal overflow at 320px', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 844 });
  await openNotebook(page);
  await page.locator('.focus-disclosure > summary').press('Enter');
  await page.getByRole('button', { name: 'Dictate note' }).click();
  await expect(page.locator('#notes-panel').getByRole('status')).toContainText(
    'Listening… Speak to dictate.',
  );
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth),
  ).toBeLessThanOrEqual(320);
});
