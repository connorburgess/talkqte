// The whole in-app first-run path, as a newcomer meets it: a fresh profile
// with no keys, setup, a blank and a wrong key, a Start that explains why it
// is not ready, saving both keys, and a first fictional live session that
// starts from setup and stops from the notebook. Runs against the native
// fixtures (tests/fixtures/native-microphone.ts and native-provider-keys.ts):
// fictional keys, no provider calls, no capture.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';

const FICTIONAL_DEEPGRAM_KEY = 'fictionaldeepgramkey0123456789abcdef0123';
const FICTIONAL_ANTHROPIC_KEY =
  'sk-ant-api03-fictional-test-key-0123456789abcdef0123456789';

async function openFreshProfile(page: Page) {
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
  // Live transcription becomes available only once both keys are saved, as
  // in a signed build with no development credentials.
  await page.goto('/?live-from-keys');
  await page.waitForFunction(() => !!window.providerKeysTest);
}

const providerRow = (page: Page, name: string) =>
  page.getByRole('form', { name, exact: true });

for (const width of [1320, 390]) {
  test(`a fresh profile reaches a first live session through setup alone at ${width}px`, async ({
    page,
    baseURL,
  }) => {
    await page.setViewportSize({ width, height: width > 500 ? 880 : 844 });
    const offDevice: string[] = [];
    const origin = new URL(baseURL!).origin;
    page.on('request', (request) => {
      if (!request.url().startsWith(origin)) offDevice.push(request.url());
    });
    await openFreshProfile(page);

    const noOverflow = async (label: string) => {
      const scrollWidth = await page.evaluate(
        () => document.documentElement.scrollWidth,
      );
      expect(scrollWidth, label).toBeLessThanOrEqual(width);
    };

    // Step 1 opens by itself on a profile with no keys.
    await expect(
      page.getByRole('heading', {
        name: 'One quiet cue beside your live call',
        level: 1,
      }),
    ).toBeFocused();
    await noOverflow('Step 1');
    await page.getByRole('button', { name: 'Next: Your keys' }).click();

    // Step 2 says which keys a session needs before asking for any, names both
    // missing keys at once, and mentions the macOS Keychain prompt.
    await expect(
      page.getByRole('heading', { name: 'Connect your service keys' }),
    ).toBeFocused();
    await expect(page.locator('.ob-lead')).toHaveText(
      'A live session needs your Deepgram (transcription) and Anthropic (cues) keys, marked Selected below; other services can be chosen in Settings. Nothing is sent until you press Test key.',
    );
    await expect(page.locator('.ob-missing-keys')).toHaveText(
      'Still needed: Deepgram (transcription) and Anthropic (cues).',
    );
    await expect(page.locator('.ob-key-note')).toHaveText(
      'macOS may show a Keychain permission prompt when saving or reading a key so TalkQTE can access the entry it stores.',
    );
    const deepgram = providerRow(page, 'Deepgram');
    const anthropic = providerRow(page, 'Anthropic');
    await expect(deepgram).toContainText('Selected');
    await expect(anthropic).toContainText('Selected');
    await noOverflow('Step 2');

    // A blank key cannot be saved; a wrong one says what a right one looks like.
    const anthropicInput = anthropic.getByLabel('Anthropic API key');
    await anthropicInput.fill('   ');
    await expect(
      anthropic.getByRole('button', { name: 'Save key' }),
    ).toBeDisabled();
    await anthropicInput.fill('fictional-wrong-key');
    await anthropic.getByRole('button', { name: 'Save key' }).click();
    await expect(anthropic.getByRole('alert')).toHaveText(
      'That does not look like an Anthropic API key. It starts with sk-ant-api.',
    );

    // Skipping ahead without keys: Step 3 covers Keychain access too, and Step 4
    // does not claim to be ready, names both missing keys, and leads back to Step 2.
    await page.waitForTimeout(650);
    await page.getByRole('button', { name: 'Next: Permissions' }).click();
    await expect(page.getByText('Nothing requested here')).toBeVisible();
    await expect(
      page.getByRole('heading', { name: 'Keychain access', level: 2 }),
    ).toBeVisible();
    await noOverflow('Step 3');
    await page.waitForTimeout(650);
    await page.getByRole('button', { name: 'Next: First session' }).click();
    const start = page.getByRole('button', {
      name: 'Start live session',
      exact: true,
    });
    await expect(start).toBeDisabled();
    await expect(page.locator('.ob-head')).toContainText('Not ready');
    await expect(page.locator('.ob-head')).not.toContainText('Ready to start');
    const blocked = page.locator('.ob-start-blocked');
    await expect(
      blocked.getByRole('heading', { name: 'Not ready to start' }),
    ).toBeVisible();
    await expect(blocked.getByRole('status')).toHaveText(
      'Add your Deepgram (transcription) and Anthropic (cues) API keys to start a live session.',
    );
    await expect(page.locator('.ob-lead')).toHaveText(
      'Start sends audio to Deepgram and recent lines to Anthropic, until you stop.',
    );
    await noOverflow('Step 4, not ready');
    await blocked.getByRole('button', { name: 'Add keys in Step 2' }).click();
    await expect(
      page.getByRole('heading', { name: 'Connect your service keys' }),
    ).toBeFocused();

    // Saving both fictional keys is all a first session needs.
    await deepgram.getByLabel('Deepgram API key').fill(FICTIONAL_DEEPGRAM_KEY);
    await deepgram.getByRole('button', { name: 'Save key' }).click();
    await expect(deepgram).toContainText('Saved · not checked yet');
    await expect(page.locator('.ob-missing-keys')).toHaveText(
      'Still needed: Anthropic (cues).',
    );
    await anthropicInput.fill(FICTIONAL_ANTHROPIC_KEY);
    await anthropic.getByRole('button', { name: 'Save key' }).click();
    await expect(anthropic).toContainText('Saved · not checked yet');
    await expect(page.locator('.ob-missing-keys')).toHaveCount(0);
    const calls = await page.evaluate(() => window.providerKeysTest.calls);
    expect(calls.filter((c) => c.command === 'test_provider_key')).toHaveLength(
      0,
    );

    await page.waitForTimeout(650);
    await page.getByRole('button', { name: 'Next: Permissions' }).click();
    await page.waitForTimeout(650);
    await page.getByRole('button', { name: 'Next: First session' }).click();
    await expect(page.locator('.ob-head')).toContainText('Ready to start');
    await expect(page.locator('.ob-start-blocked')).toHaveCount(0);
    await expect(page.locator('.ob-lead')).toHaveText(
      'Start sends audio to Deepgram and recent lines to Anthropic, until you stop.',
    );
    await expect(start).toBeEnabled();
    await noOverflow('Step 4, ready');

    // The first fictional session starts straight from setup.
    await start.click();
    await expect(
      page.getByRole('heading', { name: 'Live session in progress' }),
    ).toBeVisible();
    const stop = page
      .getByRole('button', { name: 'Stop live session', exact: true })
      .first();
    await expect(stop).toBeEnabled();
    await expect(
      page.getByRole('region', { name: 'TalkQTE setup' }),
    ).toHaveCount(0);
    await noOverflow('Live session');

    // Stop works from the notebook, and the app is ready for the next meeting.
    await stop.click();
    await page
      .getByRole('button', { name: /^End (and save|meeting)$/ })
      .click();
    await page.evaluate(() => window.captureTest.finishStop());
    await expect(
      page.getByRole('heading', { name: 'Live session in progress' }),
    ).toHaveCount(0);
    await expect(
      page.getByRole('region', { name: 'TalkQTE setup' }),
    ).toHaveCount(0);

    expect(offDevice).toEqual([]);
  });
}
