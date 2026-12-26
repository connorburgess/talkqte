// What the notebook says about the platform it runs on, on the fictional
// native stand-in with `?platform=` (tests/fixtures/native-microphone.ts).
// Nothing is captured: these establish the words, not Windows or Linux
// behaviour, which needs a real machine (docs/platforms.md).
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

const session = (page: Page) =>
  page.getByRole('region', { name: 'Session', exact: true });

for (const [os, name] of [
  ['windows', 'Windows'],
  ['linux', 'Linux'],
] as const) {
  test(`${name}: setup says what live sessions hear and what is macOS-only`, async ({
    page,
  }) => {
    await standIn(page, `/?platform=${os}&keys=none`);
    const setup = page.locator('.onboarding-flow');
    await expect(setup).toContainText(`Alpha · ${name}`);
    await expect(setup).toContainText(`beside your meeting on ${name}`);
    const limits = page.getByLabel(`What the ${name} build does`);
    if (os === 'windows') {
      await expect(limits).toContainText(
        'Live sessions here hear your microphone and system audio: every app except TalkQTE, including the one your call is in',
      );
      await expect(limits).toContainText('Windows 10 version 2004 or later');
    } else {
      await expect(limits).toContainText(
        'Live sessions here hear your microphone only.',
      );
      await expect(limits).toContainText(
        `Hearing another application, such as the app your call is in, is not available on ${name} yet`,
      );
      // GNOME Wayland neither keeps the companion on top nor lets it decline
      // focus (docs/platforms.md, 7 December 2026 visual check).
      await expect(limits).toContainText(
        'On GNOME with Wayland, the companion opens in the middle of the screen, takes the keyboard focus when it appears and does not stay on top of other windows.',
      );
      await expect(limits).not.toContainText('stays on top');
    }
    await expect(limits).toContainText('Unsigned · not checked on hardware');
    await expect(setup).not.toContainText('on macOS');
    await expect(setup).not.toContainText('your Mac');

    await page.getByRole('button', { name: 'Next: Your keys' }).click();
    await page.waitForTimeout(650);
    await page.getByRole('button', { name: 'Next: Permissions' }).click();
    const permissions = page.getByRole('region', {
      name: 'What TalkQTE will use later',
    });
    await expect(permissions).toBeVisible();
    await expect(permissions).toContainText(
      `${name} does not ask TalkQTE for microphone access with a prompt`,
    );
    if (os === 'windows') {
      await expect(permissions).toContainText(
        'Windows does not ask before an app hears this, so starting a session is the only consent step',
      );
      await expect(permissions).not.toContainText(
        'Not available on Windows yet',
      );
    } else {
      await expect(permissions).toContainText(`Not available on ${name} yet`);
      await expect(permissions).toContainText(
        `Hearing one application, instead of or beside your microphone, is not available on ${name} yet.`,
      );
      await expect(permissions).not.toContainText('macOS-only');
    }
    await expect(permissions).not.toContainText('Screen & System Audio');
    await page.waitForTimeout(650);
    await page.getByRole('button', { name: 'Next: First session' }).click();
    await expect(
      page.getByRole('region', { name: 'How a live session starts and stops' }),
    ).not.toContainText('your Mac');
  });

  test(`${name}: the session start says what it hears, and the call prompt setting says it is not available`, async ({
    page,
  }) => {
    await standIn(page, `/?platform=${os}&live`);
    await expect(
      page.getByRole('button', { name: 'Start live session' }),
    ).toBeVisible();
    // The platform's wording is one click away, in the details under the
    // heading.
    await session(page).locator('.session-ready-details > summary').click();
    await expect(session(page).locator('.session-ready-details')).toContainText(
      os === 'windows'
        ? 'On Windows, live sessions hear your microphone and, as a second stream, system audio: every app except TalkQTE, including the one your call is in. Windows does not ask before an app hears this, so starting a session is the only consent step.'
        : `On ${name}, live sessions hear your microphone only: with headphones, that is your side of a call. Hearing another application is not available on ${name} yet.`,
    );
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    const settingsNav = page.getByRole('navigation', {
      name: 'Settings sections',
    });
    await settingsNav
      .getByRole('link', { name: 'Capture & prompts', exact: true })
      .click();
    const setting = page.getByRole('region', { name: 'When a call starts' });
    await expect(setting).toContainText(`Not available on ${name} yet.`);
    await expect(setting.getByRole('checkbox')).toHaveCount(0);
    const menuBar = page.getByRole('region', { name: 'Menu bar and login' });
    await expect(menuBar).toContainText(`Not available on ${name} yet`);
    await expect(menuBar.getByRole('checkbox')).toHaveCount(0);
    await settingsNav
      .getByRole('link', { name: 'Meetings & storage', exact: true })
      .click();
    const saved = page.getByRole('region', { name: 'Saved settings' });
    await expect(saved).toContainText(
      os === 'windows'
        ? 'Keys stay in Windows Credential Manager'
        : 'Keys stay in your desktop keyring',
    );
    await expect(saved).not.toContainText('Mac');
    await settingsNav
      .getByRole('link', { name: 'Cues & companion', exact: true })
      .click();
    await expect(
      page.getByText(/Highlights questions asked of you by name/),
    ).toContainText('Saved on this computer.');
  });

  test(`${name}: where audio and meetings are kept says this computer, never this Mac`, async ({
    page,
  }) => {
    await standIn(page, `/?platform=${os}&live`);
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    const settingsNav = page.getByRole('navigation', {
      name: 'Settings sections',
    });
    await settingsNav
      .getByRole('link', { name: 'Capture & prompts', exact: true })
      .click();
    const recordHelp = page.locator('#record-audio-help');
    await expect(recordHelp).toContainText(
      'kept with its meeting, only on this computer, never uploaded by TalkQTE',
    );
    await expect(recordHelp).not.toContainText('Mac');
    await settingsNav
      .getByRole('link', { name: 'Meetings & storage', exact: true })
      .click();
    const meetings = page.locator('#settings-meetings');
    await expect(meetings).toContainText(
      'and then only on this computer. Saved meetings are not encrypted',
    );
    await expect(meetings).not.toContainText('this Mac');
    await expect(meetings).toContainText(
      'and system backups may keep copies after you delete them',
    );
    await expect(meetings).not.toContainText('Time Machine');
    await meetings.getByText('What is saved and where').click();
    await expect(meetings.locator('code')).toHaveText(
      os === 'windows'
        ? '%APPDATA%\\com.talkqte.desktop\\meetings'
        : '~/.local/share/com.talkqte.desktop/meetings',
    );
    await expect(meetings).toContainText('readable only by your account.');
    await expect(meetings).not.toContainText('Library/Application Support');
    await expect(meetings).not.toContainText('FileVault');
    await settingsNav
      .getByRole('link', { name: 'Privacy & setup', exact: true })
      .click();
    const privacy = page.locator('#settings-privacy');
    await expect(privacy).toContainText(
      'saved on this computer as Meetings & storage says',
    );
    await expect(privacy).toContainText(
      'Audio is kept there only when local audio recording is on.',
    );
    await expect(privacy).not.toContainText('this Mac');
  });
}

test('macOS: no platform note at the session start, and setup reads as before', async ({
  page,
}) => {
  await standIn(page, '/?keys=none');
  const setup = page.locator('.onboarding-flow');
  await expect(setup).toContainText('Alpha · macOS');
  await expect(setup).toContainText(
    'TalkQTE sits beside your meeting on macOS and surfaces one short, source-backed cue when a moment matters.',
  );
  await expect(setup).toContainText('go from your Mac to those providers');
  await expect(page.getByLabel(/build does$/)).toHaveCount(0);

  await standIn(page, '/?live');
  await expect(
    page.getByRole('button', { name: 'Start live session' }),
  ).toBeVisible();
  await expect(session(page)).not.toContainText('microphone only');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  await expect(
    page.getByRole('checkbox', {
      name: 'Offer in the companion when a call seems to start',
    }),
  ).toBeVisible();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Meetings & storage', exact: true })
    .click();
  const meetings = page.locator('#settings-meetings');
  await expect(meetings).toContainText(
    'and backups such as Time Machine may keep copies after you delete them',
  );
  await expect(meetings.locator('code')).toHaveText(
    '~/Library/Application Support/com.talkqte.desktop/meetings',
  );
  await expect(meetings).toContainText(
    'readable only by your account (FileVault encrypts the disk).',
  );
});

test('Windows setup has no automated accessibility violations on its platform-specific steps', async ({
  page,
}) => {
  await standIn(page, '/?platform=windows&keys=none');
  const setup = page.locator('section.onboarding-flow');
  await expect(
    setup.getByRole('heading', {
      level: 1,
      name: 'One quiet cue beside your live call',
    }),
  ).toBeVisible();
  for (const next of [
    'Next: Your keys',
    'Next: Permissions',
    'Next: First session',
    null,
  ]) {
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
    expect(result.violations, `before ${next}`).toEqual([]);
    await page.waitForTimeout(650);
    if (next) await setup.getByRole('button', { name: next }).click();
  }
});
