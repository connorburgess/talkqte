import { expect, test, type Page } from '@playwright/test';
import type { MicrophoneSnapshot } from '../src/lib/microphone';

async function nativePage(page: Page, query = '') {
  await page.clock.install();
  await page.route(
    /\/\?(?:window=cue|delay-microphone|live|model|keys=).*|:\d+\/$/,
    async (route) => {
      if (route.request().resourceType() !== 'document')
        return route.continue();
      const response = await route.fetch();
      await route.fulfill({
        response,
        body: (await response.text()).replace(
          '/src/main.tsx',
          '/tests/fixtures/native-microphone.ts',
        ),
      });
    },
  );
  const sep = query ? '&' : '?';
  await page.goto(`/${query}${sep}keys=set`);
}
async function signal(page: Page, state: Partial<MicrophoneSnapshot>) {
  await page.evaluate((value) => window.microphoneTest.send(value), state);
}

test('browser preview never asks for microphone access or invents activity', async ({
  page,
}) => {
  await page.addInitScript(() => {
    navigator.mediaDevices.getUserMedia = () => {
      throw new Error('Browser microphone must not be requested');
    };
  });
  await page.goto('/');
  await expect(
    page.getByRole('region', { name: 'Microphone', exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Start microphone' }),
  ).toHaveCount(0);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await expect(panel).toContainText('Available in the macOS app');
  await expect(
    panel.getByRole('button', { name: 'Start microphone' }),
  ).toBeDisabled();
  await expect(panel).not.toContainText('Signal detected');
});

test('microphone requires explicit start and only native snapshots confirm activity and stop', async ({
  page,
}) => {
  await nativePage(page);
  await expect(
    page.getByRole('region', { name: 'Microphone', exact: true }),
  ).toHaveCount(0);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await expect(panel.getByRole('status')).toHaveText('Off');
  expect(await page.evaluate(() => window.microphoneTest.calls)).not.toContain(
    'start_microphone',
  );
  await panel.getByRole('button', { name: 'Start microphone' }).click();
  await expect(panel.getByRole('status')).toHaveText('Starting…');
  await expect(panel).not.toContainText('Signal detected');
  await signal(page, {
    status: 'listening',
    activity: 'active',
    message: null,
  });
  await expect(panel).toContainText('Signal detected');
  await expect(panel).toContainText(
    'Use Stop microphone here or in the companion. Hiding the companion leaves the check running.',
  );
  // Navigating back to Notebook keeps a compact active-mic bar with Stop reachable.
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await expect(panel.getByRole('status')).toHaveText('On');
  await expect(panel).toContainText('Signal detected');
  // Other notebook actions leave the check running; only Stop ends it.
  await page
    .getByRole('textbox', { name: 'Meeting notes', exact: true })
    .fill('Fictional mic-check note.');
  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  await expect(page.getByRole('dialog')).not.toContainText(/microphone/i);
  await page.keyboard.press('Escape');
  await expect(panel.getByRole('status')).toHaveText('On');
  expect(await page.evaluate(() => window.microphoneTest.calls)).not.toContain(
    'stop_microphone',
  );
  await panel.getByRole('button', { name: 'Stop microphone' }).click();
  await expect(panel.getByRole('status')).toHaveText('Stopping…');
  await expect(panel.getByRole('button')).toBeDisabled();
  await signal(page, { status: 'off', canStart: true });
  await expect(panel).toHaveCount(0);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  await expect(panel.getByRole('status')).toHaveText('Off');
  await expect(
    panel.getByRole('button', { name: 'Start microphone' }),
  ).toBeEnabled();
});

test('permission errors remain visible and retry waits for device cleanup', async ({
  page,
}) => {
  await nativePage(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await panel.getByRole('button', { name: 'Start microphone' }).click();
  await signal(page, {
    status: 'error',
    canStart: false,
    message: 'Check microphone permission in System Settings.',
  });
  await expect(panel.getByRole('alert')).toContainText('System Settings');
  await expect(panel.getByRole('button')).toBeDisabled();
  await signal(page, { status: 'error', canStart: true });
  await expect(
    panel.getByRole('button', { name: 'Start microphone' }),
  ).toBeEnabled();
  await page.waitForTimeout(650);
  await panel.getByRole('button', { name: 'Start microphone' }).click();
  await expect(panel.getByRole('status')).toHaveText('Starting…');
  await page.waitForTimeout(650);
  await panel.getByRole('button', { name: 'Stop microphone' }).click();
  await signal(page, { status: 'off', canStart: true, message: null });
  await expect(panel.getByRole('status')).toHaveText('Off');
});

test('a failed stop command never reports the microphone as off', async ({
  page,
}) => {
  await nativePage(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await expect(panel.getByRole('status')).toHaveText('Off');
  await signal(page, { status: 'listening', canStart: false });
  await page.evaluate(() => window.microphoneTest.rejectNextStop());
  await panel.getByRole('button', { name: 'Stop microphone' }).click();
  await expect(panel.getByRole('alert')).toContainText(
    'Try Stop microphone again',
  );
  await expect(panel.getByRole('status')).toHaveText('On');
  await expect(
    panel.getByRole('button', { name: 'Stop microphone' }),
  ).toBeEnabled();
  await page.waitForTimeout(650);
  await panel.getByRole('button', { name: 'Stop microphone' }).click();
  await expect(panel.getByRole('status')).toHaveText('Stopping…');
  await expect(panel.getByRole('alert')).toHaveCount(0);
});

test('a queued stop acknowledges the request without claiming native cleanup has started', async ({
  page,
}) => {
  await nativePage(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await panel.getByRole('button', { name: 'Start microphone' }).click();
  await page.evaluate(() => window.microphoneTest.holdNextStop());
  await page.waitForTimeout(650);
  await panel.getByRole('button', { name: 'Stop microphone' }).click();
  await expect(panel).toContainText('Stop requested… waiting for microphone.');
  await expect(panel.getByRole('status')).toHaveText('Starting…');
  await expect(panel.getByRole('button')).toBeDisabled();
  await page.evaluate(() => window.microphoneTest.releaseStop());
  await expect(panel.getByRole('status')).toHaveText('Stopping…');
  await expect(panel).not.toContainText('Stop requested…');
  await signal(page, { status: 'off', canStart: true, message: null });
  await expect(panel.getByRole('status')).toHaveText('Off');
});

test('a delayed check command leaves the replacement input running until a fresh Stop', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 76 });
  await nativePage(page, '?window=cue');
  await signal(page, { status: 'starting', canStart: false });
  await signal(page, { status: 'listening' });
  const stop = page.getByRole('button', { name: 'Stop microphone' });
  const status = page.getByRole('status');
  await page.evaluate(() => window.microphoneTest.holdNextStop());
  await stop.click();
  await expect(stop).toBeDisabled();

  // The device fails and the notebook starts a new check before delivery.
  await signal(page, { status: 'error', canStart: true });
  await signal(page, { status: 'starting', canStart: false });
  await signal(page, { status: 'listening', deviceName: 'Orchard headset' });
  await page.evaluate(() => window.microphoneTest.releaseStop());
  await expect(stop).toBeEnabled();
  await expect(status).toHaveText('On');
  await stop.focus();
  await page.keyboard.press('Enter');
  await expect(status).toHaveText('Stopping…');
});

test('a delayed initial snapshot and older events cannot overwrite the microphone state', async ({
  page,
}) => {
  await nativePage(page, '?delay-microphone');
  await expect(
    page.getByRole('region', { name: 'Microphone', exact: true }),
  ).toHaveCount(0);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await expect(panel.getByRole('status')).toHaveText(
    'Checking microphone status…',
  );
  await signal(page, {
    revision: 8,
    status: 'listening',
    activity: 'active',
    canStart: false,
  });
  await expect(panel.getByRole('status')).toHaveText('On');
  await page.evaluate(() =>
    window.microphoneTest.resolveSnapshot({
      revision: 0,
      status: 'off',
      activity: 'quiet',
      canStart: true,
      message: null,
      deviceName: null,
    }),
  );
  await expect(panel.getByRole('status')).toHaveText('On');
  await signal(page, { revision: 10, status: 'off', canStart: true });
  await signal(page, { revision: 9, status: 'listening', canStart: false });
  await expect(panel.getByRole('status')).toHaveText('Off');
});

test('compact companion can stop microphone activity without a session', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 76 });
  await nativePage(page, '?window=cue');
  for (const [state, label] of [
    [{ status: 'starting', canStart: false }, 'Starting…'],
    [{ status: 'error', canStart: false }, 'Releasing…'],
    [{ status: 'error', canStart: true }, 'Unavailable'],
    [{ status: 'listening', activity: 'quiet', canStart: false }, 'On'],
  ] as const) {
    await signal(page, state);
    await expect(page.getByRole('status')).toHaveText(label);
    expect(
      await page.locator('main').evaluate((element) => ({
        width: element.scrollWidth,
        height: element.scrollHeight,
      })),
    ).toEqual({ width: 320, height: 76 });
  }
  await signal(page, {
    status: 'listening',
    activity: 'active',
    canStart: false,
  });
  await expect(page.getByText('Mic only', { exact: true })).toBeVisible();
  for (const button of await page.getByRole('button').all()) {
    const bounds = await button.boundingBox();
    expect(bounds!.width).toBeGreaterThanOrEqual(44);
    expect(bounds!.height).toBeGreaterThanOrEqual(44);
  }
  expect(
    await page.locator('main').evaluate((element) => element.scrollHeight),
  ).toBeLessThanOrEqual(76);
  await page.getByRole('button', { name: 'Hide companion' }).click();
  await expect(
    page.getByRole('button', { name: 'Stop microphone' }),
  ).toHaveCount(0);
  expect(await page.evaluate(() => window.microphoneTest.calls)).not.toContain(
    'stop_microphone',
  );
  await page.evaluate(async () => {
    const path = '/src/lib/bridge.ts';
    const bridge = await import(path);
    await bridge.command('set_overlay', { enabled: true });
  });
  await expect(
    page.getByRole('button', { name: 'Stop microphone' }),
  ).toBeVisible();
  await page.evaluate(() => window.microphoneTest.holdNextStop());
  await page.getByRole('button', { name: 'Stop microphone' }).click();
  await expect(page.getByRole('status')).toHaveText('Stop requested…');
  expect(
    await page.locator('main').evaluate((element) => element.scrollHeight),
  ).toBeLessThanOrEqual(76);
  await page.evaluate(() => window.microphoneTest.releaseStop());
  await expect(
    page.getByRole('button', { name: 'Stop microphone' }),
  ).toBeDisabled();
  await expect(page.getByRole('status')).toContainText('Stopping');
  await signal(page, { status: 'off', canStart: true });
  await expect(
    page.getByRole('button', { name: 'Stop microphone' }),
  ).toHaveCount(0);
});

test('a live session is labelled live, has no end time, and cannot be exported', async ({
  page,
}) => {
  await nativePage(page, '?live');
  await page.getByRole('button', { name: 'Start live session' }).click();
  const strip = page.getByRole('region', { name: 'Session', exact: true });
  await expect(strip).toContainText('Live session in progress');
  await expect(strip).not.toContainText('/');
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await expect(panel).toContainText('sent to Deepgram for transcription');
  await expect(panel).not.toContainText(
    'Shows whether your microphone picks up sound',
  );
  await expect(
    page.getByRole('button', { name: 'Export Markdown…', exact: true }),
  ).toHaveCount(0);
  await page.evaluate(() =>
    window.liveTest.say(
      'Someone can take the first draft.',
      'Who will take the first draft?',
    ),
  );
  const question = page.getByRole('region', { name: 'Suggested question' });
  // Where it came from shows at once.
  await expect(question).toContainText('You could ask');
  await expect(question).toContainText('From this conversation');
  await expect(question.locator('blockquote')).toHaveText(
    '“Someone can take the first draft.”',
  );
  await expect(question).not.toContainText('demo');
  await expect(question).not.toContainText('fictional');
  await page.getByRole('tab', { name: /Transcript/ }).click();
  const transcript = page.getByRole('tabpanel');
  await expect(transcript).toContainText('Someone can take the first draft.');
  await page.getByRole('button', { name: 'Stop live session' }).click();
  await page.getByRole('button', { name: /^End (and save|meeting)$/ }).click();
  await expect(strip).toContainText('Live session ended');
  await expect(
    strip.getByRole('button', { name: 'Start live session' }),
  ).toBeVisible();
  expect(await page.evaluate(() => window.microphoneTest.calls)).toContain(
    'stop_capture',
  );
});

test('without live transcription, the notebook offers no live session and says why', async ({
  page,
}) => {
  await nativePage(page);
  await expect(page.getByRole('heading', { level: 1 })).toHaveText(
    'No session yet',
  );
  await expect(
    page.getByRole('button', { name: 'Start live session' }),
  ).toHaveCount(0);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(
    page.getByText('This build has no live transcription.'),
  ).toBeVisible();
});

test('live cues pause independently of the microphone and transcript', async ({
  page,
}) => {
  await nativePage(page, '?live');
  await page
    .getByRole('button', { name: 'Start live session', exact: true })
    .click();
  await page.evaluate(() =>
    window.liveTest.say(
      'Someone should send the checklist.',
      'Who will send the checklist?',
    ),
  );
  const question = page.getByRole('region', { name: 'Suggested question' });
  await expect(question).toBeVisible();
  await page.getByRole('button', { name: 'Pause cues', exact: true }).focus();
  await page.keyboard.press('Enter');
  const strip = page.getByRole('region', { name: 'Session', exact: true });
  await expect(strip).toContainText('Cues paused · session continues');
  await expect(strip).toContainText('Microphone and transcript continue');
  await expect(question).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Resume cues' })).toBeFocused();
  await expect(
    page.getByRole('region', { name: 'Microphone', exact: true }),
  ).toContainText('On');
  await page.evaluate(() =>
    window.liveTest.say('The garden gate is open.', 'A paused suggestion'),
  );
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await expect(page.getByRole('tabpanel')).toContainText(
    'The garden gate is open.',
  );
  await expect(strip).toContainText('0:02');
  await expect(question).toHaveCount(0);
  await page.getByRole('button', { name: 'Resume cues' }).click();
  await expect(strip).toContainText('Live session in progress');
  await expect(question).toHaveCount(0);
  expect(await page.evaluate(() => window.microphoneTest.calls)).not.toContain(
    'stop_live_session',
  );
  expect(await page.evaluate(() => window.microphoneTest.calls)).not.toContain(
    'stop_microphone',
  );
  await page.getByRole('button', { name: 'Pause cues' }).click();
  await page.getByRole('button', { name: 'Stop live session' }).click();
  await page.getByRole('button', { name: /^End (and save|meeting)$/ }).click();
  await expect(strip).toContainText('Live session ended');
  await expect(page.getByRole('button', { name: 'Resume cues' })).toHaveCount(
    0,
  );
});

test('a rejected cue pause stays live and narrow controls remain usable', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await nativePage(page, '?live');
  await page
    .getByRole('button', { name: 'Start live session', exact: true })
    .click();
  await page.evaluate(() => window.liveTest.rejectNextPause());
  await page.getByRole('button', { name: 'Pause cues' }).click();
  await expect(page.getByRole('alert')).toContainText(
    'Could not pause cues. Try again.',
  );
  await expect(page.getByRole('button', { name: 'Pause cues' })).toBeEnabled();
  await expect(page.getByRole('button', { name: 'Resume cues' })).toHaveCount(
    0,
  );
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await page.getByRole('button', { name: 'Pause cues' }).click();
  for (const name of ['Resume cues', 'Stop live session']) {
    const box = await page
      .getByRole('button', { name, exact: true })
      .boundingBox();
    expect(box!.x).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width).toBeLessThanOrEqual(390);
    expect(box!.height).toBeGreaterThanOrEqual(44);
  }
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth),
  ).toBeLessThanOrEqual(390);
});

test('the compact companion can pause cues without hiding microphone state, and offers no Stop', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 76 });
  await nativePage(page, '?window=cue&live');
  await page.evaluate(() => window.liveTest.start());
  await page.getByRole('button', { name: 'Pause cues', exact: true }).click();
  await expect(page.getByText('Cues off', { exact: true })).toBeVisible();
  await expect(page.getByRole('status')).toHaveText('Mic still on');
  for (const name of ['Resume cues', 'Hide companion']) {
    const box = await page
      .getByRole('button', { name, exact: true })
      .boundingBox();
    expect(box!.x).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width).toBeLessThanOrEqual(320);
    expect(box!.height).toBeGreaterThanOrEqual(44);
  }
  // "Cues off" is not cut short, and the dot still shows the microphone on.
  expect(
    await page
      .locator('.companion-title')
      .evaluate((el) => el.scrollWidth <= el.clientWidth),
  ).toBe(true);
  await expect(
    page.getByRole('img', { name: /Signal detected|Quiet input/ }),
  ).toBeVisible();
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await page.getByRole('button', { name: 'Resume cues' }).click();
  await expect(page.getByRole('status')).toHaveText(
    'Mic on · not transcribing yet',
  );
  // Nothing in the dock ends the session.
  await expect(page.getByRole('button', { name: /Stop|End/ })).toHaveCount(0);
  expect(await page.evaluate(() => window.microphoneTest.calls)).not.toContain(
    'stop_live_session',
  );
});

test('the companion labels a live session, and only the notebook can end it', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 76 });
  await nativePage(page, '?window=cue&live');
  await page.evaluate(() => window.liveTest.start());
  // Capture shows as the microphone glyph's dot; its words stay for
  // assistive technology.
  await expect(
    page.getByRole('img', { name: /Signal detected|Quiet input/ }),
  ).toBeVisible();
  await expect(page.getByRole('status')).toHaveText(
    'Mic on · not transcribing yet',
  );
  await expect(
    page.getByRole('button', { name: 'Stop microphone' }),
  ).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Stop|End/ })).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Transcript and Ask', exact: true }),
  ).toHaveAttribute(
    'title',
    'Open the notebook: transcript, Ask, and Stop live session',
  );
});

test('your name is applied when you leave the field, and a rejected name explains why', async ({
  page,
}) => {
  await nativePage(page, '?live');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Cues & companion', exact: true })
    .click();
  const name = page.getByRole('textbox', { name: 'Name' });
  // Wide and comfortably sized for desktop reading and editing.
  const box = (await name.boundingBox())!;
  expect(box.width).toBeGreaterThanOrEqual(160);
  expect(box.height).toBeGreaterThanOrEqual(32);
  await name.fill('  Sam ');
  await name.press('Enter');
  await expect(name).toHaveValue('Sam');
  await expect(name).toBeFocused();
  await name.fill('Sam <b>');
  await name.press('Enter');
  await expect(page.getByRole('alert')).toContainText(
    'Use letters, spaces, apostrophes, or hyphens',
  );
  // The field shows the name still in effect, not the rejected one.
  await expect(name).toHaveValue('Sam');
});

test('input label follows ordered capture state through stop, failure and explicit restart', async ({
  page,
}) => {
  await nativePage(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await expect(panel).not.toContainText('Input:');
  const help = panel.locator('summary', { hasText: 'Change microphone' });
  await help.focus();
  await page.keyboard.press('Enter');
  await expect(panel).toContainText('wait for Off');
  expect(await page.evaluate(() => window.microphoneTest.calls)).not.toContain(
    'start_microphone',
  );
  await page.keyboard.press('Enter');
  await panel.getByRole('button', { name: 'Start microphone' }).click();
  await expect(panel).not.toContainText('Input:');
  await signal(page, {
    revision: 10,
    status: 'listening',
    deviceName: 'Garden USB microphone',
  });
  await expect(panel).toContainText('Input: Garden USB microphone');
  await page.waitForTimeout(650);
  await panel.getByRole('button', { name: 'Stop microphone' }).click();
  await expect(panel).toContainText('Releasing input: Garden USB microphone');
  await signal(page, {
    revision: 12,
    status: 'off',
    canStart: true,
    deviceName: null,
  });
  await signal(page, {
    revision: 11,
    status: 'listening',
    deviceName: 'Garden USB microphone',
  });
  await expect(panel).not.toContainText('Garden USB microphone');
  await page.waitForTimeout(650);
  await panel.getByRole('button', { name: 'Start microphone' }).click();
  await signal(page, { status: 'listening', deviceName: 'Orchard headset' });
  await expect(panel).toContainText('Input: Orchard headset');
  await signal(page, {
    status: 'error',
    deviceName: null,
    canStart: false,
    message: 'The microphone stopped delivering audio.',
  });
  await expect(panel).not.toContainText('Orchard headset');
  await expect(panel.getByRole('alert')).toContainText(
    'stopped delivering audio',
  );
  await expect(panel.getByRole('button')).toBeDisabled();
});

test('live input name and change instructions remain reachable in Settings without changing capture', async ({
  page,
}) => {
  await nativePage(page, '?live');
  await page.getByRole('button', { name: 'Start live session' }).click();
  await signal(page, {
    status: 'listening',
    deviceName: 'Garden USB microphone',
  });
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await expect(panel).toContainText('Input: Garden USB microphone');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(panel).toContainText('Input: Garden USB microphone');
  const changeMic = panel.locator('summary', { hasText: 'Change microphone' });
  await changeMic.focus();
  await page.keyboard.press('Enter');
  await expect(panel).toContainText('System Settings → Sound → Input');
  await expect(
    panel.getByRole('button', { name: 'Stop live session' }),
  ).toBeEnabled();
  await expect(changeMic).toBeFocused();
  expect(await page.evaluate(() => window.microphoneTest.calls)).not.toContain(
    'stop_microphone',
  );
});

test('unknown and long input names do not hide narrow-window controls', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await nativePage(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  await signal(page, { status: 'listening', deviceName: null });
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await expect(panel).toContainText('Input: name unavailable');
  await signal(page, { deviceName: 'Fictional'.repeat(13) });
  await panel.locator('summary').click();
  await expect(panel).toContainText('wait for Off');
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth),
  ).toBeLessThanOrEqual(390);
  // Compact indicator on Notebook also fits narrow viewports and keeps Stop reachable.
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth),
  ).toBeLessThanOrEqual(390);
  const stop = panel.getByRole('button', { name: 'Stop microphone' });
  await stop.scrollIntoViewIfNeeded();
  await stop.focus();
  await page.keyboard.press('Enter');
  await expect(panel.getByRole('status')).toHaveText('Stopping…');
});

test('Settings Capture & prompts shows the read-only default input device when idle, refreshes on focus, and falls back to System default', async ({
  page,
}) => {
  await nativePage(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  const panel = page.getByRole('region', { name: 'Microphone', exact: true });
  await expect(panel).toContainText('Input device: Studio USB microphone');
  expect(await page.evaluate(() => window.microphoneTest.calls)).not.toContain(
    'start_microphone',
  );

  // Changing the OS default and returning focus refreshes the displayed name.
  await page.evaluate(() => {
    window.microphoneTest.setDefaultInputDevice('Orchard USB Headset');
    window.dispatchEvent(new Event('focus'));
  });
  await expect(panel).toContainText('Input device: Orchard USB Headset');

  // An unavailable or empty default falls back cleanly to System default.
  await page.evaluate(() => {
    window.microphoneTest.setDefaultInputDevice(null);
    window.dispatchEvent(new Event('focus'));
  });
  await expect(panel).toContainText('Input device: System default');
});
