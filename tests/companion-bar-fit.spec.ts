// The companion bar never draws its status over its controls, at the native
// window's width (320 logical px in every mode; src-tauri/src/companion.rs),
// in every state that lengthens the status area. Fictional stand-in fixtures
// only: no microphone, provider or network request.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type { MicrophoneSnapshot } from '../src/lib/microphone';
import type { Segment } from '../src/lib/types';

async function companion(page: Page, height: number) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height });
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
  await page.evaluate(() => window.liveTest.start());
}

const lines = (count: number): Segment[] =>
  Array.from({ length: count }, (_, i) => ({
    id: `f${i}`,
    atMs: i * 1_000,
    speaker: i % 2 ? 'You' : 'Speaker 1',
    text: `Fictional line ${i}.`,
  }));

const prepared = { notes: 'Fictional talking point for the garden tour.' };

type Case = {
  name: string;
  mic: Partial<MicrophoneSnapshot> | null;
  publish: Record<string, unknown>;
  count: number;
};

// Each state lengthens the status area in a different way; all keep the
// densest control set (Prepared notes present).
const cases: Case[] = [
  {
    name: 'listening, both sources, sending to the model, auto-started',
    mic: { status: 'listening', activity: 'active' },
    publish: {
      autoStarted: true,
      transcription: { provider: 'Deepgram', audioApproved: true },
      sources: { microphone: true, application: 'System audio' },
      model: 'sending',
      modelProvider: 'Anthropic',
      preparedNotes: prepared,
    },
    count: 1_234,
  },
  {
    name: 'recording audio on this Mac, both sources, sending, auto-started',
    mic: { status: 'listening', activity: 'active' },
    publish: {
      autoStarted: true,
      recordingAudio: true,
      transcription: { provider: 'Deepgram', audioApproved: true },
      sources: { microphone: true, application: 'System audio' },
      model: 'sending',
      modelProvider: 'Anthropic',
      preparedNotes: prepared,
    },
    count: 12_345,
  },
  {
    name: 'recording audio with cue processing off and an issue',
    mic: { status: 'listening', activity: 'active' },
    publish: {
      autoStarted: true,
      recordingAudio: true,
      transcription: { provider: 'Deepgram', audioApproved: true },
      model: 'stopped',
      modelIssue: 'keyRejected',
      modelProvider: 'Anthropic',
      preparedNotes: prepared,
    },
    count: 9_999,
  },
  {
    name: 'cue processing off with an issue',
    mic: { status: 'listening', activity: 'active' },
    publish: {
      autoStarted: true,
      transcription: { provider: 'Deepgram', audioApproved: true },
      model: 'stopped',
      modelIssue: 'keyRejected',
      modelProvider: 'Anthropic',
      preparedNotes: prepared,
    },
    count: 9_999,
  },
  {
    name: 'cues paused',
    mic: { status: 'listening', activity: 'quiet' },
    publish: {
      cuesPaused: true,
      transcription: { provider: 'ElevenLabs', audioApproved: true },
      preparedNotes: prepared,
    },
    count: 987,
  },
  {
    name: 'microphone not listening: the status is spelled out',
    mic: {
      status: 'error',
      message: 'Fictional: the microphone was unplugged.',
    },
    publish: {
      transcription: { provider: 'Deepgram', stopped: 'network' },
      model: 'on',
      modelProvider: 'Anthropic',
      preparedNotes: prepared,
    },
    count: 4_321,
  },
  {
    name: 'application audio alone, sending',
    mic: null,
    publish: {
      autoStarted: true,
      sourceSession: true,
      transcription: { provider: 'Deepgram', audioApproved: true },
      model: 'sending',
      modelProvider: 'Anthropic',
      preparedNotes: prepared,
    },
    count: 120,
  },
];

for (const size of ['standard', 'large'] as const) {
  for (const item of cases) {
    test(`${size} text: nothing in the bar overlaps (${item.name})`, async ({
      page,
    }) => {
      await companion(page, size === 'large' ? 276 : 232);
      if (size === 'large')
        await page.evaluate(() => window.liveTest.setQuestionSize('large'));
      if (item.mic)
        await page.evaluate(
          (value) => window.microphoneTest.send(value),
          item.mic,
        );
      await page.evaluate(
        ([value, transcript]) =>
          window.liveTest.publish({ ...value, transcript } as never),
        [item.publish, lines(item.count)] as const,
      );
      const bar = page.locator('header.companion-bar');
      await expect(
        bar.getByRole('button', { name: 'Prepared notes', exact: true }),
      ).toBeVisible();
      await expect(bar.locator('.companion-transcript-count')).not.toHaveText(
        '0',
      );

      const layout = await bar.evaluate((header) => {
        const box = (el: Element) => {
          const r = el.getBoundingClientRect();
          return { left: r.left, right: r.right, top: r.top, bottom: r.bottom };
        };
        const status = header.querySelector('.companion-status')!;
        const statusBox = box(status);
        const clips = getComputedStyle(status).overflowX !== 'visible';
        // What can be seen of each piece of the status: its box, clipped to
        // the status area only when that area really clips its content.
        const pieces = [
          ...status.querySelectorAll(
            'svg, .status-dot, strong, [role="status"]:not(.visually-hidden)',
          ),
        ]
          .filter((el) => (el as HTMLElement).getClientRects().length > 0)
          .map((el) => {
            const r = box(el);
            return {
              what: el.tagName + '.' + (el.getAttribute('class') ?? ''),
              left: clips ? Math.max(r.left, statusBox.left) : r.left,
              right: clips ? Math.min(r.right, statusBox.right) : r.right,
            };
          })
          .filter((r) => r.right - r.left > 0.5);
        // The status area's own press lies over it on purpose; these are the
        // controls beside it.
        const controls = [...header.querySelectorAll('.companion-control')].map(
          (b) => ({
            name: b.getAttribute('aria-label') ?? b.textContent ?? '',
            ...box(b),
          }),
        );
        return {
          statusBox,
          pieces,
          controls,
          clips,
          statusOverflows: status.scrollWidth > status.clientWidth + 1,
          barScrolls: header.scrollWidth > header.clientWidth + 1,
          innerWidth,
        };
      });

      const overlaps: string[] = [];
      for (const control of layout.controls) {
        const hit = (left: number, right: number) =>
          right > control.left + 0.5 && left < control.right - 0.5;
        if (hit(layout.statusBox.left, layout.statusBox.right))
          overlaps.push(`status area under ${control.name}`);
        for (const piece of layout.pieces)
          if (hit(piece.left, piece.right))
            overlaps.push(`${piece.what} under ${control.name}`);
        expect(control.right, `${control.name} on screen`).toBeLessThanOrEqual(
          layout.innerWidth,
        );
        expect(
          control.right - control.left,
          control.name,
        ).toBeGreaterThanOrEqual(44);
      }
      expect(overlaps).toEqual([]);
      expect(layout.barScrolls).toBe(false);
      // Content that does not fit is clipped inside the status area, never
      // drawn beyond it.
      if (layout.statusOverflows) expect(layout.clips).toBe(true);
    });
  }
}

test('Mic only · Unavailable fits compact 320x76 companion bounds even when stale prompts exist', async ({
  page,
}) => {
  await companion(page, 76);
  await page.evaluate(() =>
    window.microphoneTest.send({
      status: 'error',
      canStart: true,
      activity: 'quiet',
      message: null,
    }),
  );
  await page.evaluate(() =>
    window.liveTest.publish({
      status: 'ready',
      live: false,
      overlayEnabled: true,
      notesPeekOpen: true,
      hasPreparedNotes: true,
      transcriptPeekOpen: true,
      callPrompt: {
        id: 1,
        application: 'Fictional Call',
        kind: 'meeting',
      },
    } as never),
  );

  const bar = page.locator('header.companion-bar');
  await expect(bar.locator('.companion-status')).toContainText('Mic only');
  await expect(bar.locator('.companion-status')).toContainText('Unavailable');
  await expect(page.locator('#dock-notes-peek')).toHaveCount(0);
  await expect(page.locator('#companion-transcript-peek')).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Not now', exact: true }),
  ).toHaveCount(0);

  const fit = await page.evaluate(() => {
    const main = document.querySelector('main')!;
    const barEl = document.querySelector('header.companion-bar')!;
    return {
      mainScrollHeight: main.scrollHeight,
      mainScrollWidth: document.documentElement.scrollWidth,
      barHeight: barEl.getBoundingClientRect().height,
      innerHeight,
      innerWidth,
    };
  });
  expect(fit.mainScrollHeight).toBeLessThanOrEqual(76);
  expect(fit.mainScrollWidth).toBeLessThanOrEqual(320);
  expect(fit.barHeight).toBeGreaterThanOrEqual(44);
  expect(fit.barHeight).toBeLessThanOrEqual(76);
});
