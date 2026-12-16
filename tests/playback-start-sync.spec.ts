import { readFileSync, writeFileSync } from 'node:fs';
import { expect, test, type Page, type Route } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

// Actual browser media elements; fictional sine-wave bytes only. Holding one
// HTTP response simulates asymmetric cold decoding/loading, not native disk I/O.
async function openPlayer(page: Page) {
  await page.addInitScript(() => {
    const w = window as any;
    w.standInMeetings = [
      {
        title: 'Fictional playback timing',
        startedAtMs: 1,
        durationMs: 5000,
        sources: 'both',
        transcript: [
          { atMs: 500, label: 'you', text: 'Fictional opening turn.' },
          { atMs: 2500, label: 'them', text: 'Fictional second turn.' },
        ],
        notes: '',
        cues: [],
      },
    ];
    w.standInAudio = {
      'Fictional playback timing': [
        {
          part: 0,
          offsetMs: 0,
          tracks: [
            { track: 'microphone', durationMs: 5000 },
            { track: 'call', durationMs: 5000 },
          ],
        },
      ],
    };
    w.standInAutoPriorContext = false;
    const NativeAudio = window.Audio;
    const probe = (w.audioProbe = {
      elements: [] as HTMLAudioElement[],
      events: [] as any[],
      playCalls: [] as any[],
      bothAtFullVolume: false,
      rejectCall: false,
      holdCall: false,
      releasePlay: null as (() => void) | null,
      holdSeek: false,
      // Linux WebKit (GStreamer) can keep a paused, just-seeked element at
      // HAVE_CURRENT_DATA until play(), or below it for a while after a seek
      // with no event when it rises; this caps what a paused element reports.
      capPausedReady: null as number | null,
    });
    w.Audio = function () {
      const element = new NativeAudio();
      const index = probe.elements.push(element) - 1;
      // A short turn can finish between two Playwright polls. Observe the
      // overlap as the tracks fade in. Stop restores volume after pausing,
      // so a volume reset alone must never count as hearing both tracks.
      element.addEventListener('volumechange', () => {
        if (
          probe.elements.filter((e) => !e.paused && !e.muted && e.volume === 1)
            .length === 2
        )
          probe.bothAtFullVolume = true;
      });
      for (const event of [
        'loadedmetadata',
        'canplay',
        'playing',
        'pause',
        'seeking',
        'seeked',
        'ended',
        'error',
      ]) {
        element.addEventListener(event, () =>
          probe.events.push({
            index,
            event,
            at: performance.now(),
            position: element.currentTime,
          }),
        );
      }
      const seeking = Object.getOwnPropertyDescriptor(
        HTMLMediaElement.prototype,
        'seeking',
      )!.get!;
      Object.defineProperty(element, 'seeking', {
        get: () => probe.holdSeek || seeking.call(element),
      });
      const readyState = Object.getOwnPropertyDescriptor(
        HTMLMediaElement.prototype,
        'readyState',
      )!.get!;
      Object.defineProperty(element, 'readyState', {
        get: () => {
          const ready = readyState.call(element);
          return probe.capPausedReady !== null && element.paused
            ? Math.min(ready, probe.capPausedReady)
            : ready;
        },
      });
      const play = element.play.bind(element);
      element.play = () => {
        probe.playCalls.push({
          index,
          at: performance.now(),
          ready: element.readyState,
          seeking: element.seeking,
        });
        if (index % 2 === 1 && probe.rejectCall) {
          probe.rejectCall = false;
          return Promise.reject(
            new Error('Synthetic call-track play refusal.'),
          );
        }
        const playing = play();
        if (index % 2 === 1 && probe.holdCall) {
          probe.holdCall = false;
          // Held until the test releases it, whether or not the webview ever
          // settles its own play() promise.
          const released = new Promise<void>((resolve) => {
            probe.releasePlay = resolve;
          });
          return Promise.all([playing, released]).then(() => undefined);
        }
        return playing;
      };
      return element;
    };
    let media = 0;
    const create = URL.createObjectURL.bind(URL);
    URL.createObjectURL = (blob) =>
      blob instanceof Blob && ['audio/mp4', 'audio/aac'].includes(blob.type)
        ? `${location.origin}/synthetic-track-${media++}.aac`
        : create(blob);
  });
  await standIn(page);
  const meetings = page.getByRole('button', { name: 'Meetings', exact: true });
  await meetings.focus();
  await page.keyboard.press('Enter');
  await page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: /^Fictional playback timing/ })
    .focus();
  await page.keyboard.press('Enter');
  // Opening a meeting moves focus to Back on the next animation frame. Until
  // that lands, a test that focuses Play and presses Enter can have the
  // Enter go to Back instead (CI WebKit returned to the list this way).
  await expect(
    page.getByRole('button', { name: 'Back to meetings', exact: true }),
  ).toBeFocused();
  return page.getByRole('region', { name: 'Audio', exact: true });
}
const tone = readFileSync('tests/fixtures/audio/fictional-tone.aac');
async function serveTone(route: Route) {
  const range = /^bytes=(\d+)-(\d*)$/.exec(
    route.request().headers().range ?? '',
  );
  const start = range ? Number(range[1]) : 0;
  const end =
    range && range[2]
      ? Math.min(Number(range[2]), tone.length - 1)
      : tone.length - 1;
  const body = tone.subarray(start, end + 1);
  await route.fulfill({
    status: range ? 206 : 200,
    contentType: 'audio/aac',
    body,
    headers: {
      'accept-ranges': 'bytes',
      'content-length': String(body.length),
      ...(range
        ? { 'content-range': `bytes ${start}-${end}/${tone.length}` }
        : {}),
    },
  });
}

for (const width of [1320, 390]) {
  test(`${width}px: asymmetric cold load waits for both tracks; warm repeat starts together when paused media reports only current data`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height: 880 });
    let release!: () => void;
    const held = new Promise<void>((resolve) => (release = resolve));
    let requested!: () => void;
    const coldRequested = new Promise<void>((resolve) => (requested = resolve));
    await page.route('**/synthetic-track-*.aac', async (route) => {
      if (route.request().url().endsWith('-1.aac')) {
        requested();
        await held;
      }
      await serveTone(route);
    });
    const player = await openPlayer(page);
    await player.getByRole('button', { name: 'Play', exact: true }).focus();
    await page.keyboard.press('Enter');
    await coldRequested;
    // Observe a fixed cold-load window, not a timeout increase or fake media clock.
    await page.waitForTimeout(700);
    const beforeRelease = await page.evaluate(() => {
      const p = (window as any).audioProbe;
      return {
        elements: p.elements.map((e: HTMLAudioElement) => ({
          paused: e.paused,
          time: e.currentTime,
          ready: e.readyState,
        })),
        events: p.events,
        calls: p.playCalls,
      };
    });
    if (process.env.PLAYBACK_QA_DIR)
      await player.screenshot({
        path: `${process.env.PLAYBACK_QA_DIR}/${width}.png`,
      });
    release();
    await expect(
      player.getByRole('button', { name: 'Pause', exact: true }),
    ).toBeVisible();
    await page.waitForTimeout(450);
    const cold = await page.evaluate(() => (window as any).audioProbe.events);
    await player.getByRole('button', { name: 'Pause', exact: true }).focus();
    await page.keyboard.press('Enter');
    const slider = player.getByRole('slider', { name: 'Position' });
    await slider.focus();
    await page.keyboard.press('Home');
    await page.evaluate(() => {
      const p = (window as any).audioProbe;
      p.events = [];
      p.capPausedReady = 2;
    });
    await player.getByRole('button', { name: 'Play', exact: true }).focus();
    await page.keyboard.press('Enter');
    await expect(
      player.getByRole('button', { name: 'Pause', exact: true }),
    ).toBeVisible();
    const warmSamples = await page.evaluate(async () => {
      const rows = [];
      for (let i = 0; i < 30; i++) {
        rows.push({
          at: performance.now(),
          elements: (window as any).audioProbe.elements.map(
            (e: HTMLAudioElement) => ({
              time: e.currentTime,
              ready: e.readyState,
              seeking: e.seeking,
              paused: e.paused,
            }),
          ),
        });
        await new Promise((resolve) => setTimeout(resolve, 50));
      }
      return rows;
    });
    const repeat = await page.evaluate(() => (window as any).audioProbe.events);
    if (process.env.PLAYBACK_EVIDENCE)
      writeFileSync(
        `${process.env.PLAYBACK_EVIDENCE}-${width}.json`,
        JSON.stringify({ beforeRelease, cold, repeat, warmSamples }, null, 2),
      );
    expect(
      beforeRelease.elements.every((e: { paused: boolean }) => e.paused),
    ).toBe(true);
    // Neither track was asked to play while the other was still loading.
    expect(
      beforeRelease.calls as unknown[],
      'no play() before the held track loads',
    ).toEqual([]);
    // Every play() call, cold or warm, waited until its track had the frame
    // at the start position decoded and was not seeking.
    const calls = await page.evaluate(
      () => (window as any).audioProbe.playCalls,
    );
    expect(calls).toHaveLength(4);
    for (const call of calls) {
      expect(call.ready).toBeGreaterThanOrEqual(2);
      expect(call.seeking).toBe(false);
    }
    // Start skew: both tracks asked to play together, cold and warm. The
    // `playing` event is not used: WebKitGTK can play a track that was
    // started at HAVE_CURRENT_DATA without ever firing it.
    expect(Math.abs(calls[1].at - calls[0].at)).toBeLessThan(100);
    expect(Math.abs(calls[3].at - calls[2].at)).toBeLessThan(100);
    // Both tracks run after the warm start. Steady-state drift is left to
    // the existing 0.1 s realignment and the separate shared playback clock.
    const first = warmSamples[0].elements.filter(
      (e: { paused: boolean }) => !e.paused,
    );
    const last = warmSamples
      .at(-1)!
      .elements.filter((e: { paused: boolean }) => !e.paused);
    expect(first).toHaveLength(2);
    expect(last).toHaveLength(2);
    for (const [index, e] of last.entries())
      expect(e.time).toBeGreaterThan(first[index].time);
  });
}

const allPaused = (page: Page) =>
  page.evaluate(() =>
    (window as any).audioProbe.elements.every(
      (e: HTMLAudioElement) => e.paused,
    ),
  );
async function play(page: Page) {
  const player = page.getByRole('region', { name: 'Audio', exact: true });
  await player.getByRole('button', { name: 'Play', exact: true }).focus();
  await page.keyboard.press('Enter');
  return player;
}
async function immediateMedia(page: Page) {
  await page.route('**/synthetic-track-*.aac', serveTone);
}

test('Both becomes audible even when Call stays 30 ms behind', async ({
  page,
}) => {
  await immediateMedia(page);
  await openPlayer(page);
  await page.evaluate(() => {
    const probe = (window as any).audioProbe;
    const [lead, call] = probe.elements.slice(-2) as HTMLAudioElement[];
    const clock = Object.getOwnPropertyDescriptor(
      HTMLMediaElement.prototype,
      'currentTime',
    )!;
    Object.defineProperty(call, 'currentTime', {
      get: () =>
        call.paused ? clock.get!.call(call) : lead.currentTime - 0.03,
      set: (value) => clock.set!.call(call, value),
    });
  });
  await play(page);
  const readings = await page.evaluate(async () => {
    const probe = (window as any).audioProbe;
    const pair = probe.elements.slice(-2) as HTMLAudioElement[];
    const levels = () => pair.map((e) => (e.paused || e.muted ? 0 : e.volume));
    while (probe.playCalls.length < 2) await new Promise(requestAnimationFrame);
    const began = probe.playCalls[1].at;
    while (performance.now() - began < 1450)
      await new Promise(requestAnimationFrame);
    const first = levels();
    await new Promise((resolve) => setTimeout(resolve, 400));
    return { first, later: levels(), rate: pair[1].playbackRate };
  });
  expect(readings.first).toEqual([1, 1]);
  expect(readings.later).toEqual([1, 1]);
  expect(readings.rate).toBeGreaterThan(1);
  expect(readings.rate).toBeLessThanOrEqual(1.05);
});

for (const fault of ['pause', 'stall', 'error']) {
  test(
    'Both reports a Call ' + fault + ' without stopping the microphone',
    async ({ page }) => {
      await immediateMedia(page);
      const player = await openPlayer(page);
      await play(page);
      await expect
        .poll(() =>
          page.evaluate(() => (window as any).audioProbe.bothAtFullVolume),
        )
        .toBe(true);
      await page.evaluate((fault) => {
        const call: HTMLAudioElement = (window as any).audioProbe.elements.at(
          -1,
        );
        if (fault === 'pause') call.pause();
        if (fault === 'stall')
          Object.defineProperty(call, 'currentTime', {
            get: () => 0.1,
            set: () => {},
          });
        if (fault === 'error')
          Object.defineProperty(call, 'error', { get: () => ({ code: 3 }) });
      }, fault);
      await expect(player.getByRole('alert')).toContainText('Call audio');
      expect(
        await page.evaluate(() => {
          const mic = (window as any).audioProbe.elements.at(-2);
          return !mic.paused && mic.volume === 1;
        }),
      ).toBe(true);
    },
  );
}

test('call play rejection leaves the microphone playing and a normal retry keeps both sources', async ({
  page,
}) => {
  await immediateMedia(page);
  const player = await openPlayer(page);
  await page.evaluate(() => {
    (window as any).audioProbe.rejectCall = true;
  });
  await play(page);
  await expect(player.getByRole('alert')).toContainText(
    'Synthetic call-track play refusal.',
  );
  await expect
    .poll(() =>
      page.evaluate(() =>
        (window as any).audioProbe.elements
          .filter((e: HTMLAudioElement) => e.src)
          .map((e: HTMLAudioElement) => [e.paused, e.volume]),
      ),
    )
    .toEqual([
      [false, 1],
      [true, 1],
    ]);
  await player
    .getByRole('button', { name: 'Pause', exact: true })
    .press('Enter');
  await expect(player.getByRole('combobox', { name: 'Track' })).toHaveValue(
    'both',
  );
  await play(page);
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
  await expect(player.getByRole('alert')).toHaveCount(0);
  expect(
    await page.evaluate(
      () =>
        (window as any).audioProbe.elements.filter(
          (e: HTMLAudioElement) => !e.paused,
        ).length,
    ),
  ).toBe(2);
});

test('Cancel during cold readiness prevents late starts and permits retry', async ({
  page,
}) => {
  let release!: () => void;
  const held = new Promise<void>((resolve) => (release = resolve));
  let requested!: () => void;
  const request = new Promise<void>((resolve) => (requested = resolve));
  await page.route('**/synthetic-track-*.aac', async (route) => {
    if (route.request().url().endsWith('-1.aac')) {
      requested();
      await held;
    }
    await serveTone(route);
  });
  const player = await openPlayer(page);
  await play(page);
  await request;
  await player
    .getByRole('button', { name: 'Cancel playback', exact: true })
    .focus();
  await page.keyboard.press('Enter');
  release();
  await expect
    .poll(() =>
      page.evaluate(() =>
        (window as any).audioProbe.elements
          .filter((e: HTMLAudioElement) => e.src)
          .every((e: HTMLAudioElement) => e.readyState >= 3),
      ),
    )
    .toBe(true);
  expect(
    await page.evaluate(() => (window as any).audioProbe.playCalls),
  ).toEqual([]);
  expect(await allPaused(page)).toBe(true);
  await play(page);
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
});

test('Cancel during seek readiness does not start audio after the seek completes', async ({
  page,
}) => {
  await immediateMedia(page);
  const player = await openPlayer(page);
  // A deterministic withheld seek acknowledgement around real media loading;
  // this is an operation-race test, not native seek timing evidence.
  await page.evaluate(() => {
    (window as any).audioProbe.holdSeek = true;
  });
  const transcript = page.getByRole('region', { name: /Transcript/ });
  await transcript.getByRole('button', { name: /^Play 0:00/ }).focus();
  await page.keyboard.press('Enter');
  await expect
    .poll(() =>
      page.evaluate(() =>
        (window as any).audioProbe.events.some(
          (e: any) => e.event === 'seeked',
        ),
      ),
    )
    .toBe(true);
  await player
    .getByRole('button', { name: 'Cancel playback', exact: true })
    .focus();
  await page.keyboard.press('Enter');
  await page.evaluate(() => {
    const p = (window as any).audioProbe;
    p.holdSeek = false;
    for (const e of p.elements) e.dispatchEvent(new Event('seeked'));
  });
  expect(
    await page.evaluate(() => (window as any).audioProbe.playCalls),
  ).toEqual([]);
  expect(await allPaused(page)).toBe(true);
  await play(page);
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
});

test('readiness that rises after a seek without any media event still starts both tracks', async ({
  page,
}) => {
  await immediateMedia(page);
  const player = await openPlayer(page);
  await play(page);
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
  await player.getByRole('button', { name: 'Pause', exact: true }).focus();
  await page.keyboard.press('Enter');
  await page.evaluate(() => {
    const p = (window as any).audioProbe;
    p.capPausedReady = 1;
    p.playCalls = [];
  });
  await play(page);
  // Held at HAVE_METADATA after the seek: nothing may start yet.
  await expect(
    player.getByRole('button', { name: 'Cancel playback', exact: true }),
  ).toBeVisible();
  await page.waitForTimeout(400);
  expect(
    await page.evaluate(() => (window as any).audioProbe.playCalls),
  ).toEqual([]);
  expect(await allPaused(page)).toBe(true);
  // Readiness rises quietly, as Linux WebKit can report it.
  await page.evaluate(() => {
    (window as any).audioProbe.capPausedReady = null;
  });
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
  const calls = await page.evaluate(() => (window as any).audioProbe.playCalls);
  expect(calls).toHaveLength(2);
  expect(Math.abs(calls[1].at - calls[0].at)).toBeLessThan(100);
});

test('stale play completion cannot replace a newer turn or restart an unmounted player', async ({
  page,
}) => {
  await immediateMedia(page);
  const player = await openPlayer(page);
  await page.evaluate(() => {
    (window as any).audioProbe.holdCall = true;
  });
  await play(page);
  await expect
    .poll(() => page.evaluate(() => !!(window as any).audioProbe.releasePlay))
    .toBe(true);
  // New turn replaces the pending operation; resolve the old play afterward.
  const transcript = page.getByRole('region', { name: /Transcript/ });
  await transcript.getByRole('button', { name: /^Play 0:00/ }).focus();
  await page.keyboard.press('Enter');
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
  await page.evaluate(() => {
    const p = (window as any).audioProbe;
    p.releasePlay();
    p.releasePlay = null;
  });
  await expect(transcript.locator('.transcript-segment').first()).toHaveClass(
    /is-playing/,
  );
  expect(
    await page.evaluate(() => (window as any).audioProbe.playCalls.length),
  ).toBe(4);
  expect(
    await page.evaluate(
      () =>
        (window as any).audioProbe.elements.filter(
          (e: HTMLAudioElement) => !e.paused,
        ).length,
    ),
  ).toBe(2);
  // Pause then hold another start's promise across ordinary navigation cleanup.
  await player.getByRole('button', { name: 'Pause', exact: true }).focus();
  await page.keyboard.press('Enter');
  await page.evaluate(() => {
    (window as any).audioProbe.holdCall = true;
  });
  await play(page);
  await expect
    .poll(() => page.evaluate(() => !!(window as any).audioProbe.releasePlay))
    .toBe(true);
  await page
    .getByRole('navigation', { name: 'Main navigation' })
    .getByRole('button', { name: 'Notebook', exact: true })
    .focus();
  await page.keyboard.press('Enter');
  await expect(player).toHaveCount(0);
  await page.evaluate(() => {
    (window as any).audioProbe.releasePlay();
  });
  expect(await allPaused(page)).toBe(true);
  expect(
    await page.evaluate(() => (window as any).audioProbe.playCalls.length),
  ).toBe(6);
  expect(
    await page.evaluate(() =>
      (window as any).audioProbe.elements.every(
        (e: HTMLAudioElement) => !e.getAttribute('src'),
      ),
    ),
  ).toBe(true);
});

test('both tracks remain audible and pause together at the existing turn boundary', async ({
  page,
}) => {
  await immediateMedia(page);
  const player = await openPlayer(page);
  const firstTurn = page
    .getByRole('region', { name: /Transcript/ })
    .locator('.transcript-segment')
    .first();
  await firstTurn.getByRole('button', { name: /^Play 0:00/ }).focus();
  await page.keyboard.press('Enter');
  await expect(
    player.getByRole('button', { name: 'Pause', exact: true }),
  ).toBeVisible();
  await expect(
    player.getByRole('button', { name: 'Play', exact: true }),
  ).toBeVisible({ timeout: 5000 });
  await expect(firstTurn).not.toHaveClass(/is-playing/);
  expect(await allPaused(page)).toBe(true);
  expect(
    await page.evaluate(() => (window as any).audioProbe.bothAtFullVolume),
  ).toBe(true);
  // This legacy turn ends at the next speaker's start. The slider's live
  // value rounds to whole seconds, while the attribute retains the bound.
  await expect(
    player.getByRole('slider', { name: 'Position' }),
  ).toHaveAttribute('value', '2500');
});
