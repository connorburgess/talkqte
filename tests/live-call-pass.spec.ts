// What a person sees at a glance during a call: nothing cut in the
// companion's bar, nothing untrue in the notebook, and no control that moves
// from under the pointer. Fictional stand-in only: no microphone, provider or
// network request.
import { expect, test, type Page } from '@playwright/test';
import { standIn, startLive } from './fixtures/stand-in';
import type { LiveList, Segment } from '../src/lib/types';

const lines = (count: number): Segment[] =>
  Array.from({ length: count }, (_, index) => ({
    id: `p${index}`,
    atMs: 9_000 * (index + 1),
    speaker: index % 2 ? 'You' : 'Speaker 1',
    ...(index % 2 ? {} : { speakerId: 0 }),
    text: `Fictional line ${index} about the seed swap and the greenhouse roof.`,
  }));
const list = (phase: LiveList['phase'], stopReason?: string): LiveList => ({
  phase,
  updatedAtMs: 60_000,
  ...(stopReason ? { stopReason } : {}),
  sections: ['topic'],
  items: ['Greenhouse roof', 'Seed swap room'].map((text, index) => ({
    id: `T${index}`,
    section: 'topic',
    text,
    state: 'open',
    addedAtMs: 10_000,
    changedAtMs: 10_000,
    current: index === 1,
    citations: [],
  })),
});

async function open(page: Page, width: number, height: number, path: string) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width, height });
  await standIn(page, path);
  await startLive(page);
}
const publish = (page: Page, value: Record<string, unknown>) =>
  page.evaluate((value) => window.liveTest.publish(value as never), value);

for (const notes of [false, true])
  test(`the bar spells out a microphone that is not on, whole, with ${notes ? 'six' : 'five'} controls`, async ({
    page,
  }) => {
    await open(page, 320, 76, '/?window=cue&live');
    await publish(page, {
      transcript: lines(4),
      liveList: list('updated'),
      model: 'on',
      ...(notes ? { preparedNotes: { notes: 'Fictional point.' } } : {}),
    });
    const bar = page.locator('header.companion-bar');
    await expect(bar.locator('.companion-control')).toHaveCount(notes ? 6 : 5);
    await page.evaluate(() => document.fonts.ready);
    for (const [status, word] of [
      ['starting', 'Starting…'],
      // Stopping ends the list and the notes, so six never say it.
      ...(notes ? [] : [['stopping', 'Stopping…'] as const]),
      ['error', 'No mic'],
    ] as const) {
      await page.evaluate(
        (status) =>
          window.microphoneTest.send({
            status,
            activity: 'quiet',
            canStart: status === 'error',
          }),
        status,
      );
      const words = bar.getByRole('status');
      await expect(words).toContainText(word);
      // Assistive technology hears the word the notebook shows.
      if (status === 'error') await expect(words).toContainText('Unavailable');
      const fit = await words.evaluate((element) => {
        const box = element.getBoundingClientRect();
        const area = element
          .closest('.companion-status')!
          .getBoundingClientRect();
        const glyphs = [
          ...element.closest('.companion-status')!.querySelectorAll('svg'),
        ].map((glyph) => glyph.getBoundingClientRect().bottom);
        return {
          cut: element.scrollWidth > element.clientWidth + 1,
          inside: box.right <= area.right + 0.5 && box.bottom <= area.bottom,
          underGlyphs: box.top >= Math.max(...glyphs) - 1,
        };
      });
      expect(fit, word).toEqual({
        cut: false,
        inside: true,
        underGlyphs: true,
      });
    }
  });

test('the list peek keeps the error ink for a list that stopped', async ({
  page,
}) => {
  await open(page, 320, 232, '/?window=cue&live');
  await publish(page, { transcript: lines(4), liveList: list('off') });
  await page.getByRole('button', { name: /^Live list/ }).click();
  const status = page.locator('.companion-list-status');
  const ink = () =>
    status.evaluate((element) => {
      const probe = document.createElement('i');
      element.append(probe);
      const named = (name: string) => {
        probe.style.color = `var(${name})`;
        return getComputedStyle(probe).color;
      };
      const [danger, muted] = [named('--danger'), named('--muted')];
      probe.remove();
      const color = getComputedStyle(element).color;
      return color === danger ? 'error' : color === muted ? 'muted' : color;
    });
  await expect(status).toHaveText('List off for this session · cues carry on');
  expect(await ink()).toBe('muted');
  await publish(page, { liveList: list('paused') });
  await expect(status).toHaveText('List paused while cues are off');
  expect(await ink()).toBe('muted');
  await publish(page, {
    liveList: list('stopped', 'the provider did not answer.'),
  });
  await expect(status).toHaveText('List stopped: the provider did not answer.');
  expect(await ink()).toBe('error');
});

test('with cues turned off or stopped, the cue’s place says so', async ({
  page,
}) => {
  await open(page, 1320, 880, '/?live&processor&hosted');
  const cues = page.getByRole('complementary', { name: 'Question companion' });
  await expect(cues).toContainText('A little room to think.');
  await page.getByRole('button', { name: 'Turn off cues' }).click();
  await expect(cues).toContainText('Cues are off.');
  await expect(cues).toContainText('New speech won’t trigger cues.');
  await expect(cues).not.toContainText('A little room to think.');
  await page.evaluate(() =>
    window.liveTest.setProcessing({ issue: 'keyRateLimited' }),
  );
  await expect(cues).toContainText('Cues are off.');
  await expect(cues).not.toContainText('Nothing to answer.');
});

test('a microphone lost during the session is not said to have never started', async ({
  page,
}) => {
  await open(page, 1320, 880, '/');
  await publish(page, {
    transcript: lines(4),
    sources: {
      microphone: false,
      application: 'System audio',
      applicationAttached: true,
      microphoneUnavailable: 'disconnected',
    },
  });
  const alert = page.getByRole('alert');
  await expect(alert).toHaveText(
    'The microphone stopped during this session, so your own voice is no longer transcribed. Only call audio is heard. Check that it is connected, then start a new session.',
  );
  await expect(alert).not.toContainText('did not start');
});

for (const width of [1320, 900, 390])
  test(`at ${width}px Stop live session stays where it was pressed while its question is open`, async ({
    page,
  }) => {
    await open(page, width, 880, '/?live&processor&hosted');
    await publish(page, { transcript: lines(4) });
    const stop = page.getByRole('button', { name: 'Stop live session' });
    const status = page.locator('.microphone-unified-status');
    await page.evaluate(() => document.fonts.ready);
    const before = (await stop.boundingBox())!;
    const beside = (await status.boundingBox())!;
    await stop.click();
    const question = page.getByRole('group', { name: 'End this meeting?' });
    await expect(question).toBeVisible();
    const after = (await stop.boundingBox())!;
    expect(Math.abs(after.x - before.x)).toBeLessThanOrEqual(1);
    expect(Math.abs(after.y - before.y)).toBeLessThanOrEqual(1);
    const still = (await status.boundingBox())!;
    expect(Math.abs(still.y - beside.y)).toBeLessThanOrEqual(1);
    const box = (await question.boundingBox())!;
    expect(box.y).toBeGreaterThanOrEqual(after.y + after.height);
    expect(box.x + box.width).toBeLessThanOrEqual(width);
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBeLessThanOrEqual(width);
  });

test('no strip of a line shows above what stays at the top of the transcript', async ({
  page,
}) => {
  await open(page, 1320, 880, '/');
  await publish(page, { transcript: lines(40) });
  await page.getByRole('tab', { name: /Transcript/ }).click();
  const panel = page.locator('#transcript-panel');
  /** How far below the panel's top edge the kept heading starts. */
  const gap = (selector: string) =>
    panel.evaluate((element, selector) => {
      element.scrollTop = element.scrollHeight / 2;
      return (
        element.querySelector(selector)!.getBoundingClientRect().top -
        element.getBoundingClientRect().top
      );
    }, selector);
  await expect(page.getByLabel('Find in live transcript')).toBeVisible();
  expect(Math.abs(await gap('.live-find'))).toBeLessThanOrEqual(1);
  await page.getByRole('button', { name: /Select lines/ }).click();
  await expect(page.getByText('Select the lines to ask about')).toBeVisible();
  expect(Math.abs(await gap('.select-lines-head'))).toBeLessThanOrEqual(1);
});
