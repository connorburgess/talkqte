// The "Mentioned you" setting in Settings, and the notebook Transcript tab's
// turn look, which matches the companion's live transcript peek. Fictional
// stand-in fixtures only: no microphone, provider or network request.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type { Segment } from '../src/lib/types';

async function openNotebook(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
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
  await page.goto('/?keys=set');
  await page.waitForFunction(() => !!window.liveTest);
}

test('Mentioned you is off by default, says it is experimental, and turns on', async ({
  page,
}) => {
  await openNotebook(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Cues & companion', exact: true })
    .click();

  const setting = page.getByRole('region', { name: 'Mentioned you' });
  const toggle = setting.getByRole('switch', { name: 'Mentioned you' });
  await expect(toggle).not.toBeChecked();
  await expect(toggle).toHaveAccessibleDescription(
    'Experimental, and often noisy: shows the line when someone says something to you by name, at most once every 3 minutes. Questions put to you by name show either way. Add your name above to use it.',
  );

  await page.getByLabel('Name', { exact: true }).fill('Robin Vale');
  await page.getByLabel('Name', { exact: true }).press('Enter');
  await expect(toggle).toHaveAccessibleDescription(/Uses your name above\.$/);

  await toggle.focus();
  await page.keyboard.press('Space');
  await expect(toggle).toBeChecked();
  await page.keyboard.press('Space');
  await expect(toggle).not.toBeChecked();
});

const line = (
  id: string,
  atMs: number,
  speaker: string,
  text: string,
  partial?: boolean,
): Segment => ({ id, atMs, speaker, text, ...(partial ? { partial } : {}) });

test('Transcript turns read like the companion peek: one name and time above bubbles', async ({
  page,
}) => {
  await openNotebook(page);
  await page.evaluate(() => window.liveTest.start());
  await page.evaluate(
    (transcript) => window.liveTest.publish({ transcript }),
    [
      line(
        'a1',
        1_000,
        'Speaker 1',
        'Fictional: shall we start with the rota?',
      ),
      line('a2', 3_000, 'Speaker 1', 'It needs two more names.'),
      line('a3', 14_000, 'Speaker 1', 'Also the seed order.'),
      line('a4', 16_000, 'You', 'I can take Saturday', true),
    ],
  );

  await page.getByRole('tab', { name: /^Transcript/ }).click();
  const transcript = page.locator('#transcript-panel');
  const turns = transcript.locator('.transcript-segment');
  await expect(turns).toHaveCount(2);

  // One name and time above the run; a pause starts a second bubble.
  const head = turns.nth(0).locator('.transcript-segment-head');
  await expect(head).toHaveText(/Speaker 1\s*0:01–0:14/);
  const bubbles = turns.nth(0).locator('.transcript-paragraph');
  await expect(bubbles).toHaveCount(2);
  const headBox = (await head.boundingBox())!;
  const bubbleBox = (await bubbles.first().boundingBox())!;
  expect(bubbleBox.y).toBeGreaterThanOrEqual(headBox.y + headBox.height - 1);

  // Each bubble has the same border on every side, the band surface, and
  // rounded corners; turns are separated by space, not a rule.
  const look = await bubbles.first().evaluate((el) => {
    const style = getComputedStyle(el);
    return {
      widths: [
        style.borderTopWidth,
        style.borderRightWidth,
        style.borderBottomWidth,
        style.borderLeftWidth,
      ],
      radius: parseFloat(style.borderTopLeftRadius),
      background: style.backgroundColor,
    };
  });
  expect(new Set(look.widths)).toEqual(new Set(['1px']));
  expect(look.radius).toBeGreaterThan(0);
  expect(look.background).not.toBe('rgba(0, 0, 0, 0)');
  await expect(turns.nth(1)).toHaveCSS('border-top-width', '0px');

  // Line ids, the citation targets, are unchanged; a forming line is marked.
  await expect(transcript.locator('#transcript-line-a2')).toHaveText(
    'It needs two more names.',
  );
  const forming = transcript.locator('#transcript-line-a4');
  await expect(forming).toHaveClass(/is-partial/);
  expect(
    await forming.evaluate((el) => getComputedStyle(el, '::after').content),
  ).toBe('"…"');
});
