// The live call says what is true, in words a person can see: in the
// companion's bar when five or six controls fill it, and in the notebook's
// header and transcript. Fictional stand-in only: no microphone, provider or
// network request.
import { expect, test, type Page } from '@playwright/test';
import { standIn, startLive } from './fixtures/stand-in';
import type { LiveList, Segment } from '../src/lib/types';

const lines = (count: number): Segment[] =>
  Array.from({ length: count }, (_, index) => ({
    id: `w${index}`,
    atMs: 9_000 * (index + 1),
    speaker: index % 2 ? 'You' : 'Them',
    text: `Fictional line ${index} about the orchard gate.`,
  }));
const list: LiveList = {
  phase: 'waiting',
  sections: ['topic'],
  items: [],
};

async function open(page: Page, width: number, height: number, path: string) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width, height });
  await standIn(page, path);
  await startLive(page);
}
const publish = (page: Page, value: Record<string, unknown>) =>
  page.evaluate((value) => window.liveTest.publish(value as never), value);

/** The words a person sees under the bar's glyphs, each whole and inside the
 * status area, and where everything else in the bar is. */
const bar = (page: Page) =>
  page.locator('header.companion-bar').evaluate((header) => {
    const status = header.querySelector('.companion-status')!;
    const area = status.getBoundingClientRect();
    const glyphs = Math.max(
      ...[...status.querySelectorAll('svg')].map(
        (glyph) => glyph.getBoundingClientRect().bottom,
      ),
    );
    const under = [
      ...status.querySelectorAll<HTMLElement>(
        'strong, [role="status"], .companion-screen',
      ),
    ].filter((element) => element.getBoundingClientRect().width > 2);
    return {
      under: under.map((element) => {
        const copy = element.cloneNode(true) as HTMLElement;
        copy
          .querySelectorAll('.visually-hidden')
          .forEach((hidden) => hidden.remove());
        return copy.textContent!.trim();
      }),
      whole: under.every((element) => {
        const box = element.getBoundingClientRect();
        return (
          element.scrollWidth <= element.clientWidth + 1 &&
          box.right <= area.right + 0.5 &&
          box.bottom <= area.bottom + 0.5 &&
          box.top >= glyphs - 1
        );
      }),
      places: [
        ...header.querySelectorAll('.companion-control, .companion-capture'),
      ]
        .slice(0, 1)
        .concat([...header.querySelectorAll('.companion-control')])
        .map((element) => {
          const { x, y, width, height } = element.getBoundingClientRect();
          return [x, y, width, height].map(Math.round);
        }),
      scrolls:
        document.documentElement.scrollHeight > innerHeight ||
        document.documentElement.scrollWidth > innerWidth,
    };
  });

for (const notes of [false, true])
  test(`with ${notes ? 'six' : 'five'} controls the bar says in a word why no cue comes, whole, and moves nothing`, async ({
    page,
  }) => {
    await open(page, 320, 76, '/?window=cue&live');
    const on = {
      transcription: { provider: 'Deepgram', audioApproved: true },
      modelProvider: 'Anthropic',
      model: 'on',
      modelIssue: null,
      cuesPaused: false,
      screenReading: undefined,
    };
    await publish(page, {
      ...on,
      transcript: lines(4),
      liveList: list,
      ...(notes ? { preparedNotes: { notes: 'Fictional point.' } } : {}),
    });
    await expect(page.locator('.companion-control')).toHaveCount(notes ? 6 : 5);
    await page.evaluate(() => document.fonts.ready);
    const before = await bar(page);
    expect(before.under).toEqual([]);

    const states: [string, Record<string, unknown>, string, string][] = [
      ['paused', { cuesPaused: true }, 'Cues off', 'Cues off'],
      // As the app reports cues the person turned off: the session's audio
      // stays approved, and no model connection is named.
      [
        'turned off',
        { model: undefined },
        'Off',
        'Cues off: no lines go to Anthropic; transcription continues.',
      ],
      [
        'a limit',
        { model: 'stopped', modelIssue: 'keyRateLimited' },
        'Limit',
        'Anthropic is limiting requests for your API key',
      ],
      [
        'an error',
        { model: 'stopped', modelIssue: 'keyRejected' },
        'Error',
        'Anthropic did not accept your API key',
      ],
      [
        'an error, then Pause',
        { model: 'stopped', modelIssue: 'keyRejected', cuesPaused: true },
        'Error',
        'Anthropic did not accept your API key',
      ],
    ];
    for (const [name, value, word, spoken] of states)
      for (const reading of [false, true]) {
        await publish(page, {
          ...on,
          ...value,
          ...(reading ? { screenReading: 'reading' } : {}),
        });
        const now = await bar(page);
        expect(now.under, name).toEqual([word]);
        expect(now.whole, name).toBe(true);
        expect(now.places, name).toEqual(before.places);
        expect(now.scrolls, name).toBe(false);
        const status = page.locator('.companion-status');
        await expect(status, name).toContainText(spoken);
        // Given way to, never dropped: assistive technology still hears it.
        if (reading)
          await expect(status, name).toContainText(
            'Reading the meeting window on this Mac',
          );
      }

    // What is not captured comes before why no cue comes.
    await publish(page, {
      ...on,
      model: 'stopped',
      modelIssue: 'keyRejected',
      screenReading: 'reading',
    });
    await page.evaluate(() =>
      window.microphoneTest.send({ status: 'error', canStart: true }),
    );
    await expect.poll(async () => (await bar(page)).under).toEqual(['No mic']);
    await page.evaluate(() =>
      window.microphoneTest.send({ status: 'listening', activity: 'active' }),
    );
    await publish(page, { ...on, screenReading: 'reading' });
    await expect.poll(async () => (await bar(page)).under).toEqual(['Screen']);
    // A session that started with the call says so, until the meeting window is
    // read: that matters more, and assistive technology hears both.
    for (const reading of [false, true]) {
      await publish(page, {
        ...on,
        autoStarted: true,
        screenReading: reading ? 'reading' : undefined,
      });
      await expect
        .poll(async () => (await bar(page)).under)
        .toEqual([reading ? 'Screen' : 'Live']);
      const now = await bar(page);
      expect(now.whole).toBe(true);
      expect(now.places).toEqual(before.places);
      expect(now.scrolls).toBe(false);
      await expect(page.locator('.companion-status')).toContainText(
        'Listening: the session started when the call began',
      );
    }
    // Why no cue comes matters more.
    await publish(page, { ...on, autoStarted: true, cuesPaused: true });
    await expect
      .poll(async () => (await bar(page)).under)
      .toEqual(['Cues off']);
  });

for (const [name, extra] of [
  ['the plain bar', {}],
  ['a full bar', { liveList: list, model: 'stopped', modelIssue: 'billing' }],
] as const)
  test(`a microphone lost while call audio carries on reads No mic until the session ends: ${name}`, async ({
    page,
  }) => {
    await open(page, 320, 76, '/?window=cue&live');
    await publish(page, {
      transcription: { provider: 'Deepgram', audioApproved: true },
      modelProvider: 'Anthropic',
      model: 'on',
      screenReading: 'reading',
      ...extra,
    });
    await page.evaluate(() => document.fonts.ready);
    const before = await bar(page);
    await publish(page, {
      sources: {
        microphone: false,
        application: 'System audio',
        applicationAttached: true,
        microphoneUnavailable: 'disconnected',
      },
    });
    // The device is released a moment later; the word does not change.
    for (const status of ['error', 'stopping', 'off'] as const) {
      await page.evaluate(
        (status) => window.microphoneTest.send({ status, canStart: true }),
        status,
      );
      await expect(
        page.getByRole('img', { name: 'Call audio on' }),
      ).toBeVisible();
      const now = await bar(page);
      expect(now.under, status).toEqual(['No mic']);
      expect(now.whole, status).toBe(true);
      expect(now.places.slice(1), status).toEqual(before.places.slice(1));
      expect(now.scrolls, status).toBe(false);
      // Assistive technology hears the whole state.
      await expect(
        page.locator('header.companion-bar').getByRole('status'),
      ).toContainText('Call audio only · microphone unavailable');
    }
    await publish(page, { status: 'ended', live: false });
    await expect(page.getByText('No mic')).toHaveCount(0);
  });

test('where audio is transcribed is said as it is, also with cues off and after Stop', async ({
  page,
}) => {
  await open(page, 1320, 880, '/?live&processor&hosted&lab');
  await publish(page, { transcript: lines(4) });
  await page.getByRole('tab', { name: /Transcript/ }).click();
  const heading = page.locator('.transcript-toolbar p');
  const routing = page.locator('.microphone-disclosures > p').first();
  await page.getByText('Routing, input & transcript saving').click();
  // Before the review nothing is transcribed.
  await expect(heading).toHaveText(
    'Your microphone · transcribed by Deepgram once cue processing is enabled',
  );
  await expect(routing).toContainText(
    'Your microphone is sent to Deepgram once cue processing is enabled; until then nothing is transcribed.',
  );

  await page.getByRole('button', { name: 'Review processing' }).click();
  await page.getByRole('button', { name: 'Review selected sources' }).click();
  await page.getByRole('button', { name: 'Enable for this session' }).click();
  const isSaid = async () => {
    await expect(heading).toHaveText(
      'Your microphone · transcribed by Deepgram',
    );
    await expect(routing).toContainText(
      'Your microphone is sent to Deepgram for transcription.',
    );
    await expect(routing).not.toContainText('nothing is transcribed');
  };
  await isSaid();
  await page.getByRole('button', { name: 'Turn off cues' }).click();
  await expect(
    page.getByRole('button', { name: 'Review processing' }),
  ).toBeVisible();
  await isSaid();
  // Cues that stopped on an error leave the audio as it is.
  await page.evaluate(() =>
    window.liveTest.setProcessing({
      phase: 'unavailable',
      issue: 'keyRejected',
    }),
  );
  await isSaid();
  await publish(page, { status: 'ended' });
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await expect(heading).toHaveText('Your microphone · transcribed by Deepgram');
});

test('with both sources heard the transcript heading says who transcribes it', async ({
  page,
}) => {
  await open(page, 1320, 880, '/?live&processor&hosted');
  const sources = {
    microphone: true,
    application: 'System audio',
    applicationAttached: true,
  };
  await publish(page, { transcript: lines(4), sources });
  await page.getByRole('tab', { name: /Transcript/ }).click();
  const heading = page.locator('.transcript-toolbar p');
  await expect(heading).toHaveText(
    'You: your microphone · Them: system audio · transcribed by Deepgram. The labels say where a line was heard, not who said it.',
  );
  await publish(page, {
    sources: {
      ...sources,
      microphone: false,
      microphoneUnavailable: 'disconnected',
    },
  });
  await expect(heading).toHaveText(
    'Them: system audio · transcribed by Deepgram. Your microphone is not heard.',
  );
});

for (const reason of ['callEnded', 'noSpeech'] as const)
  test(`the card that offers to stop (${reason}) says Keep going, not that anything is recorded`, async ({
    page,
  }) => {
    await open(page, 320, 232, '/?window=cue&live');
    await publish(page, {
      callEndPrompt: { id: 31, reason, autoSaveMinutes: 1 },
    });
    const card = page.locator('.call-end-prompt');
    await expect(card).not.toContainText(/record/i);
    await card.getByRole('button', { name: 'Keep going', exact: true }).click();
    await expect(card).toHaveCount(0);
    expect(
      await page.evaluate(() => window.captureTest.callEndPromptAnswers),
    ).toEqual([{ id: 31, answer: 'keepRecording' }]);
    expect(await page.evaluate(() => window.liveTest.session().status)).toBe(
      'running',
    );
  });

for (const width of [1320, 900, 390])
  test(`at ${width}px the header says once that audio is recorded, and where`, async ({
    page,
  }) => {
    await open(page, width, 880, '/?live&processor&hosted');
    const header = page.locator('.live-header-shell');
    const said = async () =>
      (await header.innerText()).match(/record(ed|ing)\b/gi) ?? [];
    await expect(header).toContainText('Your microphone · audio not recorded');
    await publish(page, { recordAudio: true, recording: { on: true } });
    const mark = header.getByText('Recording audio on this Mac');
    for (const cuesPaused of [false, true]) {
      await publish(page, { cuesPaused });
      await expect(mark).toBeInViewport({ ratio: 1 });
      expect(await said()).toEqual(['Recording']);
    }
    // Opened, the details still say where it stays and that it stays there.
    await header.getByText('Routing, input & transcript saving').click();
    await expect(header).toContainText(
      'TalkQTE keeps a recording of it on this Mac only.',
    );
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(width);
  });

test('Previous and Next stay on one row together at every width', async ({
  page,
}) => {
  await open(page, 1320, 880, '/?live&processor&hosted');
  await publish(page, { transcript: lines(12) });
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await page.getByLabel('Find in live transcript').fill('orchard');
  const row = page.locator('.live-find');
  await expect(row.getByRole('button', { name: 'Next' })).toBeEnabled();
  for (let width = 1480; width >= 360; width -= 40) {
    await page.setViewportSize({ width, height: 880 });
    // Read together, once the panels have settled on the new width.
    await expect(async () => {
      const { previous, next, area } = await row.evaluate((element) => {
        const [previous, next] = [
          ...element.querySelectorAll('button[data-steps]'),
        ].map((button) => button.getBoundingClientRect());
        return { previous, next, area: element.getBoundingClientRect() };
      });
      expect(Math.abs(previous.y - next.y)).toBeLessThanOrEqual(1);
      expect(next.left).toBeGreaterThan(previous.right);
      expect(next.left - previous.right).toBeLessThan(24);
      expect(next.right).toBeLessThanOrEqual(area.right + 1);
    }, `${width}px`).toPass({ timeout: 2_000 });
  }
});
