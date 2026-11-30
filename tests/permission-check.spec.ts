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
