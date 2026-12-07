import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';

// Settings → Check permissions against the fictional native fixture
// (tests/fixtures/native-provider-keys.ts). Nothing reaches the Keychain,
// the microphone or a provider; the Rust side is covered by the
// `permission_check` and `provider_keys` Rust tests.

async function openNative(page: Page, path: string) {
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

const section = (page: Page) =>
  page.getByRole('region', { name: 'Permissions', exact: true });

test('Check permissions asks for every saved key and the microphone in one go, before a meeting', async ({
  page,
}) => {
  await openNative(page, '/?keys=set');
  const permissions = section(page);
  await expect(permissions).toContainText(
    'Check now, before a meeting, so it does not ask during one.',
  );
  await permissions.getByRole('button', { name: 'Check permissions' }).click();
  const list = permissions.getByRole('list', { name: 'Permission check' });
  for (const name of ['Deepgram', 'ElevenLabs', 'Anthropic']) {
    await expect(list).toContainText(
      `${name} key: Allowed. A session will not ask again until TalkQTE quits.`,
    );
  }
  await expect(list).not.toContainText('OpenAI');
  await expect(list).toContainText('Microphone: Allowed.');
  await expect(list).toContainText(
    'Screen & System Audio Recording: macOS asks the first time a session listens to system audio',
  );
  const calls = await page.evaluate(() =>
    window.providerKeysTest.calls.filter(
      (call) => call.command === 'check_permissions',
    ),
  );
  expect(calls).toHaveLength(1);
  const result = await new AxeBuilder({ page })
    .include('section[aria-labelledby="permission-check-heading"]')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(result.violations).toEqual([]);
});

test('a refused key and a denied microphone say what to do', async ({
  page,
}) => {
  await openNative(page, '/?keys=set&perm=refused');
  const permissions = section(page);
  await permissions.getByRole('button', { name: 'Check permissions' }).click();
  const list = permissions.getByRole('list', { name: 'Permission check' });
  await expect(list).toContainText(
    'Anthropic key: Not allowed. Check again and choose Always Allow when macOS asks',
  );
  await expect(list).toContainText('Deepgram key: Allowed.');
  await expect(list).toContainText(
    'Microphone: Denied. Turn on TalkQTE in System Settings → Privacy & Security → Microphone.',
  );
});

test('with no saved keys the check says there is nothing to allow', async ({
  page,
}) => {
  await openNative(page, '/');
  const permissions = section(page);
  await permissions.getByRole('button', { name: 'Check permissions' }).click();
  await expect(
    permissions.getByRole('list', { name: 'Permission check' }),
  ).toContainText('No keys are saved yet, so there is nothing to allow.');
});

test('Windows: the check names Windows Credential Manager and the microphone privacy setting, with no macOS words', async ({
  page,
}) => {
  await openNative(page, '/?platform=windows&keys=set');
  const permissions = section(page);
  await expect(permissions).toContainText(
    'Check now, before a meeting, that TalkQTE can read your saved keys from Windows Credential Manager.',
  );
  await permissions.getByRole('button', { name: 'Check permissions' }).click();
  const list = permissions.getByRole('list', { name: 'Permission check' });
  await expect(list).toContainText(
    'Deepgram key: Read from Windows Credential Manager.',
  );
  await expect(list).toContainText(
    'Microphone: Windows does not ask ahead. If Settings → Privacy & security → Microphone does not let desktop apps use the microphone',
  );
  for (const word of [
    'macOS',
    'Keychain',
    'System Settings',
    'Screen & System Audio',
    'Always Allow',
  ]) {
    await expect(permissions).not.toContainText(word);
  }
  const result = await new AxeBuilder({ page })
    .include('section[aria-labelledby="permission-check-heading"]')
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  expect(result.violations).toEqual([]);
});

test('Windows: a key that cannot be read says to enter it again in Windows Credential Manager', async ({
  page,
}) => {
  await openNative(page, '/?platform=windows&keys=set&perm=refused');
  const permissions = section(page);
  await permissions.getByRole('button', { name: 'Check permissions' }).click();
  const list = permissions.getByRole('list', { name: 'Permission check' });
  await expect(list).toContainText(
    'Anthropic key: Could not be read from Windows Credential Manager. Remove the key and enter it again.',
  );
  await expect(list).not.toContainText('macOS');
});

for (const [query, store] of [
  ['/?platform=windows&keys=set', 'Windows Credential Manager'],
  ['/?keys=set', "your Mac's Keychain"],
] as const) {
  test(`Providers & keys names ${store} once, in Your API keys`, async ({
    page,
  }) => {
    await openNative(page, query);
    await page
      .getByRole('navigation', { name: 'Settings sections' })
      .getByRole('link', { name: 'Providers & keys', exact: true })
      .click();
    await expect(
      page.locator('#settings-providers .settings-group-summary'),
    ).toHaveCount(0);
    const keys = page.getByRole('region', { name: 'Your API keys' });
    await expect(keys).toContainText(`Kept in ${store}, never shown again.`);
    await expect(keys).not.toContainText('system keychain');
  });
}
