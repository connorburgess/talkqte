import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';

// These checks run the notebook against stand-ins, never the Rust commands:
// the browser preview's in-memory fake (src/lib/providerKeys.ts), or the
// fictional native fixture (tests/fixtures/native-provider-keys.ts) for what
// crosses IPC. Key storage, shape checks and provider checks in Rust are
// covered by the `provider_keys` Rust tests.
// Fictional keys of the right shape; they reach no provider.
const ANTHROPIC = 'sk-ant-api03-FICTIONALfictional0123456789abcdefghij-_XYZ';
const OPENAI = 'sk-proj-FICTIONALfictional0123456789abcdef';
const GEMINI = 'AIzaFictionalGeminiKey0123456789abcdefXYZ';
const DEEPGRAM = '0123456789abcdef0123456789abcdef01234567';
const ELEVENLABS = 'sk_fictional0123456789abcdef0123456789abcdef01234567';

async function openNative(page: Page, path = '/') {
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
  await page.goto(path);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
}

const row = (page: Page, name: string) =>
  page.getByRole('form', { name, exact: true });

const SAVED_MASK = '••••••••••••••••••••••••';

test('browser preview fake: a new install shows both keys as not set, with what each is for', async ({
  page,
}) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const keys = page.getByRole('region', { name: 'Your API keys' });
  await expect(keys).toBeVisible();
  await expect(keys).toContainText("Kept in your Mac's Keychain");
  for (const name of ['Deepgram', 'ElevenLabs', 'Anthropic']) {
    await expect(row(page, name)).toContainText('Not set');
    const toggle = row(page, name).getByRole('button', {
      name: `Configure ${name} key`,
    });
    if (await toggle.isVisible()) await toggle.click();
    await expect(
      row(page, name).getByRole('button', { name: 'Test key' }),
    ).toBeDisabled();
    await expect(
      row(page, name).getByRole('button', { name: 'Remove key' }),
    ).toBeDisabled();
  }
  await expect(row(page, 'Deepgram')).toContainText('per minute');
  await expect(row(page, 'ElevenLabs')).toContainText('Scribe v2 Realtime');
  await expect(row(page, 'Anthropic')).toContainText('per token');
  await expect(keys).toContainText(
    'No session has used your Anthropic key yet.',
  );
});

test('browser preview fake: a key is entered, hidden, cleared after saving or refusal, and removed', async ({
  page,
}) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const anthropic = row(page, 'Anthropic');
  const input = anthropic.getByLabel('Anthropic API key');
  await expect(input).toHaveAttribute('type', 'password');
  await expect(input).toHaveAttribute('autocomplete', 'off');
  // A wrong shape is refused without quoting it.
  await input.fill('not a key');
  await input.press('Enter');
  await expect(anthropic.getByRole('alert')).toHaveText(
    'That does not look like an Anthropic API key. It starts with sk-ant-api.',
  );
  await expect(anthropic).toContainText('Not set');
  await expect(input).toHaveValue('');
  await input.fill(ANTHROPIC);
  await anthropic.getByRole('button', { name: 'Save key' }).click();
  await expect(anthropic).toContainText('Saved · not checked yet');
  await expect(
    anthropic.locator('.provider-key-state.is-set svg'),
  ).toBeVisible();
  await expect(anthropic).toContainText('Anthropic key saved.');
  // Saved state hides the blank input behind a non-editable masked display + Replace key.
  await expect(anthropic.locator('.provider-key-mask')).toHaveText(SAVED_MASK);
  await expect(anthropic.locator('.provider-key-stored')).toContainText(
    'Stored in macOS Keychain',
  );
  await expect(anthropic.getByLabel('Replace Anthropic key')).toHaveCount(0);
  await expect(
    anthropic.getByRole('button', { name: 'Replace key' }),
  ).toBeEnabled();
  await expect(page.locator('body')).not.toContainText(ANTHROPIC);

  // Clicking Replace key reveals the empty replacement input + Save key + Cancel.
  await anthropic.getByRole('button', { name: 'Replace key' }).click();
  const replaceInput = anthropic.getByLabel('Replace Anthropic key');
  await expect(replaceInput).toBeFocused();
  await expect(replaceInput).toHaveValue('');
  await expect(replaceInput).toHaveAttribute(
    'placeholder',
    'Paste a new key to replace the saved one',
  );
  await expect(
    anthropic.getByRole('button', { name: 'Save key' }),
  ).toBeDisabled();
  await anthropic.getByRole('button', { name: 'Cancel' }).click();
  await expect(anthropic.getByLabel('Replace Anthropic key')).toHaveCount(0);
  await expect(anthropic.locator('.provider-key-mask')).toHaveText(SAVED_MASK);

  // The browser preview checks nothing.
  await anthropic.getByRole('button', { name: 'Test key' }).click();
  await expect(anthropic.getByRole('alert')).toContainText(
    'The browser preview cannot check a key.',
  );
  await anthropic.getByRole('button', { name: 'Remove key' }).click();
  await expect(anthropic).toContainText('Not set');
  const clearedInput = anthropic.getByLabel('Anthropic API key');
  await expect(clearedInput).toBeVisible();
  await expect(clearedInput).not.toHaveAttribute('placeholder', /.+/);
});

test('browser preview fake: the keyboard reaches every key control in order', async ({
  page,
  browserName,
}) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const input = row(page, 'Deepgram').getByLabel('Deepgram API key');
  await input.focus();
  await page.keyboard.type(DEEPGRAM);
  await page.keyboard.press('Enter');
  await expect(row(page, 'Deepgram')).toContainText('Saved · not checked yet');
  // macOS WebKit follows Safari's Tab setting; Option-Tab reaches buttons.
  const tab =
    browserName === 'webkit' && process.platform === 'darwin'
      ? 'Alt+Tab'
      : 'Tab';
  const replaceBtn = row(page, 'Deepgram').getByRole('button', {
    name: 'Replace key',
  });
  await expect(replaceBtn).toBeFocused();
  await page.keyboard.press(tab);
  await expect(
    row(page, 'Deepgram').getByRole('button', { name: 'Test key' }),
  ).toBeFocused();
  await page.keyboard.press(tab);
  await expect(
    row(page, 'Deepgram').getByRole('button', { name: 'Remove key' }),
  ).toBeFocused();
  await replaceBtn.focus();
  await page.keyboard.press('Enter');
  await expect(
    row(page, 'Deepgram').getByLabel('Replace Deepgram key'),
  ).toBeFocused();
  await page.keyboard.type(DEEPGRAM);
  await page.keyboard.press(tab);
  await expect(
    row(page, 'Deepgram').getByRole('button', { name: 'Save key' }),
  ).toBeFocused();
  await page.keyboard.press(tab);
  await expect(
    row(page, 'Deepgram').getByRole('button', { name: 'Cancel' }),
  ).toBeFocused();
  await page.keyboard.press(tab);
  await expect(
    row(page, 'Deepgram').getByRole('button', { name: 'Test key' }),
  ).toBeFocused();
  await page.keyboard.press(tab);
  await expect(
    row(page, 'Deepgram').getByRole('button', { name: 'Remove key' }),
  ).toBeFocused();
});

test('native fixture: the key crosses IPC once and only its state comes back', async ({
  page,
}) => {
  await openNative(page);
  const deepgram = row(page, 'Deepgram');
  const anthropic = row(page, 'Anthropic');
  await expect(deepgram).toContainText('Not set');
  await deepgram.getByLabel('Deepgram API key').fill(DEEPGRAM);
  await deepgram.getByRole('button', { name: 'Save key' }).click();
  await expect(deepgram).toContainText('Saved · not checked yet');
  await expect(
    deepgram.locator('.provider-key-state.is-set svg'),
  ).toBeVisible();
  await expect(deepgram.locator('.provider-key-mask')).toHaveText(SAVED_MASK);
  await deepgram.getByRole('button', { name: 'Test key' }).click();
  await expect(deepgram).toContainText('Saved · checked');
  await expect(
    deepgram.locator('.provider-key-state.is-set svg'),
  ).toBeVisible();
  await expect(deepgram.locator('.provider-key-mask')).toHaveText(SAVED_MASK);
  await expect(deepgram.getByLabel('Replace Deepgram key')).toHaveCount(0);
  await expect(deepgram).toContainText('Deepgram accepted the key.');
  await anthropic.getByLabel('Anthropic API key').fill(ANTHROPIC);
  await anthropic.getByRole('button', { name: 'Save key' }).click();
  // Different-length keys share the exact same fixed-length masked display.
  await expect(anthropic.locator('.provider-key-mask')).toHaveText(SAVED_MASK);
  await anthropic.getByRole('button', { name: 'Test key' }).click();
  await expect(anthropic).toContainText(
    'Rejected by Anthropic. Replace it with a new key.',
  );
  await expect(
    anthropic.locator('.provider-key-state.is-rejected svg'),
  ).toBeVisible();
  // Rejected state shows the replace input directly with zero extra clicks.
  const replaceAnthropic = anthropic.getByLabel('Replace Anthropic key');
  await expect(replaceAnthropic).toBeVisible();
  await expect(replaceAnthropic).toHaveAttribute(
    'placeholder',
    'Paste a new key to replace the rejected one',
  );
  const { sent, replies } = await page.evaluate(() => ({
    sent: window.providerKeysTest.sent,
    replies: window.providerKeysTest.replies,
  }));
  // Each key was sent exactly once, with its own provider.
  expect(sent.filter((a) => JSON.stringify(a).includes(DEEPGRAM))).toEqual([
    { provider: 'deepgram', key: DEEPGRAM },
  ]);
  expect(sent.filter((a) => JSON.stringify(a).includes(ANTHROPIC))).toEqual([
    { provider: 'anthropic', key: ANTHROPIC },
  ]);
  // No reply carried a key back.
  for (const reply of replies) {
    expect(JSON.stringify(reply)).not.toContain(DEEPGRAM);
    expect(JSON.stringify(reply)).not.toContain(ANTHROPIC);
  }
  await expect(page.locator('body')).not.toContainText(DEEPGRAM);
});

test('native fixture: the session spend estimate is shown as an estimate', async ({
  page,
}) => {
  await openNative(page);
  await page.evaluate(() =>
    window.providerKeysTest.setUsage({
      model: 'claude-haiku-5-5',
      requests: 12,
      requestCap: null,
      spentMicroUsd: 31_000,
    }),
  );
  // Settings reads usage when it opens.
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(
    page.getByText(
      'This session: 12 cue requests, about $0.03 (an estimate, not your bill), model claude-haiku-5-5.',
    ),
  ).toBeVisible();

  // If a dev/lab session reports an explicit numeric request cap, keep formatting it.
  await page.evaluate(() =>
    window.providerKeysTest.setUsage({
      model: 'claude-haiku-5-5',
      requests: 12,
      requestCap: 100,
      spentMicroUsd: 31_000,
    }),
  );
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(
    page.getByText(
      'This session: 12 of 100 cue requests, about $0.03 (an estimate, not your bill), model claude-haiku-5-5.',
    ),
  ).toBeVisible();

  // No fixed spend cap: an estimate past $0.50 is shown as it is.
  await page.evaluate(() =>
    window.providerKeysTest.setUsage({
      model: 'claude-haiku-5-5',
      requests: 240,
      requestCap: null,
      spentMicroUsd: 612_000,
    }),
  );
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(
    page.getByText(
      'This session: 240 cue requests, about $0.61 (an estimate, not your bill), model claude-haiku-5-5.',
    ),
  ).toBeVisible();
});

test('browser preview fake: a narrow window keeps the key controls inside the page', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(row(page, 'Anthropic')).toBeVisible();
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth,
  );
  expect(overflow).toBe(false);
  for (const button of await row(page, 'Anthropic').getByRole('button').all()) {
    const box = await button.boundingBox();
    expect(box!.height).toBeGreaterThanOrEqual(44);
  }
});

test('browser preview fake: the transcription language is English until changed, with what each means', async ({
  page,
}) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const choice = page.getByLabel('Transcription language');
  await expect(choice).toHaveValue('en');
  await expect(choice).toHaveAccessibleDescription(
    /Used for dictation and from the next live session\./,
  );
  await expect(page.locator('body')).toContainText(
    'Deepgram bills it at a higher rate than English',
  );
  await expect(page.locator('body')).toContainText(
    'Phrase-rule cues understand English only',
  );
  await choice.selectOption('multi');
  await expect(choice).toHaveValue('multi');
});

test('native fixture: the language is sent as en or multi, and a running session refuses a change', async ({
  page,
}) => {
  await openNative(page);
  const choice = page.getByLabel('Transcription language');
  await expect(choice).toHaveValue('en');
  await choice.selectOption('multi');
  await expect
    .poll(() => page.evaluate(() => window.providerKeysTest.language()))
    .toBe('multi');
  expect(
    await page.evaluate(() =>
      window.providerKeysTest.sent.filter((a) =>
        JSON.stringify(a).includes('language'),
      ),
    ),
  ).toEqual([{ language: 'multi' }]);
  await page.evaluate(() => window.providerKeysTest.setSessionRunning(true));
  await choice.selectOption('en');
  await expect(page.getByRole('alert')).toHaveText(
    'Change the transcription language when no live session is running.',
  );
  await expect(choice).toHaveValue('multi');
});

test('native fixture: the running list is on by default, turns off across IPC as a boolean, and a running session refuses a change', async ({
  page,
}) => {
  await openNative(page);
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Cues & companion', exact: true })
    .click();
  const box = page.getByRole('checkbox', {
    name: 'Send a running list of earlier key lines',
  });
  await expect(box).toBeChecked();
  await expect(
    page.getByText(
      'On by default. Each cue request also carries up to 8 earlier key lines',
    ),
  ).toBeVisible();
  await box.click();
  await expect(
    page.getByText('Running list off from the next live session.'),
  ).toBeVisible();
  await expect(box).not.toBeChecked();
  expect(
    await page.evaluate(
      () => window.providerKeysTest.preferences().cueRunningList,
    ),
  ).toBe(false);
  expect(
    await page.evaluate(() =>
      window.providerKeysTest.sent.filter((a) =>
        JSON.stringify(a).includes('"on"'),
      ),
    ),
  ).toEqual([{ on: false }]);
  await page.evaluate(() => window.providerKeysTest.setSessionRunning(true));
  await box.click();
  await expect(
    page.getByText('Change the running list when no live session is running.'),
  ).toBeVisible();
  await expect(box).not.toBeChecked();
});

test('native fixture: joining split lines is on by default, turns off across IPC as a boolean, and a running session refuses a change', async ({
  page,
}) => {
  await openNative(page);
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Cues & companion', exact: true })
    .click();
  const box = page.getByRole('checkbox', {
    name: "Join each speaker's split lines",
  });
  await expect(box).toBeChecked();
  await box.click();
  await expect(
    page.getByText('Line joining off from the next live session.'),
  ).toBeVisible();
  await expect(box).not.toBeChecked();
  expect(
    await page.evaluate(
      () => window.providerKeysTest.preferences().cueUtterances,
    ),
  ).toBe(false);
  await page.evaluate(() => window.providerKeysTest.setSessionRunning(true));
  await box.click();
  await expect(
    page.getByText('Change line joining when no live session is running.'),
  ).toBeVisible();
  await expect(box).not.toBeChecked();
});

test('native fixture: ElevenLabs key entry, test, removal, and Transcription provider selector work', async ({
  page,
}) => {
  await openNative(page);
  const elevenlabs = row(page, 'ElevenLabs');
  await expect(elevenlabs).toContainText('Not set');
  await elevenlabs
    .getByRole('button', { name: 'Configure ElevenLabs key' })
    .click();
  await elevenlabs.getByLabel('ElevenLabs API key').fill('not-an-el-key');
  await elevenlabs.getByRole('button', { name: 'Save key' }).click();
  await expect(elevenlabs.getByRole('alert')).toContainText(
    'That does not look like an ElevenLabs API key.',
  );
  await elevenlabs.getByLabel('ElevenLabs API key').fill(ELEVENLABS);
  await elevenlabs.getByRole('button', { name: 'Save key' }).click();
  await expect(elevenlabs).toContainText('Saved · not checked yet');
  await expect(
    elevenlabs.locator('.provider-key-state.is-set svg'),
  ).toBeVisible();
  await expect(elevenlabs.locator('.provider-key-mask')).toHaveText(SAVED_MASK);
  await expect(page.locator('body')).not.toContainText(ELEVENLABS);
  await elevenlabs.getByRole('button', { name: 'Test key' }).click();
  await expect(elevenlabs).toContainText('Saved · checked');
  await expect(
    elevenlabs.locator('.provider-key-state.is-set svg'),
  ).toBeVisible();
  await expect(elevenlabs.locator('.provider-key-mask')).toHaveText(SAVED_MASK);
  await expect(elevenlabs).toContainText('ElevenLabs accepted the key.');

  const providerChoice = page.getByLabel('Transcription provider');
  await expect(providerChoice).toHaveValue('deepgram');
  await providerChoice.selectOption('elevenlabs');
  await expect
    .poll(() => page.evaluate(() => window.providerKeysTest.provider()))
    .toBe('elevenlabs');
  await expect(page.locator('body')).toContainText(
    'detect languages automatically',
  );

  await page.evaluate(() => window.providerKeysTest.setSessionRunning(true));
  await providerChoice.selectOption('deepgram');
  await expect(page.getByRole('alert')).toHaveText(
    'Change the transcription provider when no live session is running.',
  );
  await expect(providerChoice).toHaveValue('elevenlabs');

  await elevenlabs.getByRole('button', { name: 'Remove key' }).click();
  await expect(elevenlabs).toContainText('Not set');
});

test('native fixture: openai and gemini keys validate, cross IPC once, and remove cleanly', async ({
  page,
}) => {
  await openNative(page);
  const openai = row(page, 'OpenAI');
  const gemini = row(page, 'Gemini');
  await expect(openai).toContainText('Not set');
  await expect(gemini).toContainText('Not set');
  await openai.getByRole('button', { name: 'Configure OpenAI key' }).click();
  await gemini.getByRole('button', { name: 'Configure Gemini key' }).click();

  await openai.getByLabel('OpenAI API key').fill('sk-ant-not-openai-key');
  await openai.getByLabel('OpenAI API key').press('Enter');
  await expect(openai.getByRole('alert')).toHaveText(
    'That does not look like an OpenAI API key. It starts with sk-.',
  );
  await openai.getByLabel('OpenAI API key').fill(OPENAI);
  await openai.getByRole('button', { name: 'Save key' }).click();
  await expect(openai).toContainText('Saved · not checked yet');
  await expect(openai.locator('.provider-key-mask')).toHaveText(SAVED_MASK);
  await openai.getByRole('button', { name: 'Test key' }).click();
  await expect(openai).toContainText(
    'Rejected by OpenAI. Replace it with a new key.',
  );

  await gemini.getByLabel('Gemini API key').fill('not-a-gemini-key');
  await gemini.getByLabel('Gemini API key').press('Enter');
  await expect(gemini.getByRole('alert')).toHaveText(
    'That does not look like a Google AI Studio Gemini API key. It starts with AIza.',
  );
  await page.evaluate(() =>
    window.providerKeysTest.setTestOutcome('gemini', 'verified'),
  );
  await gemini.getByLabel('Gemini API key').fill(GEMINI);
  await gemini.getByRole('button', { name: 'Save key' }).click();
  await gemini.getByRole('button', { name: 'Test key' }).click();
  await expect(gemini).toContainText('Saved · checked');
  await expect(gemini.locator('.provider-key-mask')).toHaveText(SAVED_MASK);
  await expect(gemini).toContainText('Gemini accepted the key.');

  const { sent, replies } = await page.evaluate(() => ({
    sent: window.providerKeysTest.sent,
    replies: window.providerKeysTest.replies,
  }));
  expect(sent.filter((a) => JSON.stringify(a).includes(OPENAI))).toEqual([
    { provider: 'openai', key: OPENAI },
  ]);
  expect(sent.filter((a) => JSON.stringify(a).includes(GEMINI))).toEqual([
    { provider: 'gemini', key: GEMINI },
  ]);
  for (const reply of replies) {
    expect(JSON.stringify(reply)).not.toContain(OPENAI);
    expect(JSON.stringify(reply)).not.toContain(GEMINI);
  }
  await gemini.getByRole('button', { name: 'Remove key' }).click();
  await expect(gemini).toContainText('Not set');
});

test('native fixture: cue provider switching, custom model validation, and honest custom spend', async ({
  page,
}) => {
  await openNative(page);
  await page.getByText('Custom model ID & meeting notes model').click();
  const providerSelect = page.getByLabel('Cue & notes provider');
  const cueSelect = page.getByLabel('Cue model', { exact: true });
  const customCueInput = page.getByLabel('Custom cue model ID (optional)');
  const notesSelect = page.getByLabel('Model for meeting notes');

  await expect(providerSelect).toHaveValue('anthropic');
  await expect(cueSelect).toHaveValue('claude-haiku-5-5');
  await expect(notesSelect).toHaveValue('claude-opus-5-5');

  await providerSelect.selectOption('openai');
  await expect(providerSelect).toHaveValue('openai');
  await expect(cueSelect).toHaveValue('gpt-6-luna');
  await expect(notesSelect).toHaveValue('gpt-6.2-sol');

  // Invalid custom ID is rejected with an inline error and keeps the curated default.
  await customCueInput.fill('gpt 5 invalid');
  await page.getByRole('button', { name: 'Save cue model' }).click();
  await expect(page.getByRole('alert')).toContainText(
    'Model ID must be up to 96 ASCII characters',
  );
  await expect(cueSelect).toHaveValue('gpt-6-luna');

  // Valid custom ID updates the selector and survives until cleared.
  await customCueInput.fill('gpt-5.4-codex');
  await page.getByRole('button', { name: 'Save cue model' }).click();
  await expect(cueSelect).toHaveValue('__custom__');
  await expect(
    page.getByText('Custom cue model saved: gpt-5.4-codex.'),
  ).toBeVisible();

  // Usage for custom model omits request cap and fabricated dollar spend.
  await page.evaluate(() =>
    window.providerKeysTest.setUsage({
      provider: 'openai',
      model: 'gpt-5.4-codex',
      requests: 7,
      requestCap: null,
      spentMicroUsd: null,
      customModel: true,
    }),
  );
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(
    page.getByText(
      'This session: 7 cue requests. Estimated spend unavailable for custom model gpt-5.4-codex.',
    ),
  ).toBeVisible();

  // Reset back to the default, then switch to Gemini.
  await page.getByRole('button', { name: 'Use the default' }).click();
  await expect(cueSelect).toHaveValue('gpt-6-luna');
  await providerSelect.selectOption('gemini');
  await expect(cueSelect).toHaveValue('gemini-3.5-flash-lite');
  await expect(notesSelect).toHaveValue('gemini-helium');
});

test('native fixture: a saved model that was retired says what is used instead until the person chooses', async ({
  page,
}) => {
  await openNative(page);
  const reopen = async () => {
    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
  };
  await page.evaluate(() =>
    window.providerKeysTest.setSavedModels('openai', 'gpt-5-mini', 'gpt-4.1'),
  );
  await reopen();
  const cueSelect = page.getByLabel('Cue model', { exact: true });
  const notesSelect = page.getByLabel('Model for meeting notes');
  const cueNotice = page.getByText('You chose gpt-5-mini.');
  const notesNotice = page.getByText('You chose gpt-4.1.');
  await expect(cueSelect).toHaveValue('gpt-6-luna');
  await expect(cueSelect).toHaveAccessibleDescription(/You chose gpt-5-mini/);
  await expect(notesSelect).toHaveValue('gpt-6-luna');
  await expect(cueNotice).toBeVisible();
  // Its row opens by itself, so the notes notice is seen too.
  await expect(notesNotice).toBeVisible();

  // Keeping the replacement clears the notice, for good.
  await page.getByRole('button', { name: 'Keep gpt-6-luna' }).first().click();
  await expect(cueNotice).toHaveCount(0);
  await expect(notesNotice).toBeVisible();
  await notesSelect.selectOption('gpt-6.2-sol');
  await expect(notesNotice).toHaveCount(0);
  await reopen();
  await expect(cueSelect).toHaveValue('gpt-6-luna');
  await expect(page.getByText('You chose')).toHaveCount(0);

  // A model no longer offered that still works stays, and is not "custom".
  await page.evaluate(() =>
    window.providerKeysTest.setSavedModels(
      'gemini',
      'gemini-2.5-flash-lite',
      'gemini-2.5-flash-lite',
    ),
  );
  await reopen();
  await expect(cueSelect.locator('option:checked')).toHaveText(
    'gemini-2.5-flash-lite (your earlier choice)',
  );
  await expect(notesSelect.locator('option:checked')).toHaveText(
    'gemini-2.5-flash-lite (your earlier choice)',
  );
  await expect(page.getByText('You chose')).toHaveCount(0);
});

for (const viewport of [
  { width: 390, height: 780 },
  { width: 1320, height: 900 },
]) {
  test(`native fixture: Keep answers a retired model in place, ${viewport.width}px`, async ({
    page,
  }) => {
    await page.setViewportSize(viewport);
    await openNative(page);
    await page.evaluate(() =>
      window.providerKeysTest.setSavedModels('openai', 'gpt-5', 'gpt-5-mini'),
    );
    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    const cueSelect = page.getByLabel('Cue model', { exact: true });
    const notesSelect = page.getByLabel('Model for meeting notes');
    const keep = page.getByRole('button', { name: 'Keep gpt-6-luna' });
    await expect(keep).toHaveCount(2);

    // Notes: the replacement on screen is kept, not the dearer default.
    await keep.last().click();
    const notesStatus = page.getByText(
      'Meeting notes model set to gpt-6-luna.',
    );
    await expect(notesStatus).toBeInViewport();
    await expect(notesStatus).toHaveRole('status');
    await expect(notesSelect).toBeFocused();
    await expect(notesSelect).toHaveValue('gpt-6-luna');

    // Cues: the last answer, which used to close the section on its own status.
    await keep.click();
    const cueStatus = page.getByText('Cue model set to gpt-6-luna.');
    await expect(cueStatus).toBeInViewport();
    await expect(cueStatus).toHaveRole('status');
    await expect(cueSelect).toBeFocused();
    await expect(page.getByText('You chose')).toHaveCount(0);
    await expect(notesSelect).toBeVisible();

    // Closed by hand it stays closed, and the cue status is still seen.
    await page.getByText('Custom model ID & meeting notes model').click();
    await expect(notesSelect).toBeHidden();
    await cueSelect.selectOption('gpt-6.2-sol');
    await expect(
      page.getByText('Cue model set to gpt-6.2-sol.'),
    ).toBeInViewport();
  });

  test(`native fixture: keeping both defaults leaves the section open, ${viewport.width}px`, async ({
    page,
  }) => {
    await page.setViewportSize(viewport);
    await openNative(page);
    await page.evaluate(() =>
      window.providerKeysTest.setSavedModels('gemini', null, 'gemini-2.5-pro'),
    );
    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    // Helium is the default, so keeping it clears the last saved choice.
    await page.getByRole('button', { name: 'Keep gemini-helium' }).click();
    const status = page.getByText('Meeting notes model set to gemini-helium.');
    await expect(status).toBeInViewport();
    await expect(page.getByLabel('Model for meeting notes')).toBeFocused();
  });
}

test('browser preview fake: narrow 390px viewport fits all five providers and custom model controls', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 740 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  for (const name of [
    'Deepgram',
    'ElevenLabs',
    'Anthropic',
    'OpenAI',
    'Gemini',
  ]) {
    await expect(row(page, name)).toBeVisible();
  }
  await expect(page.getByLabel('Transcription provider')).toBeVisible();
  await expect(page.getByLabel('Cue & notes provider')).toBeVisible();
  await page.getByText('Custom model ID & meeting notes model').click();
  await expect(page.getByLabel('Custom cue model ID (optional)')).toBeVisible();
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > window.innerWidth,
  );
  expect(overflow).toBe(false);
});

test('Settings category keyboard nav, hash deep link, and compact vs rejected/unreadable key auto-expand', async ({
  page,
}) => {
  // Healthy saved keys stay compact by default.
  await openNative(page, '/?keys=set');
  const deepgram = row(page, 'Deepgram');
  const anthropic = row(page, 'Anthropic');
  await expect(deepgram).toContainText('Saved · not checked yet');
  await expect(anthropic).toContainText('Saved · not checked yet');
  await expect(
    deepgram.getByRole('button', { name: 'Replace key' }),
  ).toHaveCount(0);
  await expect(
    anthropic.getByRole('button', { name: 'Replace key' }),
  ).toHaveCount(0);

  // A rejected provider key auto-expands on reopen while healthy saved keys remain compact.
  await anthropic
    .getByRole('button', { name: 'Configure Anthropic key' })
    .click();
  await anthropic.getByRole('button', { name: 'Test key' }).click();
  await expect(anthropic).toContainText(
    'Rejected by Anthropic. Replace it with a new key.',
  );
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(anthropic.getByLabel('Replace Anthropic key')).toBeVisible();
  await expect(
    deepgram.getByRole('button', { name: 'Replace key' }),
  ).toHaveCount(0);

  // Settings category keyboard navigation updates aria-current and visible panel.
  const nav = page.getByRole('navigation', { name: 'Settings sections' });
  const meetingsLink = nav.getByRole('link', {
    name: 'Meetings & storage',
    exact: true,
  });
  const providersLink = nav.getByRole('link', {
    name: 'Providers & keys',
    exact: true,
  });
  await expect(providersLink).toHaveAttribute('aria-current', 'page');
  await meetingsLink.focus();
  await page.keyboard.press('Enter');
  await expect(meetingsLink).toHaveAttribute('aria-current', 'page');
  await expect(providersLink).not.toHaveAttribute('aria-current', 'page');
  await expect(
    page.getByRole('heading', { name: 'Meetings', exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole('heading', { name: 'Your API keys', exact: true }),
  ).toBeHidden();

  // Hash deep-link opens the target Settings category directly.
  await page.goto('/?keys=unreadable-one#settings-meetings');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(meetingsLink).toHaveAttribute('aria-current', 'page');
  await expect(
    page.getByRole('heading', { name: 'Meetings', exact: true }),
  ).toBeVisible();

  // Unreadable key auto-expands when switching back to Providers & keys.
  await providersLink.click();
  await expect(deepgram).toContainText('Could not be read from the Keychain');
  await expect(deepgram.getByLabel('Replace Deepgram key')).toBeVisible();
});

test('Live transcription status reflects rejected, missing, unreadable, and ready key states for the selected provider', async ({
  page,
}) => {
  await openNative(page, '/?live&keys=set');
  const liveSection = page.locator('#live-transcription').locator('..');
  const liveStatus = liveSection.getByRole('status');
  await expect(liveStatus).toHaveText('Ready.');

  // Rejected selected transcription key must never say Ready.
  await page.evaluate(() =>
    window.providerKeysTest.setTestOutcome('deepgram', 'rejected'),
  );
  const deepgram = row(page, 'Deepgram');
  await deepgram
    .getByRole('button', { name: 'Configure Deepgram key' })
    .click();
  await deepgram.getByRole('button', { name: 'Test key' }).click();
  await expect(liveStatus).toHaveText(
    'Deepgram rejected your API key. Replace it above to start a live session.',
  );

  // Removing the selected transcription key reflects the missing key plainly.
  await deepgram.getByRole('button', { name: 'Remove key' }).click();
  await expect(liveStatus).toHaveText(
    'Add your Deepgram API key above to start a live session.',
  );

  // Saving a replacement key restores Ready.
  await deepgram.getByLabel('Deepgram API key').fill(DEEPGRAM);
  await deepgram.getByRole('button', { name: 'Save key' }).click();
  await expect(liveStatus).toHaveText('Ready.');

  // Switching to ElevenLabs when its key is missing stops saying Ready.
  const elevenlabs = row(page, 'ElevenLabs');
  await elevenlabs
    .getByRole('button', { name: 'Configure ElevenLabs key' })
    .click();
  await elevenlabs.getByRole('button', { name: 'Remove key' }).click();
  await page.getByLabel('Transcription provider').selectOption('elevenlabs');
  await expect(liveStatus).toHaveText(
    'Add your ElevenLabs API key above to start a live session.',
  );

  // Saving the ElevenLabs key restores Ready.
  await elevenlabs.getByLabel('ElevenLabs API key').fill(ELEVENLABS);
  await elevenlabs.getByRole('button', { name: 'Save key' }).click();
  await expect(liveStatus).toHaveText('Ready.');

  // Unreadable key state is reported plainly.
  await openNative(page, '/?live&keys=unreadable-one');
  await expect(
    page.locator('#live-transcription').locator('..').getByRole('status'),
  ).toHaveText(
    'Your Deepgram key could not be read from the Keychain. Check it above.',
  );
});
