// Rolling UI/UX pass 2: the live header after transcription ends, readable
// saved meeting notes with working transcript citations, and the folded
// Fireflies replacement key. Fictional fixtures only: no provider, account,
// microphone or network request.
import { expect, test, type Page } from '@playwright/test';
import { standIn } from './fixtures/stand-in';
import type {} from './fixtures/native-meeting-history';

test('after transcription stops, the header says the session ended, offers no Pause, and both errors share one style', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await standIn(page, '/?live-from-keys');
  await page
    .getByRole('button', { name: 'Start live session', exact: true })
    .click();
  await page.evaluate(() => {
    window.liveTest.publish({
      elapsedMs: 65_000,
      transcription: { provider: 'Deepgram', stopped: 'auth' },
    });
    window.captureTest.send({
      phase: 'unavailable',
      issue: 'keyRejected',
      approved: null,
    });
  });
  const session = page.getByRole('region', { name: 'Session', exact: true });
  await expect(
    session.getByRole('heading', { level: 1, name: 'Live session ended' }),
  ).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Pause cues', exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Stop live session', exact: true }),
  ).toBeVisible();
  // The microphone is released a moment after the session ends; until then
  // it says it is closing, never live signal beside "Live session ended".
  const microphone = page.getByRole('region', {
    name: 'Microphone',
    exact: true,
  });
  await expect(microphone.getByRole('status').first()).toHaveText('Closing');
  await expect(microphone).not.toContainText('Signal detected');

  const transcriptAlert = session.locator('.session-alert-row p[role="alert"]');
  const cueAlert = page.locator('.processing-message.is-issue');
  await expect(transcriptAlert).toBeVisible();
  await expect(cueAlert).toBeVisible();
  for (const prop of ['background-color', 'border-top-color', 'font-size']) {
    const [a, b] = await Promise.all([
      transcriptAlert.evaluate(
        (el, p) => getComputedStyle(el).getPropertyValue(p),
        prop,
      ),
      cueAlert.evaluate(
        (el, p) => getComputedStyle(el).getPropertyValue(p),
        prop,
      ),
    ]);
    expect(b, prop).toBe(a);
  }
  // The error surface is the documented tint, not a missing token.
  expect(
    await transcriptAlert.evaluate(
      (el) => getComputedStyle(el).backgroundColor,
    ),
  ).toBe('rgb(253, 243, 240)');
});

const NOTES = [
  '## Meeting notes',
  '',
  "Written by a model from this meeting's transcript. Each item ends with the lines it came from; check them before relying on it.",
  '',
  '### Decisions',
  '',
  '- Replace the orchard gate latch. (transcript 0:09)',
  '',
  '### Action items',
  '',
  '- Price the latch. Owner: Sam. Due: Friday. (transcript 0:09, 7:59)',
].join('\n');

async function openSavedMeeting(page: Page) {
  await standIn(page);
  await page.evaluate((meetingNotes) => {
    window.historyTest.add({
      title: 'Orchard planning',
      startedAtMs: 1_700_000_000_000,
      durationMs: 60_000,
      sources: 'microphone',
      notes: '',
      meetingNotes,
      cues: [],
      transcript: [
        { atMs: 1_000, text: 'Fictional: the gate needs a latch.' },
        { atMs: 9_000, text: 'Fictional: Sam will price it by Friday.' },
      ],
    });
  }, NOTES);
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await page.getByRole('button', { name: /^Orchard planning/ }).click();
  return page.getByRole('region', { name: 'Meeting notes', exact: true });
}

test('saved meeting notes read as notes and their transcript times go to the line', async ({
  page,
}) => {
  const section = await openSavedMeeting(page);
  const notes = section.locator(':scope > .notes-markdown');
  // What is stored is unchanged; only its presentation differs.
  await expect(notes).toHaveAttribute('data-markdown', NOTES);
  await expect(notes).not.toContainText('##');
  await expect(
    notes.getByRole('heading', { name: 'Action items', level: 4 }),
  ).toBeVisible();
  await expect(notes.getByRole('listitem')).toHaveCount(2);

  // 7:59 has no transcript line, so it stays plain text.
  await expect(
    notes.getByRole('button', { name: 'Transcript 7:59' }),
  ).toHaveCount(0);
  await expect(notes).toContainText('0:09, 7:59');

  const cite = notes.getByRole('button', { name: 'Transcript 0:09' }).first();
  await cite.focus();
  await page.keyboard.press('Enter');
  const line = page.getByText('Fictional: Sam will price it by Friday.');
  await expect(line).toBeFocused();
  await expect(line).toBeInViewport();
});

test('with a saved Fireflies key, reconnecting leads and a different key is one step away', async ({
  page,
}) => {
  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-fireflies-host.ts',
      ),
    });
  });
  await page.goto('/?ffMode=restartSaved&ffTotal=4&keys=set');
  await page.waitForFunction(() => !!window.firefliesHostTest);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Integrations', exact: true })
    .click();
  const card = page.locator('article[data-provider="fireflies"]');
  await expect(
    card.getByRole('button', { name: 'Reconnect using saved Keychain key' }),
  ).toBeVisible();
  const replacement = card.getByLabel('Replacement Fireflies API key');
  await expect(replacement).toBeHidden();
  const summary = card.locator('summary', { hasText: 'Use a different key' });
  await summary.focus();
  await page.keyboard.press('Enter');
  await expect(replacement).toBeVisible();

  // The paused continual-sync switch says why it cannot be used.
  await expect(
    card.getByRole('switch', {
      name: /Opt-in continual local archive sync \(Fireflies\)/,
    }),
  ).toHaveAccessibleDescription('Reconnect Fireflies first.');
});

test('Settings groups are named by headings in the interface font, not eyebrows', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  const label = page.locator('.settings-subgroup-label', {
    hasText: 'Call detection',
  });
  await expect(label).toHaveCSS('text-transform', 'none');
  await expect(label).toHaveCSS('font-weight', '600');
});
