import { expect, test, type Locator, type Page } from '@playwright/test';
import {
  cue as fictionalCue,
  firstCue as firstQuestion,
  liveCue as startWithCue,
  standIn,
  startLive,
} from './fixtures/stand-in';

/** Starts the stand-in's live session and returns its first cue. No device
 * or transcription is involved. */
async function firstCue(page: Page, surface: 'notebook' | 'companion') {
  if (surface === 'companion')
    await page.setViewportSize({ width: 320, height: 232 });
  await standIn(page, surface === 'companion' ? '/?window=cue' : '/?live');
  await page.evaluate(() => {
    const events: string[] = [];
    Object.assign(window, { cueMotionEvents: events });
    document.addEventListener('animationstart', (event) => {
      if ((event.target as HTMLElement).matches('.cue-card'))
        events.push(event.animationName);
    });
  });
  await startLive(page);
  const focusTarget =
    surface === 'companion'
      ? page.getByRole('button', { name: 'Pause cues', exact: true })
      : page.getByRole('textbox', { name: 'Meeting notes' });
  await focusTarget.focus();
  await page.evaluate(() =>
    window.liveTest.say(
      'Agreed. Someone can take the first draft of the welcome guide.',
      'Who will take the first draft?',
    ),
  );
  const question = page.getByRole('region', { name: 'Suggested question' });
  await expect(question.getByRole('heading')).toHaveText(firstQuestion);
  return { question, focusTarget };
}

/** Moves the cue's remaining time, as the engine's timer updates do. */
const remaining = (page: Page, remainingMs: number) =>
  page.evaluate(
    (ms) =>
      window.liveTest.setCue({
        ...window.liveTest.session().cue!,
        remainingMs: ms,
      }),
    remainingMs,
  );

const events = (page: Page) =>
  page.evaluate(
    () =>
      (window as typeof window & { cueMotionEvents: string[] }).cueMotionEvents,
  );

for (const surface of ['notebook', 'companion'] as const) {
  test(`${surface} cues ${
    surface === 'companion'
      ? 'grow out of the bar'
      : 'come in and open sideways'
  } once, briefly, without moving focus`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'no-preference' });
    const { question, focusTarget } = await firstCue(page, surface);
    await expect(focusTarget).toBeFocused();
    // Both parts of the arrival have begun once the card has opened.
    await expect
      .poll(() =>
        question.evaluate((card) =>
          card
            .getAnimations()
            .every((animation) => animation.playState === 'finished'),
        ),
      )
      .toBe(true);
    // In the notebook the card opens sideways from its left edge: partway
    // through, its right side is still covered while its full height
    // already shows. In the companion it grows down out of the bar: its
    // lower part is still covered while its full width shows. Either way it
    // ends fully open. Read from what is drawn at each moment.
    const drawn = (at: number | 'end') =>
      question.evaluate((card, time) => {
        for (const animation of card.getAnimations()) {
          animation.pause();
          if (time === 'end') animation.finish();
          else animation.currentTime = time;
        }
        return window.cueInset(card);
      }, at);
    const growing = surface === 'companion' ? 2 : 1;
    const early = await drawn(20);
    expect(early.filter((_, side) => side !== growing)).toEqual([0, 0, 0]);
    expect(early[growing]).toBeGreaterThan(20);
    expect((await drawn(200))[growing]).toBeLessThan(early[growing]);
    expect((await drawn('end'))[growing]).toBe(0);
    // The cue's words are there from the first frame, light but readable,
    // and darken in reading order within moments. The purpose and the line
    // the cue came from are at full strength throughout.
    const shades = (at: number | 'end') =>
      question.evaluate((card, time) => {
        for (const animation of card.getAnimations({ subtree: true })) {
          animation.pause();
          if (time === 'end') animation.finish();
          else animation.currentTime = time;
        }
        const strength = (selector: string) =>
          [...card.querySelectorAll<HTMLElement>(selector)].map((element) =>
            Number(getComputedStyle(element).opacity),
          );
        return {
          cue: strength('h2 .cue-word'),
          rest: strength('.cue-lead, blockquote'),
        };
      }, at);
    const first = await shades(0);
    expect(first.cue.length).toBeGreaterThan(3);
    for (const shade of first.cue) expect(shade).toBeGreaterThanOrEqual(0.55);
    expect(first.rest).toEqual([1, 1]);
    const during = await shades(200);
    expect(during.cue[0]).toBeGreaterThan(during.cue.at(-1)!);
    expect(during.rest).toEqual([1, 1]);
    expect((await shades(750)).cue.every((shade) => shade === 1)).toBe(true);
    await shades('end');
    // From here on nothing may start the arrival again. Forget the starts
    // this check caused by rewinding, once they have all been reported.
    await page.waitForTimeout(150);
    await page.evaluate(() => {
      (
        window as typeof window & { cueMotionEvents: string[] }
      ).cueMotionEvents.length = 0;
    });
    // Reading never waits long on the motion, and nothing loops.
    const motion = await question.evaluate((card) =>
      card.getAnimations({ subtree: true }).map((animation) => {
        const timing = animation.effect!.getComputedTiming();
        const target = (animation.effect as KeyframeEffect).target;
        return {
          ends: Number(timing.endTime),
          repeats: timing.iterations,
          spoken: !!target?.classList.contains('cue-spoken'),
        };
      }),
    );
    expect(motion.length).toBeGreaterThan(0);
    for (const { ends, repeats, spoken } of motion) {
      // The card, the cue and the time line settle within a second; only
      // the replay of spoken words runs on, and never past six and a half.
      expect(ends).toBeLessThanOrEqual(spoken ? 6_500 : 1_000);
      expect(repeats).toBe(1);
    }
    // The cue and its source are there from the first frame.
    await expect(question.getByText('You could ask')).toBeVisible();
    await expect(question.locator('blockquote')).toBeVisible();

    // Timer updates move the time line; they do not replay the arrival.
    await remaining(page, 16_000);
    expect(await events(page)).toEqual([]);

    // Holding from the keyboard keeps focus, and does not replay it either.
    await question.getByRole('button', { name: 'Hold', exact: true }).focus();
    await page.keyboard.press('Enter');
    await expect(
      question.getByRole('button', { name: 'Held', exact: true }),
    ).toBeFocused();
    expect(await events(page)).toEqual([]);

    // Dismissing takes the cue away from readers and the keyboard at once;
    // the card itself folds away a moment later.
    await question
      .getByRole('button', { name: 'Dismiss', exact: true })
      .focus();
    await page.keyboard.press('Enter');
    await expect(question).toHaveCount(0);
    await expect(page.locator('.cue-card')).toHaveCount(0);
  });
}

/** When each word of a locator's text starts to darken, in milliseconds. */
const wordStarts = (words: Locator) =>
  words.evaluateAll((spans) =>
    spans.map((span) =>
      Number(span.getAnimations()[0].effect!.getComputedTiming().delay),
    ),
  );

test('a quoted line is replayed at about the pace it was said', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await standIn(page, '/?live');
  await startLive(page);
  const line =
    "A single page sounds right. Let's have it ready by Friday and try it with a few new visitors first.";
  await page.evaluate((text) => window.liveTest.say(text), line);
  await page.evaluate(
    (value) => window.liveTest.setCue(value),
    fictionalCue({
      kind: 'Said',
      question:
        "Let's have it ready by Friday and try it with a few new visitors first.",
      evidence: line,
    }),
  );
  const heading = page
    .getByRole('region', { name: 'Suggested question' })
    .getByRole('heading');
  // Fifteen words, about three seconds of speech.
  await expect(heading).toHaveText(
    "“Let's have it ready by Friday and try it with a few new visitors first.”",
  );
  const said = await wordStarts(heading.locator('span'));
  expect(said).toHaveLength(15);
  expect(said).toEqual([...said].sort((a, b) => a - b));
  expect(new Set(said).size).toBe(15);
  // A longer word ("Friday") holds the line longer than a short one ("a").
  expect(said[6] - said[5]).toBeGreaterThan(said[11] - said[10]);
  expect(said.at(-1)!).toBeGreaterThan(2_500);
  expect(said.at(-1)!).toBeLessThan(4_500);
  // While they wait, the words are readable, not hidden.
  expect(
    await heading.evaluate((element) => {
      for (const animation of element.getAnimations({ subtree: true })) {
        animation.pause();
        animation.currentTime = 0;
      }
      return [...element.querySelectorAll('span')].map((word) =>
        Number(getComputedStyle(word).opacity),
      );
    }),
  ).toEqual(Array(15).fill(0.55));
  // The fill has a soft leading edge: a word or two part-filled at a time,
  // everything before them full and everything after still waiting.
  const filling = await heading.evaluate((element) => {
    for (const animation of element.getAnimations({ subtree: true })) {
      animation.pause();
      animation.currentTime = 2_000;
    }
    return [...element.querySelectorAll('span')].map((word) =>
      Number(getComputedStyle(word).opacity),
    );
  });
  const partly = filling.filter((shade) => shade > 0.55 && shade < 1);
  expect(partly.length).toBeGreaterThanOrEqual(1);
  expect(partly.length).toBeLessThanOrEqual(3);
  expect(filling).toEqual([...filling].sort((a, b) => b - a));
  expect(filling[0]).toBe(1);
  expect(filling.at(-1)).toBe(0.55);
});

/** Opens the companion with the live-session stand-in, motion allowed. */
async function liveCompanion(page: Page, width: number) {
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.setViewportSize({ width, height: 232 });
  await standIn(page, '/?window=cue');
  await page.evaluate(() => window.liveTest.start());
  return page.getByRole('region', { name: 'Suggested question' });
}

const liveCue = {
  id: 'fictional-live',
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

test('a very long answer still finishes within about six seconds, and a cue first seen held does not replay', async ({
  page,
}) => {
  const question = await liveCompanion(page, 320);
  // The same cue shown already held, as after the companion is reopened.
  const held = { ...liveCue, id: 'fictional-held-first', held: true };
  await page.evaluate((value) => window.liveTest.setCue(value), held);
  await expect(
    question.getByRole('button', { name: 'Held', exact: true }),
  ).toBeVisible();
  expect(
    await question
      .getByRole('heading')
      .locator('span')
      .evaluateAll((spans) =>
        spans.every((span) => span.getAnimations().length === 0),
      ),
  ).toBe(true);

  // An answer that took about a minute to say arrives on it.
  await page.evaluate((value) => window.liveTest.setCue(value), {
    ...held,
    remainingMs: 0,
    resolvedBy: {
      sourceId: 'transcript:fictional-long',
      evidence: `${'We talked about the gate code, the tool shed, the accessible route past the herb beds and the rota for the open day. '.repeat(8)}Sam will take the first draft.`,
    },
  });
  const words = question.locator('.cue-answer blockquote span');
  await expect(words.first()).toBeVisible();
  const starts = await wordStarts(words);
  expect(starts.length).toBeGreaterThan(150);
  expect(starts).toEqual([...starts].sort((a, b) => a - b));
  expect(starts.at(-1)!).toBeLessThanOrEqual(6_260);
});

for (const [name, width, cue, needed] of [
  // The companion sets a cue at 17 px or less, and bold text below 18.66 px
  // is not large text, so both need the higher ratio.
  ['an ordinary cue at 320 px', 320, liveCue, 4.5],
  [
    'a long cue at 320 px',
    320,
    {
      ...liveCue,
      id: 'fictional-live-long',
      question:
        'Who will take the first draft of the welcome guide with the map and the tool shed rules, and bring it to the next meeting so we can try it?',
    },
    4.5,
  ],
] as const)
  test(`${name} is readable while it arrives: every word meets ${needed}:1 from the first frame`, async ({
    page,
  }) => {
    const question = await liveCompanion(page, width);
    await page.evaluate((value) => window.liveTest.setCue(value), cue);
    const heading = question.getByRole('heading');
    // The lab's review measures a cue the moment it is first on screen. This
    // is the same measurement: each word's ink over what is behind it,
    // through the strength of the word and of everything it sits inside,
    // the card included. `at` freezes the arrival at a moment; without it
    // the card is measured wherever its arrival has got to.
    const weakest = (at?: number) =>
      heading.evaluate((element, time) => {
        const card = element.closest('.cue-card')!;
        if (time !== undefined)
          for (const animation of card.getAnimations({ subtree: true })) {
            animation.pause();
            animation.currentTime = time;
          }
        type Colour = { r: number; g: number; b: number; a: number };
        const colour = (value: string): Colour => {
          const [r, g, b, a = 1] = value.match(/[\d.]+/g)!.map(Number);
          return { r, g, b, a };
        };
        const over = (top: Colour, under: Colour): Colour => ({
          r: top.r * top.a + under.r * (1 - top.a),
          g: top.g * top.a + under.g * (1 - top.a),
          b: top.b * top.a + under.b * (1 - top.a),
          a: 1,
        });
        const luminance = ({ r, g, b }: Colour) => {
          const channel = (value: number) => {
            const c = value / 255;
            return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
          };
          return (
            0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
          );
        };
        const measure = (node: Element) => {
          const chain: Element[] = [];
          for (let at: Element | null = node; at; at = at.parentElement)
            chain.unshift(at);
          let behind: Colour = { r: 255, g: 255, b: 255, a: 1 };
          let strength = 1;
          for (const at of chain) {
            const style = getComputedStyle(at);
            const fill = colour(style.backgroundColor);
            // A new background resets how much of it shows through.
            if (fill.a > 0) {
              behind = over(fill, behind);
              strength = 1;
            }
            strength *= Number(style.opacity);
          }
          const ink = colour(getComputedStyle(node).color);
          const seen = over({ ...ink, a: ink.a * strength }, behind);
          const [light, dark] = [luminance(seen), luminance(behind)].sort(
            (a, b) => b - a,
          );
          return (light + 0.05) / (dark + 0.05);
        };
        const words = [element, ...element.querySelectorAll('*')].filter(
          (node) =>
            [...node.childNodes].some(
              (child) => child.nodeType === 3 && child.nodeValue!.trim(),
            ),
        );
        return {
          ratio: Math.min(...words.map(measure)),
          size: parseFloat(getComputedStyle(element).fontSize),
        };
      }, at);
    // As it appears, the way the lab samples it.
    await heading.waitFor({ state: 'visible' });
    const appearing = await weakest();
    await expect(heading).toHaveText(cue.question);
    // Bold text counts as large from 18.66 px.
    expect(appearing.size >= 18.66 ? 3 : 4.5).toBe(needed);
    expect(appearing.ratio).toBeGreaterThanOrEqual(needed);
    // And at fixed moments of the arrival, the first frame above all. The
    // card does not fade in, so nothing is ever fainter than this.
    for (const at of [0, 16, 66, 150])
      expect((await weakest(at)).ratio, `${at} ms`).toBeGreaterThanOrEqual(
        needed,
      );

    // The card grows down out of the bar, so the cue at its top is
    // uncovered first: a tenth of a second in, every word of it shows,
    // while the source further down may still be covered for a moment.
    const covered = (at: number, selector: string) =>
      heading.evaluate(
        (element, [time, words]) => {
          const card = element.closest<HTMLElement>('.cue-card')!;
          for (const animation of card.getAnimations({ subtree: true })) {
            animation.pause();
            animation.currentTime = time;
          }
          const box = card.getBoundingClientRect();
          const [, right, bottom] = window.cueInset(card);
          return [...card.querySelectorAll(words)].filter((word) => {
            const at = word.getBoundingClientRect();
            return (
              at.right > box.right - right + 0.5 ||
              at.bottom > box.bottom - bottom + 0.5
            );
          }).length;
        },
        [at, selector] as const,
      );
    expect(
      await covered(0, '.cue-scroll span, .cue-scroll blockquote'),
    ).toBeGreaterThan(0);
    expect(await covered(100, 'h2 span')).toBe(0);
  });

test('an answer to a held cue opens in place with a tick, keeps focus, and does not replay for a cue already answered', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'no-preference' });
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
  await page.setViewportSize({ width: 320, height: 232 });
  await page.goto('/?window=cue');
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());
  const held = {
    id: 'fictional-held',
    kind: 'Timing',
    question: 'What date should we aim for?',
    evidence:
      'We should have it ready soon, before the next group of visitors arrives.',
    sourceId: 'transcript:fictional-1',
    remainingMs: 9_000,
    totalMs: 18_000,
    held: true,
    resolvedBy: null,
    note: null,
    aboutFocus: false,
  };
  const answer = {
    sourceId: 'transcript:fictional-2',
    evidence: "Let's have it ready by Friday.",
  };
  await page.evaluate((value) => window.liveTest.setCue(value), held);
  const question = page.getByRole('region', { name: 'Suggested question' });
  const heldControl = question.getByRole('button', {
    name: 'Held',
    exact: true,
  });
  await heldControl.focus();
  await expect(question.locator('.cue-answer')).toHaveCount(0);

  // The conversation answers it. Hold the opening at its start to read it.
  await page.evaluate(() => {
    document.addEventListener('animationstart', (event) => {
      if (event.animationName !== 'cue-answer-open') return;
      for (const animation of (event.target as HTMLElement).getAnimations())
        animation.pause();
    });
  });
  await page.evaluate((value) => window.liveTest.setCue(value), {
    ...held,
    remainingMs: 0,
    resolvedBy: answer,
  });
  const block = question.locator('.cue-answer');
  await expect(block).toContainText('Answered later in the conversation');
  await expect(block.locator('blockquote')).toHaveText(
    "“Let's have it ready by Friday.”",
  );
  // It starts closed, so the words under it do not jump, and opens briefly.
  const opening = await block.evaluate((element) => {
    const [animation] = element.getAnimations();
    animation.pause();
    animation.currentTime = 0;
    return {
      height: element.getBoundingClientRect().height,
      ends: Number(animation.effect!.getComputedTiming().endTime),
    };
  });
  expect(opening.height).toBeLessThan(2);
  expect(opening.ends).toBeLessThanOrEqual(500);
  await block.evaluate((element) => {
    for (const animation of element.getAnimations({ subtree: true }))
      animation.finish();
  });
  expect((await block.boundingBox())!.height).toBeGreaterThan(40);
  await expect(block.locator('svg')).toBeVisible();
  // The cue is still whole and in view, and focus has not moved.
  await expect(question.getByRole('heading')).toBeInViewport({ ratio: 1 });
  await expect(heldControl).toBeFocused();
  expect(
    await page.evaluate(
      () => document.querySelector('main')!.scrollHeight <= innerHeight,
    ),
  ).toBe(true);

  // A cue first shown with its answer already there does not open again.
  await page.evaluate((value) => window.liveTest.setCue(value), {
    ...held,
    id: 'fictional-already-answered',
    remainingMs: 0,
    resolvedBy: answer,
  });
  await expect(block).toContainText('Answered later in the conversation');
  expect(
    await block.evaluate((element) => element.getAnimations().length),
  ).toBe(0);

  // With reduced motion an arriving answer is simply there.
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.evaluate((value) => window.liveTest.setCue(value), {
    ...held,
    id: 'fictional-held-reduced',
  });
  await expect(block).toHaveCount(0);
  await page.evaluate((value) => window.liveTest.setCue(value), {
    ...held,
    id: 'fictional-held-reduced',
    remainingMs: 0,
    resolvedBy: answer,
  });
  await expect(block.locator('blockquote')).toBeVisible();
  expect(
    await question.evaluate(
      (card) => card.getAnimations({ subtree: true }).length,
    ),
  ).toBe(0);
  expect((await block.boundingBox())!.height).toBeGreaterThan(40);
});

test('a dismissed cue leaves with a short fold and cannot be used while it goes', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  const { question } = await firstCue(page, 'notebook');
  // Hold the leaving animation at its start so the state can be read. It is
  // paused from the moment it is created: pausing it from an animationstart
  // listener raced the 190 ms fold on a busy runner, where the event could
  // arrive after the fold had already finished and the card had gone.
  const hold = await page.addStyleTag({
    content:
      '.cue-card.is-leaving { animation-play-state: paused !important; }',
  });
  await question.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await expect(question).toHaveCount(0);
  const leaving = page.locator('.cue-card.is-leaving');
  await expect(leaving).toHaveCount(1);
  await expect(leaving).toHaveAttribute('aria-hidden', 'true');
  await expect(leaving).toHaveAttribute('inert', '');
  expect(
    await leaving.evaluate(
      (card) => card.getAnimations()[0].effect!.getComputedTiming().endTime,
    ),
  ).toBeLessThanOrEqual(250);
  // The idle message waits for the card to finish going.
  await expect(page.getByText('A little room to think.')).toHaveCount(0);
  // Finish the fold while it is still held, then lift the hold: lifting it
  // first let a slow runner finish the fold and remove the card before the
  // next step could reach it.
  await leaving.evaluate((card) => {
    for (const animation of card.getAnimations()) animation.finish();
  });
  await hold.evaluate((style) => (style as HTMLStyleElement).remove());
  await expect(page.locator('.cue-card')).toHaveCount(0);
  await expect(page.getByText('A little room to think.')).toBeVisible();
});

test('reduced motion shows the complete cue and source without animation, and the time line moves in steps', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await standIn(page, '/?live');
  await startWithCue(page);
  const question = page.getByRole('region', { name: 'Suggested question' });
  await expect(question.getByRole('heading')).toBeVisible();
  await expect(question.locator('blockquote')).toBeVisible();
  const animations = () =>
    question.evaluate(
      (element) => element.getAnimations({ subtree: true }).length,
    );
  expect(await animations()).toBe(0);
  // Every word is at full strength at once.
  expect(
    await question.evaluate((card) =>
      [...card.querySelectorAll('.cue-word')].every(
        (word) => getComputedStyle(word).opacity === '1',
      ),
    ),
  ).toBe(true);
  // The line shows the time left in quarters, with no gliding between them.
  const filled = () =>
    question.locator('.cue-track').evaluate((track) => {
      const fill = track.firstElementChild!.getBoundingClientRect().width;
      return fill / track.getBoundingClientRect().width;
    });
  expect(await filled()).toBeCloseTo(1, 2);
  await remaining(page, 12_000);
  await expect.poll(filled).toBeCloseTo(0.75, 2);
  expect(await animations()).toBe(0);
  await remaining(page, 11_000);
  expect(await filled()).toBeCloseTo(0.75, 2);
  await question.getByRole('button', { name: 'Hold', exact: true }).click();
  await expect(
    question.getByRole('button', { name: 'Held', exact: true }),
  ).toBeVisible();
  expect(await filled()).toBeCloseTo(1, 2);
  expect(await animations()).toBe(0);
  // Without motion the card goes at once.
  await question.getByRole('button', { name: 'Dismiss' }).click();
  await expect(page.locator('.cue-card')).toHaveCount(0);
});
