import { expect, test, type Page } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-speaker-names';
const proposal = {
  id: '1',
  speakerId: 0,
  name: 'River',
  conflicted: false,
  sources: [{ id: 'intro', atMs: 12_000, text: 'My name is River.' }],
};
async function open(page: Page) {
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
  await page.evaluate(async (value) => {
    await window.liveTest.start();
    await window.liveTest.publish({
      sources: {
        microphone: true,
        application: 'Fictional Call',
        applicationAttached: true,
      },
      transcript: [
        {
          id: 'before',
          speaker: 'Speaker 1',
          speakerId: 0,
          atMs: 10_000,
          text: 'A fictional greenhouse update.',
        },
        {
          id: 'intro',
          speaker: 'Speaker 1',
          speakerId: 0,
          atMs: 12_000,
          text: 'My name is River.',
        },
      ],
    });
    await window.speakerNamesTest.set([value]);
  }, proposal);
  await page.getByRole('tab', { name: /Transcript/ }).click();
  await expect(
    page.getByRole('complementary', { name: 'Name suggestion for Speaker 1' }),
  ).toBeVisible();
}

test('source-backed suggestion does not rename until keyboard confirmation; original grouped segment is focusable', async ({
  page,
}) => {
  await open(page);
  await expect(
    page.getByRole('button', { name: 'Rename Speaker 1', exact: true }),
  ).toBeVisible();
  const offer = page.getByRole('complementary', {
    name: 'Name suggestion for Speaker 1',
  });
  await expect(offer).toContainText(
    'Words and speaker attribution may be wrong',
  );
  await offer.getByRole('button', { name: /Read introduction/ }).click();
  await expect(page.locator('#transcript-line-intro')).toBeFocused();
  await expect(page.getByRole('button', { name: 'Back to Ask' })).toHaveCount(
    0,
  );
  await offer.getByRole('button', { name: 'Use name', exact: true }).focus();
  await page.keyboard.press('Enter');
  await expect(
    page.getByRole('button', { name: 'Rename River', exact: true }),
  ).toBeVisible();
  await expect(offer).toHaveCount(0);
  await expect(page.locator('#transcript-line-intro')).toBeFocused();
  expect(
    await page.evaluate(() => window.speakerNamesTest.decisions()),
  ).toEqual([
    {
      session: await page.evaluate(() => window.liveTest.session().session),
      candidateId: '1',
      accept: true,
    },
  ]);
});

test('manual rename and explicit reset remain available; dismissal is explicit', async ({
  page,
}) => {
  await open(page);
  await page
    .getByRole('button', { name: 'Rename manually', exact: true })
    .click();
  const input = page.getByRole('textbox', { name: 'Speaker 1 name' });
  await expect(input).toBeFocused();
  await input.fill('Avery');
  await input.press('Enter');
  await expect(
    page.getByRole('button', { name: 'Rename Avery', exact: true }),
  ).toBeVisible();
  await expect(page.locator('.speaker-name-suggestion')).toHaveCount(0);
  await page.getByRole('button', { name: 'Rename Avery', exact: true }).click();
  await input.fill('');
  await input.press('Enter');
  await expect(
    page.getByRole('button', { name: 'Rename Speaker 1', exact: true }),
  ).toBeVisible();
  expect(
    await page.evaluate(() => window.speakerNamesTest.decisions()),
  ).toEqual([]);
});

test('conflict has two sources, no accept action, and dismissal returns focus to source', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(async (value) => {
    const state = window.liveTest.session();
    await window.liveTest.publish({
      transcript: state.transcript.map((line) =>
        line.id === 'before' ? { ...line, text: 'My name is Avery.' } : line,
      ),
    });
    await window.speakerNamesTest.set([
      {
        ...value,
        conflicted: true,
        sources: [
          ...value.sources,
          { id: 'before', atMs: 10_000, text: 'My name is Avery.' },
        ],
      },
    ]);
  }, proposal);
  await expect(page.locator('.speaker-name-suggestion')).toContainText(
    'Different names appear',
  );
  await expect(
    page.getByRole('button', { name: 'Use name', exact: true }),
  ).toHaveCount(0);
  await expect(page.locator('.speaker-name-source')).toHaveCount(2);
  await page
    .getByRole('button', { name: 'Dismiss name suggestion', exact: true })
    .click();
  await expect(page.locator('.speaker-name-suggestion')).toHaveCount(0);
  await expect(page.locator('#transcript-line-intro')).toBeFocused();
});

test('ticks do not query proposals; one in flight coalesces changes and rejects stale response', async ({
  page,
}) => {
  await open(page);
  const reads = await page.evaluate(() => window.speakerNamesTest.reads());
  await page.evaluate(async () => {
    for (let i = 0; i < 15; i++)
      await window.liveTest.publish({ elapsedMs: 30_000 + i });
  });
  expect(await page.evaluate(() => window.speakerNamesTest.reads())).toBe(
    reads,
  );
  await page.evaluate(async (value) => {
    window.speakerNamesTest.hold();
    await window.speakerNamesTest.set([{ ...value, id: '2', name: 'Old' }]);
  }, proposal);
  await expect
    .poll(() => page.evaluate(() => window.speakerNamesTest.reads()))
    .toBe(reads + 1);
  await page.evaluate(async (value) => {
    await window.speakerNamesTest.set([{ ...value, id: '3', name: 'Latest' }]);
    await window.speakerNamesTest.set([{ ...value, id: '4', name: 'Final' }]);
  }, proposal);
  expect(await page.evaluate(() => window.speakerNamesTest.reads())).toBe(
    reads + 1,
  );
  await page.evaluate(() => window.speakerNamesTest.release());
  await expect(page.locator('.speaker-name-suggestion')).toContainText('Final');
  await expect(page.locator('.speaker-name-suggestion')).not.toContainText(
    'Old',
  );
  expect(await page.evaluate(() => window.speakerNamesTest.reads())).toBe(
    reads + 2,
  );
});

test('Stop/replacement hides pending response; read and acceptance failures expose recovery', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.speakerNamesTest.failResponse());
  await page.getByRole('button', { name: 'Use name', exact: true }).click();
  await expect(
    page
      .getByRole('alert')
      .filter({ hasText: 'This suggestion could not be applied' }),
  ).toBeVisible();
  await expect(
    page.getByRole('button', { name: 'Rename Speaker 1', exact: true }),
  ).toBeVisible();
  await page.evaluate(async (value) => {
    window.speakerNamesTest.failRead();
    await window.speakerNamesTest.set([{ ...value, id: 'new' }]);
  }, proposal);
  await expect(
    page.getByRole('button', { name: 'Retry name suggestions' }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Retry name suggestions' }).click();
  await expect(page.locator('.speaker-name-suggestion')).toBeVisible();
  await page.evaluate(async (value) => {
    window.speakerNamesTest.hold();
    await window.speakerNamesTest.set([{ ...value, id: 'held' }]);
  }, proposal);
  await page.evaluate(async () => {
    await window.liveTest.publish({ status: 'ended' });
    window.speakerNamesTest.release();
  });
  await expect(page.locator('.speaker-name-suggestion')).toHaveCount(0);
  await page.evaluate(() =>
    window.liveTest.publish({
      status: 'running',
      session: 'replacement',
      speakerNameRevision: 0,
      transcript: [],
    }),
  );
  await expect(page.locator('.speaker-name-suggestion')).toHaveCount(0);
});

test('narrow suggestion wraps, preserves manual IME, has no serious accessibility findings', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page);
  const offer = page.locator('.speaker-name-suggestion');
  const bounds = await offer.boundingBox();
  expect(bounds!.x + bounds!.width).toBeLessThanOrEqual(390);
  const report = await new AxeBuilder({ page })
    .include('.speaker-name-suggestion')
    .analyze();
  expect(
    report.violations.filter((v) =>
      ['serious', 'critical'].includes(v.impact ?? ''),
    ),
  ).toEqual([]);
  await page
    .getByRole('button', { name: 'Rename manually', exact: true })
    .click();
  const input = page.getByRole('textbox', { name: 'Speaker 1 name' });
  await input.fill('Kai');
  await input.dispatchEvent('keydown', {
    key: 'Enter',
    isComposing: true,
    keyCode: 229,
  });
  await expect(input).toBeVisible();
  await input.press('Escape');
  await expect(
    page.getByRole('button', { name: 'Rename Speaker 1', exact: true }),
  ).toBeFocused();
});

test('new speech and a later proposal do not move a reader or steal source focus', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(async () => {
    const state = window.liveTest.session();
    const lines = Array.from({ length: 45 }, (_, i) => ({
      id: `reading-${i}`,
      speaker: `Speaker ${(i % 2) + 1}`,
      speakerId: i % 2,
      atMs: 20_000 + i * 5000,
      text: `Fictional greenhouse checkpoint ${i}. The sample team is checking soil moisture and battery readings before the next test.`,
    }));
    await window.liveTest.publish({
      transcript: [...state.transcript, ...lines],
    });
  });
  const anchor = page.locator('#transcript-line-reading-15');
  await anchor.scrollIntoViewIfNeeded();
  await anchor.focus();
  const top = (await anchor.boundingBox())!.y;
  await page.evaluate(async (value) => {
    const state = window.liveTest.session();
    await window.liveTest.publish({
      transcript: [
        ...state.transcript,
        {
          id: 'new-intro',
          speaker: 'Speaker 3',
          speakerId: 2,
          atMs: 300_000,
          text: 'My name is Avery.',
        },
      ],
    });
    await window.speakerNamesTest.set([
      value,
      {
        id: 'later',
        speakerId: 2,
        name: 'Avery',
        conflicted: false,
        sources: [
          { id: 'new-intro', atMs: 300_000, text: 'My name is Avery.' },
        ],
      },
    ]);
  }, proposal);
  await expect(page.locator('.speaker-name-suggestion')).toHaveCount(2);
  expect(Math.abs((await anchor.boundingBox())!.y - top)).toBeLessThan(2);
  await expect(anchor).toBeFocused();
});

test('a held old confirmation reply cannot focus a reused source or affect replacement suggestion', async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.speakerNamesTest.holdResponse());
  await page.getByRole('button', { name: 'Use name', exact: true }).click();
  await expect
    .poll(() => page.evaluate(() => window.speakerNamesTest.responsePending()))
    .toBe(true);
  await page.evaluate(async () => {
    await window.liveTest.publish({
      session: 'replacement',
      speakerNames: {},
      speakerNameRevision: 0,
      transcript: [
        {
          id: 'intro',
          atMs: 12_000,
          speaker: 'Speaker 1',
          speakerId: 0,
          text: 'My name is Kai.',
        },
      ],
    });
    await window.speakerNamesTest.set([
      {
        id: '2',
        speakerId: 0,
        name: 'Kai',
        conflicted: false,
        sources: [{ id: 'intro', atMs: 12_000, text: 'My name is Kai.' }],
      },
    ]);
  });
  const newOffer = page.locator('.speaker-name-suggestion');
  await expect(newOffer).toContainText('Kai');
  const newRename = page.getByRole('button', {
    name: 'Rename Speaker 1',
    exact: true,
  });
  await newRename.focus();
  await page.evaluate(() => window.speakerNamesTest.releaseResponse());
  await expect
    .poll(() => page.evaluate(() => window.speakerNamesTest.responsePending()))
    .toBe(false);
  await expect(newRename).toBeFocused();
  await expect(newOffer).toContainText('Kai');
  await expect(
    page.getByRole('button', { name: 'Rename River', exact: true }),
  ).toHaveCount(0);
});
