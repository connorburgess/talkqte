// The bar above the cue in the companion window: what is being captured, as
// a glyph with a dot, and the few controls as quiet icons. Browser checks
// with the live-session stand-in and fictional cues only; they show that
// names, titles and keyboard reach are present, not how VoiceOver reads the
// native window, which is unverified.
import { expect, test, type Locator, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type { MicrophoneSnapshot } from '../src/lib/microphone';
import type { Cue } from '../src/lib/types';

const cue: Cue = {
  id: 'fictional-bar-cue',
  kind: 'Owner',
  question: 'Who will take the first draft of the welcome guide?',
  evidence: 'Someone can take the first draft of the welcome guide.',
  sourceId: 'transcript:fictional-1',
  remainingMs: 18_000,
  totalMs: 18_000,
  held: false,
  resolvedBy: null,
  note: null,
  aboutFocus: false,
};

async function companion(page: Page, live = true) {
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
  await page.goto('/?window=cue&live');
  await page.waitForFunction(() => !!window.liveTest);
  if (live) await page.evaluate(() => window.liveTest.start());
  return page.locator('header.companion-bar');
}

const microphone = (page: Page, state: Partial<MicrophoneSnapshot>) =>
  page.evaluate((value) => window.microphoneTest.send(value), state);

/** WCAG contrast of an element's colour against the bar it sits on. */
const contrast = (element: Locator) =>
  element.evaluate((node) => {
    const channels = (colour: string) =>
      colour
        .match(/[\d.]+/g)!
        .slice(0, 3)
        .map(Number);
    const luminance = (rgb: number[]) => {
      const [r, g, b] = rgb.map((value) => {
        const c = value / 255;
        return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    };
    const bar = luminance(
      channels(
        getComputedStyle(node.closest('.companion-shell')!).backgroundColor,
      ),
    );
    const glyph = luminance(channels(getComputedStyle(node).color));
    return (Math.max(bar, glyph) + 0.05) / (Math.min(bar, glyph) + 0.05);
  });

for (const size of ['standard', 'large'] as const)
  test(`a live session's bar shows capture as a glyph and its controls as named icons, in ${size} text`, async ({
    page,
  }) => {
    const bar = await companion(page);
    await page.evaluate(
      (value) => window.liveTest.setQuestionSize(value),
      size,
    );
    await page.evaluate((value) => window.liveTest.setCue(value), cue);
    for (const width of [320]) {
      await page.setViewportSize({
        width,
        height: size === 'large' ? 276 : 232,
      });
      // Capture is on: a microphone glyph with its dot, and no words.
      const dot = bar.getByRole('img', { name: 'Signal detected' });
      await expect(dot).toBeInViewport({ ratio: 1 });
      await expect(bar.locator('.companion-capture')).toHaveAttribute(
        'title',
        'Mic on · not transcribing yet',
      );
      // The words stay for assistive technology, out of sight.
      const status = bar.getByRole('status');
      await expect(status).toHaveText('Mic on · not transcribing yet');
      expect((await status.boundingBox())!.width).toBeLessThanOrEqual(1);
      // The only visible words are the transcript toggle's line count.
      await expect(bar).toHaveText('Mic on · not transcribing yet0');

      // Four controls: three named icons and the live transcript toggle,
      // which carries a visible line count. None ends the session.
      const controls = bar.locator('.companion-control');
      await expect(controls).toHaveCount(4);
      await expect(
        bar.getByRole('button', { name: /Stop|Turn off/ }),
      ).toHaveCount(0);
      const transcript = bar.getByRole('button', {
        name: 'Live transcript, 0 lines',
        exact: true,
      });
      await expect(transcript).toBeInViewport({ ratio: 1 });
      await expect(transcript).toHaveAttribute(
        'title',
        'Nothing transcribed yet. Show live transcript',
      );
      await expect(transcript).toHaveText('0');
      const transcriptBox = (await transcript.boundingBox())!;
      expect(transcriptBox.width).toBeGreaterThanOrEqual(44);
      expect(transcriptBox.height).toBeGreaterThanOrEqual(44);
      expect(await contrast(transcript)).toBeGreaterThanOrEqual(3);
      for (const [name, title] of [
        ['Pause cues', 'Pause cues; microphone and transcript continue'],
        ['Hide companion', 'Hide companion'],
        [
          'Transcript and Ask',
          'Open the notebook: transcript, Ask, and Stop live session',
        ],
      ]) {
        const control = bar.getByRole('button', { name, exact: true });
        await expect(control).toBeInViewport({ ratio: 1 });
        await expect(control).toHaveAttribute('title', title);
        await expect(control).toHaveText('');
        await expect(control.locator('svg')).toBeVisible();
        const box = (await control.boundingBox())!;
        expect(box.width, name).toBeGreaterThanOrEqual(44);
        expect(box.height, name).toBeGreaterThanOrEqual(44);
        // Quiet at rest, but never fainter than a glyph may be.
        expect(await contrast(control), name).toBeGreaterThanOrEqual(3);
      }
      expect(
        await contrast(bar.locator('.companion-capture')),
      ).toBeGreaterThanOrEqual(3);

      // The bar and the cue under it fit the window.
      expect(
        await page.evaluate(
          () =>
            document.querySelector('main')!.scrollHeight <= innerHeight &&
            document.documentElement.scrollWidth <= innerWidth,
        ),
        `${width} px`,
      ).toBe(true);
      await expect(
        page
          .getByRole('region', { name: 'Suggested question' })
          .getByRole('heading'),
      ).toBeInViewport({ ratio: 1 });
    }

    // Every control takes keyboard focus and works from it. (Tab order is
    // not driven here: WebKit skips buttons unless a system setting is on.)
    for (const name of ['Transcript and Ask', 'Hide companion', 'Pause cues']) {
      const control = bar.getByRole('button', { name, exact: true });
      await control.focus();
      await expect(control).toBeFocused();
    }
    await page.keyboard.press('Enter');
    await expect(
      bar.getByRole('button', { name: 'Resume cues', exact: true }),
    ).toBeFocused();
    await page.keyboard.press('Enter');
    // Nothing on the bar moves under reduced motion.
    await bar.getByRole('button', { name: 'Hide companion' }).hover();
    expect(
      await bar.evaluate(
        (element) => element.getAnimations({ subtree: true }).length,
      ),
    ).toBe(0);
  });

test('the bar never shows capture that is not happening, and spells out any state the glyph cannot', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 76 });
  const bar = await companion(page);
  const status = bar.getByRole('status');
  const dot = bar.getByRole('img');

  // Cues paused: the microphone is still on, and the bar says both.
  await bar.getByRole('button', { name: 'Pause cues', exact: true }).click();
  await expect(bar.getByText('Cues off', { exact: true })).toBeVisible();
  await expect(dot).toBeVisible();
  await expect(status).toHaveText('Mic still on');
  await expect(
    bar.getByRole('button', { name: 'Stop live session' }),
  ).toHaveCount(0);
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await bar.getByRole('button', { name: 'Resume cues', exact: true }).click();
  await expect(bar.getByText('Cues off', { exact: true })).toHaveCount(0);

  // The microphone fails mid-session: no dot, and the words come back.
  await microphone(page, { status: 'error', canStart: true });
  await expect(dot).toHaveCount(0);
  await expect(status).toHaveText('Unavailable');
  await expect(status).toBeVisible();
  expect((await status.boundingBox())!.width).toBeGreaterThan(20);
  await expect(
    bar.getByRole('button', { name: 'Pause cues', exact: true }),
  ).toBeVisible();

  // A session fed by an application alone (development builds): its own
  // glyph and dot, never the microphone's.
  await microphone(page, { status: 'off', canStart: true });
  await page.evaluate(() => window.liveTest.setSourceSession(true));
  await expect(
    bar.getByRole('img', { name: 'Application audio on' }),
  ).toBeVisible();
  await expect(status).toHaveText('App audio · not transcribing yet');
  await expect(
    bar.getByRole('img', { name: /Signal detected|Quiet input/ }),
  ).toHaveCount(0);
});

test('with nothing captured the bar shows no capture glyph, only what is running', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 76 });
  const bar = await companion(page, false);
  // The microphone check alone: on, and labelled as that.
  await microphone(page, {
    status: 'listening',
    activity: 'quiet',
    canStart: false,
  });
  await expect(bar.getByText('Mic only', { exact: true })).toBeVisible();
  await expect(bar.getByRole('img', { name: 'Quiet input' })).toBeVisible();
  const stop = bar.getByRole('button', { name: 'Stop microphone' });
  await expect(stop).toBeVisible();
  await expect(stop).toHaveAttribute('title', 'Stop microphone');
  await expect(bar.locator('.companion-control')).toHaveCount(2);
  expect(
    await page.locator('main').evaluate((element) => element.scrollHeight),
  ).toBeLessThanOrEqual(76);

  // The tests' simulated session captures nothing: no glyph, no dot, the
  // words say what it is, and there is no pause or stop to press.
  await microphone(page, { status: 'off', canStart: true });
  await page.evaluate(() => window.liveTest.simulate());
  await expect(bar.getByRole('status')).toHaveText(
    'Simulated session · Fictional',
  );
  await expect(bar.getByRole('status')).toBeVisible();
  await expect(bar.getByRole('status')).not.toHaveClass(/visually-hidden/);
  await expect(bar.getByRole('img')).toHaveCount(0);
  await expect(bar.locator('.companion-capture')).toHaveCount(0);
  await expect(bar.getByText(/Mic|Live/)).toHaveCount(0);
  await expect(bar.locator('.companion-control')).toHaveCount(1);
  await expect(
    bar.getByRole('button', { name: 'Hide companion', exact: true }),
  ).toBeVisible();
});

test('a model connection shows while lines may be sent, and why it stopped', async ({
  page,
}) => {
  const bar = await companion(page);
  await microphone(page, { status: 'listening', activity: 'quiet' });
  const publish = (value: Record<string, unknown>) =>
    page.evaluate((value) => window.liveTest.publish(value as never), value);
  // Lines may leave the device: the cloud shows, and "Local" is not said.
  await publish({ model: 'on' });
  await expect(
    bar.getByRole('img', { name: 'Model cues on: recent lines go to Claude' }),
  ).toBeVisible();
  await expect(bar.getByRole('status')).toHaveText(
    'Mic on · to Deepgram and Claude',
  );
  await publish({ model: 'sending' });
  await expect(
    bar.getByRole('img', { name: 'Sending recent lines to Claude' }),
  ).toBeVisible();
  // Paused cues send nothing: only the paused state shows.
  await publish({ model: 'on', cuesPaused: true });
  await expect(bar.getByRole('img', { name: /recent lines/ })).toHaveCount(0);
  await expect(bar.getByText('lines go to Claude')).toHaveCount(0);
  await expect(bar.getByText('Cues off', { exact: true })).toBeVisible();
  await publish({ cuesPaused: false });
  // A failure takes the cloud away and says why, for eyes and ears alike.
  await publish({ model: 'stopped', modelIssue: 'allowance' });
  await expect(bar.getByRole('img', { name: /recent lines/ })).toHaveCount(0);
  const off = bar.locator('strong.companion-title');
  await expect(off.getByText('Limit', { exact: true })).toBeVisible();
  await expect(off).toContainText(
    'your Claude usage or rate limit was reached',
  );
  await expect(bar.getByRole('status')).toHaveText(
    'Mic on · not transcribing yet',
  );
});

// Fictional dock states: cues on, paused by the person, turned off, and
// stopped on their own by an error, a provider rate limit or a lab
// request limit. A
// stop the person did not choose is told apart from a pause at a glance (a
// different glyph and word), and its accessible name and title carry the
// reason. Transcription is said to go on throughout.
test('a cue failure reads apart from a pause, and names its reason', async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 76 });
  const bar = await companion(page);
  await microphone(page, { status: 'listening', activity: 'active' });
  const publish = (value: Record<string, unknown>) =>
    page.evaluate((value) => window.liveTest.publish(value as never), value);
  const status = bar.locator('.companion-status');
  const title = status.locator('strong.companion-title');
  /** What the eye sees: the glyph after the capture glyph, and the word. */
  const seen = () =>
    status.evaluate((node) => ({
      glyph:
        [...node.querySelectorAll('svg')]
          .map((svg) => svg.getAttribute('class') ?? '')
          .find((name) => /lucide-cloud/.test(name))
          ?.match(/lucide-cloud[\w-]*/)?.[0] ?? null,
      word: (() => {
        const strong = node.querySelector('strong')?.cloneNode(true);
        if (!(strong instanceof Element)) return null;
        strong
          .querySelectorAll('.visually-hidden')
          .forEach((el) => el.remove());
        return strong.textContent!.trim();
      })(),
    }));
  /** Every word the bar shows fits whole at 320x76: none is cut to an
   * ellipsis, whatever state cues are in. */
  const untruncated = (state: string) =>
    status
      .evaluate((node) =>
        [...node.querySelectorAll<HTMLElement>('strong.companion-title')]
          .filter((el) => el.getBoundingClientRect().width > 1)
          .filter((el) => el.scrollWidth > el.clientWidth + 1)
          .map((el) => el.textContent),
      )
      .then((cut) => expect(cut, state).toEqual([]));
  /** What assistive technology hears from the word: the hidden reason,
   * not the short word drawn for the eye. */
  const spokenTitle = () =>
    title.evaluate((node) =>
      [...node.childNodes]
        .filter(
          (child) =>
            !(child instanceof Element && child.getAttribute('aria-hidden')),
        )
        .map((child) => child.textContent)
        .join(''),
    );
  await publish({
    transcription: { provider: 'Deepgram', audioApproved: true },
    model: 'on',
    modelProvider: 'Anthropic',
  });
  expect((await seen()).glyph).toBe('lucide-cloud');
  await untruncated('on');

  // Started with the call: a short word for the eye, the full state in the
  // title and the accessible name.
  await publish({ autoStarted: true });
  expect(await seen()).toEqual({ glyph: 'lucide-cloud', word: 'Live' });
  expect(await spokenTitle()).toBe(
    'Listening: the session started when the call began',
  );
  await untruncated('on, auto-started');
  await publish({ autoStarted: false });

  await publish({ cuesPaused: true });
  await expect(title).toHaveText('Cues off');
  expect(await seen()).toEqual({ glyph: null, word: 'Cues off' });
  await expect(bar.getByRole('status')).toHaveText(
    'Mic still on · audio to Deepgram',
  );
  await untruncated('paused');

  // Turned off: the crossed cloud says "cues" for the eye, so one word
  // fits beside it; the full state is in the title and the accessible name.
  await publish({ cuesPaused: false, model: 'stopped' });
  expect(await seen()).toEqual({ glyph: 'lucide-cloud-off', word: 'Off' });
  expect(await spokenTitle()).toBe(
    'Cues off: no lines go to Anthropic; transcription continues.',
  );
  await expect(title).toHaveAttribute(
    'title',
    'Cues off: no lines go to Anthropic; transcription continues.',
  );
  await expect(bar.getByRole('status')).toHaveText(
    'Mic on · audio to Deepgram',
  );
  await untruncated('turned off');

  const failures = [
    {
      issue: 'keyRejected',
      word: 'Error',
      reason:
        'Cues stopped: Anthropic did not accept your API key. Replace it in Settings, then start a new session.',
    },
    {
      issue: 'keyRateLimited',
      word: 'Limit',
      reason: 'Cues stopped: Anthropic is limiting requests for your API key.',
    },
    {
      issue: 'requestLimit',
      word: 'Limit',
      reason: "Cues stopped: this session's request limit was reached.",
    },
  ];
  for (const failure of failures) {
    await publish({ model: 'stopped', modelIssue: failure.issue });
    // Lucide names the cloud with an alert by its newer name as well.
    const look = await seen();
    expect(look.glyph, failure.issue).toMatch(
      /^lucide-cloud-(alert|exclamation-point)$/,
    );
    expect(look.word, failure.issue).toBe(failure.word);
    await expect(status.locator('.companion-capture.is-issue')).toBeVisible();
    // The short word is for the eye; assistive technology hears the reason.
    const spoken = await spokenTitle();
    expect(spoken, failure.issue).toContain(failure.reason);
    expect(spoken, failure.issue).not.toMatch(/^(Error|Limit)/);
    await expect(title).toHaveAttribute(
      'title',
      new RegExp(`^${failure.reason.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`),
    );
    // A failure never claims capture stopped, and nothing offers to end
    // the session.
    await expect(bar.getByRole('status')).toHaveText(
      'Mic on · audio to Deepgram',
    );
    await expect(bar.getByRole('button', { name: /Stop/ })).toHaveCount(0);
    // The word fits beside the glyphs without an ellipsis.
    await untruncated(failure.issue);
    // The alert glyph keeps at least 3:1 against the bar.
    expect(
      await contrast(status.locator('.companion-capture.is-issue')),
    ).toBeGreaterThanOrEqual(3);
  }
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
});

// With local audio recording on, the red dot stays in every cue state: it
// is the sign that audio is kept on this Mac. The word "Rec" gives way to
// the cue-state word when both cannot fit whole at 320x76, and the
// recording is still named for assistive technology and in the title.
// Fictional fixtures only, with and without Prepared notes (the densest bar).
for (const recording of [false, true])
  for (const dense of [false, true])
    test(`every cue-state word fits whole, recording ${
      recording ? 'on' : 'off'
    }${dense ? ', with Prepared notes' : ''}`, async ({ page }) => {
      await page.setViewportSize({ width: 320, height: 76 });
      const bar = await companion(page);
      await microphone(page, { status: 'listening', activity: 'active' });
      const publish = (value: Record<string, unknown>) =>
        page.evaluate(
          (value) => window.liveTest.publish(value as never),
          value,
        );
      await publish({
        recordingAudio: recording,
        transcription: { provider: 'Deepgram', audioApproved: true },
        modelProvider: 'Anthropic',
        ...(dense
          ? { preparedNotes: { notes: 'Fictional point for the tour.' } }
          : {}),
      });
      if (dense)
        await expect(
          bar.getByRole('button', { name: 'Prepared notes', exact: true }),
        ).toBeVisible();
      const status = bar.locator('.companion-status');
      const states: [string, Record<string, unknown>, string | null][] = [
        ['on', { model: 'on' }, null],
        ['sending', { model: 'sending' }, null],
        ['auto-started', { model: 'on', autoStarted: true }, 'Live'],
        ['paused', { autoStarted: false, cuesPaused: true }, 'Cues off'],
        ['turned off', { cuesPaused: false, model: 'stopped' }, 'Off'],
        ['error', { model: 'stopped', modelIssue: 'keyRejected' }, 'Error'],
        [
          'rate limit',
          { model: 'stopped', modelIssue: 'keyRateLimited' },
          'Limit',
        ],
        [
          'request limit',
          { model: 'stopped', modelIssue: 'requestLimit' },
          'Limit',
        ],
      ];
      for (const [name, value, word] of states) {
        await publish({ modelIssue: null, ...value });
        const look = await status.evaluate((node) => {
          const words = [
            ...node.querySelectorAll<HTMLElement>('strong.companion-title'),
          ].filter((el) => el.getBoundingClientRect().width > 1);
          const eye = (el: Element) => {
            const copy = el.cloneNode(true) as Element;
            copy
              .querySelectorAll('.visually-hidden')
              .forEach((hidden) => hidden.remove());
            return copy.textContent!.trim();
          };
          return {
            shown: words.map(eye),
            cut: words
              .filter((el) => el.scrollWidth > el.clientWidth + 1)
              .map(eye),
            // Whatever the status area clips at its own edge is cut too.
            clipped: node.scrollWidth > node.clientWidth + 1,
          };
        });
        expect(look.cut, name).toEqual([]);
        expect(look.clipped, name).toBe(false);
        // Prepared notes leave the status too narrow for words: the glyphs
        // carry the state and every word is in the title and accessible name.
        if (!dense && word) expect(look.shown, name).toContain(word);
        const dot = bar.getByRole('img', {
          name: 'Recording audio on this Mac',
          exact: true,
        });
        if (recording) {
          await expect(dot, name).toBeVisible();
          await expect(
            status.locator('.companion-recording'),
            name,
          ).toHaveAttribute('title', 'Recording audio on this Mac');
          // "Rec" shows only when no cue-state word needs its room.
          if (!dense) expect(look.shown, name).toEqual(word ? [word] : ['Rec']);
        } else {
          await expect(dot, name).toHaveCount(0);
          expect(look.shown, name).not.toContain('Rec');
        }
        await expect(bar.getByRole('button', { name: /Stop/ })).toHaveCount(0);
      }
    });

test('with cloud transcription, the bar says where audio goes and never says Local', async ({
  page,
}) => {
  const bar = await companion(page);
  await microphone(page, { status: 'listening', activity: 'quiet' });
  const publish = (value: Record<string, unknown>) =>
    page.evaluate((value) => window.liveTest.publish(value as never), value);
  const status = bar.getByRole('status');
  // Before the review is approved nothing is transcribed or sent.
  await publish({ transcription: { provider: 'Deepgram' } });
  await expect(status).toHaveText('Mic on · not transcribing yet');
  // Approved: audio goes to the transcription service, lines to the model.
  await publish({ model: 'on' });
  await expect(status).toHaveText('Mic on · to Deepgram and Claude');
  // Paused cues send no lines, but audio is still transcribed.
  await publish({ cuesPaused: true });
  await expect(status).toHaveText('Mic still on · audio to Deepgram');
  await publish({ cuesPaused: false });
  // A stopped stream is said, and nothing claims to be local.
  await publish({
    model: undefined,
    transcription: { provider: 'Deepgram', stopped: 'network' },
  });
  await expect(status).toHaveText('Mic on · transcription stopped');
  await expect(bar.getByText(/Local/)).toHaveCount(0);
});

test('Codex lab disclosure uses the selected provider and strict first-timeout policy', async ({
  page,
}) => {
  const bar = await companion(page, true);
  await microphone(page, {
    status: 'listening',
    activity: 'active',
    canStart: false,
  });
  const publish = (value: Record<string, unknown>) =>
    page.evaluate((value) => window.liveTest.publish(value as never), value);
  await publish({ model: 'sending', modelProvider: 'Codex', modelLab: true });
  await expect(bar.getByRole('status')).toHaveText(
    'Mic on · to Deepgram and Codex',
  );
  await expect(
    bar.getByRole('img', { name: 'Sending recent lines to Codex' }),
  ).toBeVisible();
  await publish({ model: 'stopped', modelIssue: 'timedOut' });
  const stopped = bar.locator('strong.companion-title');
  await expect(stopped).toContainText('a deadline ended the lab connection');
  await expect(stopped).not.toContainText('twice');
  await publish({ modelIssue: 'authentication' });
  await expect(stopped).toContainText(
    'Codex sign-in or setup for the lab connection',
  );
  await expect(stopped).not.toContainText('Claude');
});

test('nothing in the dock ends the session or its transcription: no Stop, no Turn off, even while the model is on or auto-started', async ({
  page,
}) => {
  const bar = await companion(page);
  await microphone(page, { status: 'listening', activity: 'active' });
  const publish = (value: Record<string, unknown>) =>
    page.evaluate((value) => window.liveTest.publish(value as never), value);

  await publish({
    transcription: { provider: 'Deepgram', audioApproved: true },
    model: 'on',
  });
  await page.setViewportSize({ width: 320, height: 76 });
  // Pause, live transcript, notebook and hide, beside the model's
  // indicator; nothing else.
  await expect(bar.locator('.companion-control')).toHaveCount(4);
  await expect(bar.getByRole('button', { name: /Stop|Turn off/ })).toHaveCount(
    0,
  );
  for (const control of await bar.locator('.companion-control').all()) {
    await expect(control).toHaveAttribute('aria-label', /.+/);
    await expect(control).toHaveAttribute('title', /.+/);
  }
  await expect(
    bar.getByRole('button', { name: 'Pause cues', exact: true }),
  ).toHaveAccessibleDescription(
    'Transcription continues until you stop the live session in the notebook.',
  );
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);

  // Cues turned off elsewhere: the dock says the transcript goes on.
  await publish({ model: 'stopped' });
  await expect(bar.getByRole('status')).toHaveText(
    'Mic on · audio to Deepgram',
  );
  await expect(bar.getByText('Cues off', { exact: false })).toContainText(
    'no lines go to Claude; transcription continues.',
  );

  await publish({ model: 'on', autoStarted: true });
  await expect(bar.getByText('Live', { exact: true })).toBeVisible();
  await expect(bar.locator('strong.companion-listening')).toContainText(
    'Listening: the session started when the call began',
  );
  await expect(bar.getByRole('button', { name: /Stop/ })).toHaveCount(0);
  expect(
    await page.evaluate(
      () =>
        document.querySelector('main')!.scrollHeight <= innerHeight &&
        document.documentElement.scrollWidth <= innerWidth,
    ),
  ).toBe(true);
});

test('all action icons stay evenly spaced with uniform 44px controls when transcript count reaches 99+', async ({
  page,
}) => {
  const bar = await companion(page);
  await microphone(page, { status: 'listening', activity: 'active' });
  const transcript = Array.from({ length: 140 }, (_, i) => ({
    id: `line-${i}`,
    atMs: i * 1_000,
    speaker: i % 2 ? 'You' : 'Speaker 1',
    text: `Fictional line ${i}.`,
  }));
  await page.evaluate(
    (lines) =>
      window.liveTest.publish({
        transcription: { provider: 'Deepgram', audioApproved: true },
        model: 'on',
        preparedNotes: { notes: 'Fictional point.' },
        transcript: lines,
      } as never),
    transcript,
  );
  await page.setViewportSize({ width: 320, height: 76 });
  await expect(bar.locator('.companion-transcript-count')).toHaveText('99+');
  const controls = await bar
    .locator('.companion-control')
    .evaluateAll((buttons) =>
      buttons.map((b) => {
        const r = b.getBoundingClientRect();
        return {
          width: Math.round(r.width),
          center: Math.round((r.left + r.right) / 2),
          right: r.right,
        };
      }),
    );
  expect(controls.length).toBe(5);
  for (const control of controls) {
    expect(control.width).toBe(44);
    expect(control.right).toBeLessThanOrEqual(320);
  }
  const steps = controls
    .slice(1)
    .map((control, index) => control.center - controls[index].center);
  expect(Math.max(...steps) - Math.min(...steps)).toBeLessThanOrEqual(2);
});
