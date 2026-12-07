import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';
import type { LiveStatus } from '../src/lib/types';
import { standIn } from './fixtures/stand-in';

// Fictional own-key readiness & redesign regression checks: no capture,
// provider request or model.
for (const width of [320, 390, 1320]) {
  test(`ready Notebook keeps Start and its sending disclosure together at ${width}px`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await standIn(page, '/?live-from-keys');
    await expect(
      page.getByRole('heading', { name: 'Ready for a meeting', exact: true }),
    ).toBeVisible();
    const session = page.getByRole('region', { name: 'Session', exact: true });
    const start = session.getByRole('button', { name: 'Start live session' });
    await expect(start).toBeInViewport();
    await expect(start).toBeEnabled();
    await expect(session).not.toContainText(
      /Nothing is captured until you start a live session\.|Audio & headphones tip/,
    );
    // One line under the heading says where audio and lines go; the full
    // wording, recording off and what Start and Stop do are one click away.
    const details = session.locator('.session-ready-details');
    const summary = details.locator('summary');
    await expect(summary).toBeVisible();
    await expect(summary).toContainText(
      'Sends audio to Deepgram, recent lines to Anthropic',
    );
    await expect(summary).not.toContainText('Recording on');
    await expect(details).not.toHaveAttribute('open');
    await expect(session).not.toContainText('Audio is being kept');
    // The heading, its line and Start sit in one band above the agenda.
    const startBox = (await start.boundingBox())!;
    const summaryBox = (await summary.boundingBox())!;
    if (width > 760)
      expect(summaryBox.y).toBeLessThan(startBox.y + startBox.height);
    await summary.focus();
    await page.keyboard.press('Enter');
    await expect(details).toHaveAttribute('open', '');
    await expect(
      details.getByText(
        'Start sends session audio to Deepgram; recent lines to Anthropic.',
        { exact: true },
      ),
    ).toBeVisible();
    await expect(
      details.getByText('Audio recording off.', { exact: true }),
    ).toBeVisible();
    await expect(details).toContainText(
      'Start begins capture and processing immediately.',
    );
    await expect(details).toContainText(
      'Stop the live session in the notebook or the menu bar',
    );
    // With no notes selected as prior context there is nothing more to send.
    await expect(details).not.toContainText(
      'Separately approved prior context',
    );
    await page.keyboard.press('Enter');
    await expect(details).not.toHaveAttribute('open');
    const disclosure = summary;
    await expect(disclosure).toBeFocused();
    await expect(session.getByRole('button', { name: /Export/ })).toHaveCount(
      0,
    );
    await expect(
      page.getByRole('button', { name: 'Cue appearance and timing' }),
    ).toHaveCount(0);
    await expect(page.locator('.companion')).toContainText(
      'Anthropic offers a cue here only when it helps.',
    );
    await expect(page.locator('.notebook-body')).not.toContainText(
      /phrase rules only|Only leaves if/,
    );
    await expect(page.locator('.focus-disclosure')).not.toHaveAttribute('open');
    await expect(page.locator('.context-disclosure')).not.toHaveAttribute(
      'open',
    );
    // Ready + Ask stays quiet with no disabled composer or 64 KiB technical wall.
    await page.getByRole('tab', { name: 'Ask', exact: true }).click();
    await expect(
      page.getByRole('heading', {
        name: 'Ask after the conversation starts',
        exact: true,
      }),
    ).toBeVisible();
    await expect(
      page.getByRole('textbox', { name: 'Your question' }),
    ).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'Send' })).toHaveCount(0);
    await page.getByRole('tab', { name: 'Notes', exact: true }).click();
    // Sidebar footer mounts BuildVersion (never hardcoded 0.1 · alpha).
    await expect(page.locator('.meeting-list')).not.toContainText(
      '0.1 · alpha',
    );
    if (width > 760) {
      await expect(page.locator('.build-version')).toContainText(
        '0.1.0 · 1234567',
      );
      await expect(
        page.locator('.build-version details, .build-version button'),
      ).toHaveCount(0);
    }
    // Export stays hidden when nothing exists and appears as Export Markdown… once notes are typed.
    const exportMarkdown = page.getByRole('button', {
      name: 'Export Markdown…',
      exact: true,
    });
    await expect(exportMarkdown).toHaveCount(0);
    const notes = page.getByRole('textbox', {
      name: 'Meeting notes',
      exact: true,
    });
    await notes.fill(
      'Fictional preparation: ask about the garden access route.',
    );
    await expect(exportMarkdown).toBeEnabled();
    await exportMarkdown.press('Enter');
    const review = page.getByRole('dialog', { name: 'Review your export' });
    await expect(review).toContainText(
      'Fictional preparation: ask about the garden access route.',
    );
    await page.keyboard.press('Escape');
    await expect(exportMarkdown).toBeFocused();
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(width);
    // Starting stays a direct keyboard action, and active-session safety remains visible.
    await start.focus();
    await page.keyboard.press('Enter');
    await expect(
      page
        .getByRole('button', { name: 'Stop live session', exact: true })
        .first(),
    ).toBeEnabled();
    await expect(exportMarkdown).toHaveCount(0);
    await expect(
      page.getByRole('heading', {
        name: 'Live session in progress',
        exact: true,
      }),
    ).toBeVisible();
  });
}

test('Processing details mention prior context only once notes are selected', async ({
  page,
}) => {
  await standIn(page, '/?live-from-keys');
  const session = page.getByRole('region', { name: 'Session', exact: true });
  const details = session.locator('.session-ready-details');
  await details.locator('summary').click();
  await expect(details).not.toContainText('Separately approved prior context');
  const panel = page.getByRole('region', { name: 'Prior context' });
  await panel.locator('summary').click();
  await panel.getByRole('button', { name: 'Add notes from files' }).click();
  const chooser = page.getByRole('dialog', { name: /Choose notes/ });
  await chooser.getByRole('checkbox').nth(0).check();
  await chooser.getByRole('button', { name: /^Import/ }).click();
  await expect(panel.locator('summary')).toContainText('1 note selected');
  await expect(details).toContainText(
    'Separately approved prior context can also be sent under its processing review.',
  );
});

test('Transcript and Ask cross-link cleanly, highlight cited lines, and Settings groups stay accessible', async ({
  page,
}) => {
  await standIn(page, '/?live&processor&keys=set');
  await page
    .getByRole('button', { name: 'Start live session', exact: true })
    .click();
  await page.evaluate(() => {
    window.liveTest.publish({
      transcript: [
        {
          id: 'qa-0',
          atMs: 5_000,
          speaker: 'You',
          text: 'Fictional opening line about the greenhouse schedule.',
        },
        {
          id: 'qa-1',
          atMs: 12_000,
          speaker: 'Them',
          text: 'We chose a Saturday greenhouse check.',
        },
      ],
    });
  });

  // Transcript links directly to Ask.
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await expect(
    page.getByRole('button', { name: 'Ask about transcript' }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Ask about transcript' }).click();
  await expect(
    page.getByRole('tab', { name: 'Ask', exact: true }),
  ).toHaveAttribute('aria-selected', 'true');
  await expect(page.locator('#ask-scope')).toContainText(
    'Uses all 2 available transcript lines from this session, plus 0 prior exchanges.',
  );
  await page.getByText('Transcript scope and cost').click();
  await expect(page.locator('#ask-scope')).toContainText(
    'The complete serialized request must fit 512 KiB and its cost limit.',
  );

  // Ask links back to Transcript.
  await page.getByRole('button', { name: 'View transcript' }).click();
  await expect(page.getByRole('tab', { name: /Transcript/ })).toHaveAttribute(
    'aria-selected',
    'true',
  );

  // Ended session promotes outcome-named Export Markdown… in ended actions.
  await page
    .getByRole('button', { name: 'Stop live session', exact: true })
    .first()
    .click();
  await page.getByRole('button', { name: /^End (and save|meeting)$/ }).click();
  await page.evaluate(() => window.captureTest.finishStop());
  await expect(
    page.getByRole('button', { name: 'Export Markdown…', exact: true }),
  ).toBeEnabled();

  // Grouped Settings keeps 6 clear sections and passes axe checks.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const settingsNav = page.getByRole('navigation', {
    name: 'Settings sections',
  });
  await expect(settingsNav.getByRole('link')).toHaveCount(6);
  const axe = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .disableRules(['color-contrast'])
    .analyze();
  expect(axe.violations).toEqual([]);
});

// Override only a fictional IPC status reply, then use the existing key-change
// event to make the actual notebook refresh. No provider or native call runs.
async function publishLiveStatus(page: Page, status: LiveStatus) {
  await page.evaluate(async (next) => {
    const internals = (
      window as typeof window & {
        __TAURI_INTERNALS__: {
          invoke: (
            command: string,
            args?: Record<string, unknown>,
          ) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const invoke = internals.invoke.bind(internals);
    internals.invoke = (command, args) =>
      command === 'live_status' ? Promise.resolve(next) : invoke(command, args);
    await window.providerKeysTest.emitStatus({
      anyMissing: false,
      deepgram: { state: 'set', verified: true },
      anthropic: { state: 'set', verified: true },
    });
  }, status);
}

for (const example of [
  {
    name: 'changed providers',
    transcription: 'ElevenLabs',
    cueProvider: 'Gemini',
    compact: 'Sends audio to ElevenLabs, recent lines to Gemini',
    expected:
      'Start sends session audio to ElevenLabs; recent lines to Gemini.',
  },
  {
    name: 'transcription only',
    transcription: 'Deepgram',
    cueProvider: null,
    compact: 'Sends audio to Deepgram',
    expected: 'Start sends session audio to Deepgram.',
  },
  {
    name: 'cues only',
    cueProvider: 'OpenAI',
    compact: 'Sends recent lines to OpenAI',
    expected: 'Start sends recent lines to OpenAI.',
  },
  {
    name: 'capture without cloud destinations',
    compact: null,
    expected: 'Start begins session capture.',
  },
]) {
  test(`Start summary names the actual data and destinations: ${example.name}`, async ({
    page,
  }) => {
    await standIn(page, '/?live&keys=set');
    await publishLiveStatus(page, {
      available: true,
      reason: null,
      transcription: example.transcription,
      cueProvider: example.cueProvider,
    });
    const session = page.getByRole('region', { name: 'Session', exact: true });
    const details = session.locator('.session-ready-details');
    const summary = details.locator('summary');
    if (example.compact)
      await expect(
        summary.getByText(example.compact, { exact: true }),
      ).toBeVisible();
    else await expect(summary).toHaveText('Processing details');
    await expect(
      session.getByRole('button', { name: 'Start live session', exact: true }),
    ).toBeEnabled();
    await summary.click();
    await expect(
      details.getByText(example.expected, { exact: true }),
    ).toBeVisible();
    await expect(details).toContainText(
      'Stop the live session in the notebook or the menu bar',
    );
    if (!example.transcription)
      await expect(details).not.toContainText('transcription continues');
    if (!example.cueProvider)
      await expect(details).not.toContainText('Pause cues');
    if (example.name === 'changed providers') {
      await publishLiveStatus(page, {
        available: true,
        reason: null,
        transcription: 'Deepgram',
        cueProvider: 'OpenAI',
      });
      await expect(
        summary.getByText('Sends audio to Deepgram, recent lines to OpenAI', {
          exact: true,
        }),
      ).toBeVisible();
      await expect(
        details.getByText(
          'Start sends session audio to Deepgram; recent lines to OpenAI.',
          { exact: true },
        ),
      ).toBeVisible();
      await expect(
        session.getByText(example.expected, { exact: true }),
      ).toHaveCount(0);
      await expect(details).toHaveAttribute('open', '');
      await summary.click();
      await page.evaluate(() => window.liveTest.publish({ recordAudio: true }));
      // Recording on stays in view with the details closed.
      await expect(
        summary.getByText('Recording on · let the others know', {
          exact: true,
        }),
      ).toBeVisible();
      await expect(details).not.toHaveAttribute('open');
      await expect(page.getByRole('dialog')).toHaveCount(0);
    }
  });
}

test('an unavailable status removes the start summary instead of retaining old destinations', async ({
  page,
}) => {
  await standIn(page, '/?live&keys=set');
  const compact = page.getByText(
    'Sends audio to Deepgram, recent lines to Anthropic',
    { exact: true },
  );
  await expect(compact).toBeVisible();
  await publishLiveStatus(page, {
    available: false,
    reason: 'Fictional provider configuration unavailable.',
  });
  await expect(
    page.getByRole('button', { name: 'Start live session', exact: true }),
  ).toHaveCount(0);
  await expect(compact).toHaveCount(0);
  await expect(
    page.getByText(
      'Start sends session audio to Deepgram; recent lines to Anthropic.',
      { exact: true },
    ),
  ).toHaveCount(0);
  await expect(page.locator('.session-ready-details')).toHaveCount(0);
});
