// Settings by keyboard and by double click, with fictional data: where the
// focus is after a slow save, a removal or a question, what a held key and a
// second click do, and what is announced.
import { expect, test, type Locator, type Page } from '@playwright/test';
import { doubleClickInPlace, holdKey } from './fixtures/held-keys';
import { standIn } from './fixtures/stand-in';

type Slow = Window & {
  __TAURI_INTERNALS__: {
    invoke: (command: string, ...rest: unknown[]) => Promise<unknown>;
  };
  sent: string[];
};

/** Every command that changes something waits this long, as a slow disk, key
 * store or macOS dialog would make it, and is written down. */
async function slowWrites(page: Page, ms = 300) {
  await page.evaluate((wait) => {
    const app = window as unknown as Slow;
    const invoke = app.__TAURI_INTERNALS__.invoke;
    app.sent = [];
    app.__TAURI_INTERNALS__.invoke = async (command, ...rest) => {
      if (/^(set|check|test|remove|reset|delete|start|stop)_/.test(command)) {
        app.sent.push(command);
        await new Promise((resolve) => setTimeout(resolve, wait));
      }
      return invoke(command, ...rest);
    };
  }, ms);
}

const sent = (page: Page, command: string) =>
  page.evaluate(
    (name) =>
      (window as unknown as Slow).sent.filter((item) => item === name).length,
    command,
  );

async function openSection(page: Page, label: string) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: label, exact: true })
    .click();
}

async function openCalendars(page: Page) {
  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-direct-calendar.ts',
      ),
    });
  });
  await page.goto('/?dcMode=connected&live&keys=set');
  await page.waitForFunction(() => !!window.directCalendarTest);
  await openSection(page, 'Capture & prompts');
}

const box = (page: Page, name: string) =>
  page.getByRole('checkbox', { name, exact: true });
const toggle = (page: Page, name: string) =>
  page.getByRole('switch', { name, exact: true });
const button = (page: Page, name: string) =>
  page.getByRole('button', { name, exact: true });
const menu = (page: Page, name: string) =>
  page.getByLabel(name, { exact: true });

const controls: [string, string, (page: Page) => Locator, string?][] = [
  [
    'Providers & keys',
    'set_cue_provider',
    (page) => menu(page, 'Cue & notes provider'),
    'openai',
  ],
  [
    'Providers & keys',
    'check_permissions',
    (page) => page.locator('#permission-check-heading ~ button'),
  ],
  [
    'Cues & companion',
    'set_mention_cues',
    (page) => toggle(page, 'Mentioned you'),
  ],
  [
    'Cues & companion',
    'set_question_size',
    (page) => menu(page, 'Size'),
    'large',
  ],
  [
    'Cues & companion',
    'set_cue_running_list',
    (page) => box(page, 'Send a running list of earlier key lines'),
  ],
  [
    'Cues & companion',
    'set_cue_utterances',
    (page) => box(page, "Join each speaker's split lines"),
  ],
  [
    'Cues & companion',
    'set_live_list',
    (page) => box(page, 'Keep a quiet live list'),
  ],
  [
    'Cues & companion',
    'set_overlay',
    (page) => toggle(page, 'Show the companion'),
  ],
  [
    'Capture & prompts',
    'set_record_audio',
    (page) => toggle(page, 'Keep a local audio recording of each session'),
  ],
  [
    'Capture & prompts',
    'set_calendar_prompts',
    (page) => box(page, 'Use Apple Calendar for upcoming meetings'),
  ],
  [
    'Meetings & storage',
    'set_after_session_keep',
    (page) => menu(page, 'After a live session ends'),
    'ask',
  ],
  [
    'Privacy & setup',
    'set_check_for_updates_at_launch',
    (page) => box(page, 'Check for updates on launch'),
  ],
  [
    'Privacy & setup',
    'check_for_updates',
    (page) => page.locator('.update-actions button'),
  ],
];

for (const [section, command, find, value] of controls)
  test(`${command} gives the focus back when a slow save is done`, async ({
    page,
  }) => {
    await standIn(page, '/?live&keys=set');
    await slowWrites(page);
    await openSection(page, section);
    const control = find(page);
    await control.focus();
    if (value) await control.selectOption(value);
    else await page.keyboard.press('Space');
    await expect(control).toBeDisabled();
    await expect(control).toBeEnabled();
    await expect(control).toBeFocused();
    expect(await sent(page, command)).toBe(1);
  });

test('a slow save never pulls the focus back from where the person went', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await slowWrites(page);
  await openSection(page, 'Cues & companion');
  const companion = toggle(page, 'Show the companion');
  const name = menu(page, 'Name');

  await companion.focus();
  await page.keyboard.press('Space');
  await expect(companion).toBeDisabled();
  await name.focus();
  await expect(companion).toBeEnabled();
  await page.waitForTimeout(100);
  await expect(name).toBeFocused();

  // Clicking plain text is also going somewhere else.
  await companion.focus();
  await page.keyboard.press('Space');
  await expect(companion).toBeDisabled();
  await page.getByRole('heading', { name: 'Settings', level: 1 }).click();
  await expect(companion).toBeEnabled();
  await page.waitForTimeout(100);
  await expect(companion).not.toBeFocused();
});

test('testing and removing a key keep the focus in its row, and a held Enter saves once', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await slowWrites(page);
  await openSection(page, 'Providers & keys');
  const row = page.getByRole('form', { name: 'Deepgram', exact: true });
  await row.getByRole('button', { name: 'Configure Deepgram key' }).click();

  const check = row.getByRole('button', { name: 'Test key' });
  await check.focus();
  await page.keyboard.press('Enter');
  await expect(row.getByRole('status')).toHaveText(
    'Deepgram accepted the key.',
  );
  await expect(check).toBeFocused();

  const replace = row.getByRole('button', { name: 'Replace key' });
  await replace.focus();
  await page.keyboard.press('Enter');
  await expect(row.getByLabel('Replace Deepgram key')).toBeFocused();
  await page.keyboard.type('not a key');
  await row.getByRole('button', { name: 'Save key' }).focus();
  await page.keyboard.press('Enter');
  await expect(row.getByRole('alert')).toBeVisible();
  await expect(row.getByLabel('Replace Deepgram key')).toBeFocused();
  await page.keyboard.type('fictionalsecondkey0123456789abcdef');
  await holdKey(page);
  // Repeats would press Replace key, which takes the focus after a save.
  await expect(replace).toBeFocused();
  expect(await sent(page, 'set_provider_key')).toBe(2);

  const ask = row.getByRole('button', { name: 'Remove key…', exact: true });
  const keep = row.getByRole('button', { name: 'Keep key', exact: true });
  await ask.focus();
  await holdKey(page);
  await expect(keep).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(ask).toBeFocused();
  await page.waitForTimeout(650);
  await doubleClickInPlace(page, ask);
  await expect(keep).toBeFocused();
  expect(await sent(page, 'remove_provider_key')).toBe(0);
  await row.getByRole('button', { name: 'Remove key', exact: true }).focus();
  await page.keyboard.press('Enter');
  await expect(row.getByLabel('Deepgram API key')).toBeFocused();
  expect(await sent(page, 'remove_provider_key')).toBe(1);
});

test('Reset settings: one press asks once, a double click goes no further, and the focus comes back', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await slowWrites(page);
  await openSection(page, 'Privacy & setup');
  const ask = button(page, 'Reset settings…');
  const keep = button(page, 'Keep them');

  await ask.focus();
  await holdKey(page);
  await expect(keep).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(ask).toBeFocused();

  await page.waitForTimeout(650);
  await doubleClickInPlace(page, ask);
  await expect(keep).toBeFocused();

  await page.waitForTimeout(650);
  await button(page, 'Reset settings').focus();
  await page.keyboard.press('Enter');
  await expect(button(page, 'Reset settings')).toBeDisabled();
  await expect(ask).toBeFocused();
  expect(await sent(page, 'reset_settings')).toBe(1);
});

test('Delete all meetings moves the focus to Cancel, back when kept, and to the heading once deleted', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await page.evaluate(() =>
    window.historyTest.add({
      version: 1,
      title: 'Garden planning',
      startedAtMs: Date.UTC(2026, 10, 3, 9),
      durationMs: 60_000,
      sources: 'microphone',
      transcript: [{ atMs: 0, text: 'The seeds arrive on Friday.' }],
      notes: '',
      cues: [],
    } as never),
  );
  await slowWrites(page);
  await openSection(page, 'Meetings & storage');
  const section = page.getByRole('region', { name: 'Meetings' });
  const ask = section.getByRole('button', { name: 'Delete all meetings…' });
  const cancel = section.getByRole('button', { name: 'Cancel' });

  await ask.focus();
  await holdKey(page);
  await expect(cancel).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(ask).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(cancel).toBeFocused();
  await section
    .getByRole('button', { name: 'Delete all meetings', exact: true })
    .focus();
  await page.keyboard.press('Enter');
  await expect(
    section.getByRole('heading', { name: 'Meetings' }),
  ).toBeFocused();
  await expect(section.getByRole('status').last()).toHaveText(
    'All saved meetings deleted.',
  );
});

test('Disconnect moves the focus to Keep connected, back when kept, and to the heading once disconnected', async ({
  page,
}) => {
  await openCalendars(page);
  const account = page.locator('[data-account-provider="google"]').first();
  const ask = account.getByRole('button', { name: 'Disconnect…' });
  const keep = account.getByRole('button', { name: 'Keep connected' });
  await ask.focus();
  await page.keyboard.press('Enter');
  await expect(keep).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(ask).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(keep).toBeFocused();
  await account.getByRole('button', { name: 'Disconnect account' }).focus();
  await page.keyboard.press('Enter');
  await expect(
    page.getByRole('heading', { name: 'Connected calendars' }),
  ).toBeFocused();
});

test('Reset panel sizes leaves the focus on its setting', async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window, {
      standInSavedSettings: { panels: { sidebarWidth: 320, notesRatio: 0.6 } },
    });
  });
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Privacy & setup');
  await button(page, 'Reset panel sizes').focus();
  await page.keyboard.press('Enter');
  await expect(button(page, 'Reset panel sizes')).toBeDisabled();
  await expect(
    page.getByRole('heading', { name: 'Panel sizes' }),
  ).toBeFocused();
});

test('a double click on Start microphone starts it and leaves it on', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await slowWrites(page, 20);
  await openSection(page, 'Capture & prompts');
  await doubleClickInPlace(page, button(page, 'Start microphone'));
  await page.waitForTimeout(650);
  await expect(button(page, 'Stop microphone')).toBeEnabled();
  expect(await sent(page, 'stop_microphone')).toBe(0);
});

test('a double click in setup moves one step and never starts a session', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await slowWrites(page, 0);
  await openSection(page, 'Privacy & setup');
  await button(page, 'Set up TalkQTE again').click();
  for (const [next, heading] of [
    ['Next: Your keys', 'Connect your service keys'],
    ['Next: Permissions', 'What macOS will ask later'],
    ['Next: First session', 'How a live session starts and stops'],
  ]) {
    await page.waitForTimeout(650);
    // One place on screen for every step, as when the window is short.
    await page.addStyleTag({
      content: '.ob-foot { position: fixed; inset: auto 0 0; z-index: 9; }',
    });
    await doubleClickInPlace(page, button(page, next));
    await expect(page.getByRole('heading', { level: 1 })).toHaveText(heading);
  }
  await page.waitForTimeout(650);
  await expect(button(page, 'Start live session')).toBeVisible();
  expect(await sent(page, 'start_live_session')).toBe(0);
});

test('Check permissions announces the wait and then every result, in one place', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set&perm=refused');
  await slowWrites(page);
  await openSection(page, 'Providers & keys');
  const section = page.getByRole('region', { name: 'Permissions' });
  const status = section.getByRole('status');
  await expect(status).toHaveText('');
  await button(page, 'Check permissions').click();
  await expect(status).toHaveText(
    'macOS may show a dialog now. Nothing is recorded or sent.',
  );
  await expect(status).toContainText('Check finished. Deepgram key: Allowed.');
  await expect(status).toContainText('Anthropic key: Not allowed.');
  await expect(status).toContainText('Microphone: Denied.');
});

test('Settings says what its keys are used for, when lines stop, and what is written to disk', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Providers & keys');
  const keys = page.getByRole('region', { name: 'Your API keys' });
  // Ask, meeting notes and dictation use the keys outside a session too.
  await expect(keys).toContainText(
    'Used only in live sessions and when you press Test key, ask a question, generate meeting notes or dictate.',
  );
  await expect(keys).not.toContainText('Nothing is sent until');
  await keys.getByRole('button', { name: 'Configure Anthropic key' }).click();
  await expect(keys).toContainText(
    'Cues, live list, Ask and meeting notes. Billed by Anthropic per token.',
  );
  await expect(keys).toContainText(
    'Used from the next live session, question or meeting notes. Never falls back',
  );
  // Turning cues off does not stop the audio.
  await expect(page.locator('#live-transcription').locator('..')).toContainText(
    'Audio is sent until you stop; lines are not sent while cues are paused or off.',
  );

  await openSection(page, 'Meetings & storage');
  await expect(
    box(page, 'Auto-select relevant past meetings as prior context'),
  ).toHaveAccessibleDescription(
    'Up to 3 meetings that match your Focus and title, or else the newest. Notes only, never transcripts or archived meetings, and nothing is sent until you approve it.',
  );

  await openSection(page, 'Privacy & setup');
  const data = page.locator('#settings-privacy .setting').first();
  await data.getByText('Details').click();
  await expect(data).toContainText(
    'with an unencrypted recovery copy during a session unless Don’t save is chosen',
  );
  await expect(data).not.toContainText('stay in memory');
});

test('a missing key is asked for where the keys are, not “in Settings”', async ({
  page,
}) => {
  await standIn(page, '/?live-from-keys&keys=none');
  await openSection(page, 'Providers & keys');
  await expect(
    page.locator('#live-transcription').locator('..').getByRole('status'),
  ).toHaveText(
    'Add your Deepgram (transcription) and Anthropic (cues) API keys above to start a live session.',
  );
});

test('choosing a section does not move the other sections', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  await openSection(page, 'Providers & keys');
  const links = page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link');
  const places = () =>
    links.evaluateAll((nodes) =>
      nodes.map((node) => node.getBoundingClientRect().x),
    );
  const before = await places();
  // All six still share one row in the default window.
  expect([...before].sort((a, b) => a - b)).toEqual(before);
  await openSection(page, 'Meetings & storage');
  expect(await places()).toEqual(before);
});

for (const width of [390, 1320])
  test(`a refused switch says why in view, and its words turn it on, at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 640 });
    await standIn(page, '/?live&keys=set');
    await openSection(page, 'Capture & prompts');
    const recording = toggle(
      page,
      'Keep a local audio recording of each session',
    );
    const words = page.getByText(
      'Keep a local audio recording of each session',
      { exact: true },
    );
    await words.click();
    await expect(recording).toBeChecked();

    await page.evaluate(() => {
      const app = window as unknown as Slow;
      const invoke = app.__TAURI_INTERNALS__.invoke;
      app.__TAURI_INTERNALS__.invoke = (command, ...rest) =>
        command === 'set_record_audio'
          ? Promise.reject('The setting could not be saved.')
          : invoke(command, ...rest);
    });
    await page.locator('#call-prompt-setting').scrollIntoViewIfNeeded();
    await page.evaluate(() =>
      document.getElementById('record-audio')!.scrollIntoView({
        block: 'center',
      }),
    );
    await recording.click();
    const alert = page
      .getByRole('alert')
      .filter({ hasText: 'The setting could not be saved.' });
    await expect(alert).toBeInViewport({ ratio: 1 });
    await expect(recording).toBeChecked();
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth - innerWidth,
      ),
    ).toBeLessThanOrEqual(0);
  });
