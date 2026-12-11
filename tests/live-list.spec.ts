// The quiet live list: its notebook section under Cues, the dock's control
// and read-only peek, its off switch in Settings, and how a stopped list
// reads. Rust keeps the list (src-tauri/src/live_list.rs, tested there);
// these tests publish fictional lists through the stand-in fixture. No
// microphone, provider or network request is involved.
import { expect, test, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import type { ListItem, LiveList, Segment } from '../src/lib/types';

function serveFixture(page: Page) {
  return page.route('**/*', async (route) => {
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
}

async function openNotebook(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await serveFixture(page);
  await page.goto('/?live&keys=set');
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());
}

async function openCompanion(page: Page, height = 76) {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await page.setViewportSize({ width: 320, height });
  await serveFixture(page);
  await page.goto('/?window=cue&live');
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());
}

const lines: Segment[] = [
  {
    id: 'g1',
    atMs: 61_000,
    speaker: 'Speaker 1',
    speakerId: 0,
    text: 'Fictional: we move the seed swap to the north greenhouse.',
  },
  {
    id: 'g2',
    atMs: 75_000,
    speaker: 'You',
    text: 'Fictional: I will book the potting benches by Friday.',
  },
];

const item = (value: Partial<ListItem> & Pick<ListItem, 'id' | 'section'>) =>
  ({
    text: '',
    state: 'open',
    addedAtMs: 60_000,
    changedAtMs: 60_000,
    citations: [],
    ...value,
  }) as ListItem;

const midMeeting = (elapsed: number): LiveList => ({
  phase: 'updated',
  updatedAtMs: elapsed - 20_000,
  sections: ['action', 'topic'],
  items: [
    item({
      id: 'L1',
      section: 'action',
      text: 'Book the potting benches',
      owner: 'You',
      you: true,
      due: 'Friday',
      addedAtMs: elapsed - 30_000,
      changedAtMs: elapsed - 30_000,
      citations: [{ id: 'g2', atMs: 75_000, text: lines[1].text }],
    }),
    item({
      id: 'L2',
      section: 'action',
      text: 'Send the seed swap flyer',
      addedAtMs: 30_000,
      changedAtMs: 30_000,
    }),
    item({
      id: 'L3',
      section: 'action',
      text: 'Order compost',
      owner: 'Them',
      state: 'done',
      addedAtMs: 20_000,
      changedAtMs: 40_000,
    }),
    item({
      id: 'L4',
      section: 'topic',
      text: 'Seed swap venue',
      addedAtMs: 10_000,
      changedAtMs: 10_000,
    }),
    item({
      id: 'L5',
      section: 'topic',
      text: 'Bench bookings',
      current: true,
      addedAtMs: elapsed - 30_000,
      changedAtMs: elapsed - 30_000,
      citations: [{ id: 'g1', atMs: 61_000, text: lines[0].text }],
    }),
  ],
});

const section = (page: Page) =>
  page.getByRole('region', { name: 'Live list', exact: true });

test('with actions switched on in Rust, the notebook shows status, owners, new marks, retired items and topics', async ({
  page,
}) => {
  await openNotebook(page);
  await expect(section(page)).toHaveCount(0);

  await page.evaluate((list) => window.liveTest.publish({ liveList: list }), {
    phase: 'waiting',
    sections: ['action', 'topic'],
    items: [],
  } satisfies LiveList);
  await expect(section(page)).toContainText('Waiting for the conversation');
  await expect(section(page)).not.toContainText('Nothing here interrupts you.');

  const elapsed = 150_000;
  await page.evaluate(
    ({ list, transcript, elapsedMs }) =>
      window.liveTest.publish({ liveList: list, transcript, elapsedMs }),
    { list: midMeeting(elapsed), transcript: lines, elapsedMs: elapsed },
  );
  const list = section(page);
  await expect(list).toContainText('Updated 2:10 · next in about a minute');
  const actions = list.getByRole('listitem');
  await expect(actions).toHaveCount(3);
  // Open first, newest change first; the done item after, with its word.
  await expect(actions.nth(0)).toContainText('New: Book the potting benches');
  await expect(actions.nth(0)).toContainText('You');
  await expect(actions.nth(0)).toContainText('Friday');
  await expect(actions.nth(1)).toContainText('Send the seed swap flyer');
  await expect(actions.nth(1)).toContainText('Owner not named');
  await expect(actions.nth(1)).not.toContainText('New:');
  await expect(actions.nth(2)).toContainText('Order compost');
  await expect(actions.nth(2)).toContainText('Done');
  // Topics read inline in the order raised; the one talked about now is
  // marked, in words for screen readers.
  await expect(list.locator('.live-list-topic')).toHaveText([
    'Seed swap venue',
    / · ● Bench bookings \(talked about now\)$/,
  ]);
  // The list never takes focus when it changes.
  await expect(list.locator(':focus')).toHaveCount(0);

  // A citation opens the transcript at its line.
  await list
    .getByRole('button', { name: 'Show the line at 1:15 in the transcript' })
    .click();
  await expect(page.locator('#transcript-line-g2')).toBeFocused();
});

test('a stopped list says why, keeps its items, and cues and transcription carry on', async ({
  page,
}) => {
  await openNotebook(page);
  const stopped = midMeeting(150_000);
  stopped.phase = 'stopped';
  stopped.stopReason = 'the provider did not answer three times.';
  await page.evaluate(
    (list) => window.liveTest.publish({ liveList: list, elapsedMs: 150_000 }),
    stopped,
  );
  await expect(section(page).locator('.live-list-status')).toHaveText(
    'List stopped: the provider did not answer three times.',
  );
  // Said once, politely, as a cue stop is; nothing in the list interrupts.
  await expect(section(page).getByRole('status')).toHaveText(
    'List stopped: the provider did not answer three times.',
  );
  await expect(section(page)).toContainText('Book the potting benches');
  const session = await page.evaluate(() => window.liveTest.session());
  expect(session.status).toBe('running');
  expect(session.cuesPaused).toBe(false);

  await page.evaluate(() =>
    window.liveTest.publish({
      liveList: {
        phase: 'paused',
        sections: ['action', 'topic'],
        items: [],
      },
      cuesPaused: true,
    }),
  );
  await expect(section(page)).toContainText('List paused while cues are off');
  await expect(section(page).getByRole('alert')).toHaveCount(0);
  await expect(section(page).getByRole('status')).toHaveText('');
});

test('the dock shows a count of new items, and its peek lists open actions with the topic now pinned in view', async ({
  page,
}) => {
  await openCompanion(page);
  const control = page.locator('header.companion-bar .companion-list-toggle');
  await expect(control).toHaveCount(0);

  await page.evaluate(
    (list) => window.liveTest.publish({ liveList: list, elapsedMs: 150_000 }),
    midMeeting(150_000),
  );
  await expect(control).toHaveAccessibleName('Live list, 5 new items');
  await expect(control).toHaveText('5');
  await expect(control).toHaveAttribute('aria-expanded', 'false');

  await page.setViewportSize({ width: 320, height: 232 });
  await control.click();
  const peek = page.getByRole('region', { name: 'Live list' });
  await expect(peek).toBeVisible();
  await expect(peek).toContainText('Updated 2:10');
  const rows = peek.getByRole('listitem');
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(0)).toContainText('Book the potting benches');
  await expect(rows.nth(1)).toContainText('Send the seed swap flyer');
  await expect(rows.nth(2)).toContainText('Seed swap venue');
  // The topic talked about now stays in view below the items.
  const now = peek.locator('.companion-list-now');
  await expect(now).toContainText('Bench bookings');
  await expect(now).toBeInViewport();
  // Opening the peek counts the items as seen.
  await expect(control).toHaveAccessibleName('Live list');
  await expect(control).toHaveAttribute('aria-expanded', 'true');

  await peek.getByRole('button', { name: 'Expand live list' }).click();
  // The name says what the button does now; it is not also a pressed
  // toggle, which would read "Compact live list, pressed".
  await expect(
    peek.getByRole('button', { name: 'Compact live list' }),
  ).not.toHaveAttribute('aria-pressed');

  await page.keyboard.press('Escape');
  await expect(peek).toHaveCount(0);
  await expect(control).toBeFocused();

  // macOS WebKit, which the app runs in, leaves focus on the body after a
  // mouse click on a button; Escape still closes the peek from there.
  await control.click();
  await expect(peek).toBeVisible();
  await page.evaluate(() => (document.activeElement as HTMLElement).blur());
  await page.keyboard.press('Escape');
  await expect(peek).toHaveCount(0);
  await expect(control).toBeFocused();

  // Ten or more changes read 9+ on the pill.
  const many = midMeeting(400_000);
  many.items = Array.from({ length: 12 }, (_, index) =>
    item({
      id: `M${index}`,
      section: 'action',
      text: `Fictional task ${index}`,
      addedAtMs: 390_000,
      changedAtMs: 390_000,
    }),
  );
  await page.evaluate(
    (list) => window.liveTest.publish({ liveList: list, elapsedMs: 400_000 }),
    many,
  );
  await expect(control).toHaveText('9+');
  // The name holds what the pill shows, so a spoken "9+" finds it; the
  // exact count is its description.
  await expect(control).toHaveAccessibleName('Live list, 9+ new items');
  await expect(control).toHaveAccessibleDescription(
    'Live list: 12 new or changed. Show the list',
  );
});

test('the dense bar keeps every control inside 320px with the live list and prepared notes', async ({
  page,
}) => {
  await openCompanion(page);
  await page.evaluate(
    (list) =>
      window.liveTest.publish({
        liveList: list,
        elapsedMs: 150_000,
        preparedNotes: { notes: 'Fictional talking point.' },
      }),
    midMeeting(150_000),
  );
  const bar = page.locator('header.companion-bar');
  await expect(bar).toHaveClass(/has-six-controls/);
  const box = await bar.boundingBox();
  const controls = bar.locator('.companion-control');
  await expect(controls).toHaveCount(6);
  for (let i = 0; i < 6; i++) {
    const control = await controls.nth(i).boundingBox();
    expect(control!.x + control!.width).toBeLessThanOrEqual(
      box!.x + box!.width + 0.5,
    );
    expect(control!.width).toBeGreaterThanOrEqual(40);
  }
});

test('Settings: the live list is on by default and turns off as a boolean; a running session refuses a change', async ({
  page,
}) => {
  await serveFixture(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const box = page.getByRole('checkbox', { name: 'Keep a quiet live list' });
  await expect(box).toBeChecked();
  await expect(box).toHaveAccessibleDescription(/^On by default\./);
  await expect(box).toHaveAccessibleDescription(/labelled only Speaker/);
  await expect(box).toHaveAccessibleDescription(
    /keeps the topics talked about/,
  );
  await box.click();
  await expect(
    page.getByText('Live list off from the next live session.'),
  ).toBeVisible();
  await expect(box).not.toBeChecked();
  expect(
    await page.evaluate(() => window.providerKeysTest.preferences().liveList),
  ).toBe(false);
  await page.evaluate(() => window.providerKeysTest.setSessionRunning(true));
  await box.click();
  await expect(
    page.getByText('Change the live list when no live session is running.'),
  ).toBeVisible();
  await expect(box).not.toBeChecked();
});

test('before Start, the processing details name the list by default and omit it when turned off', async ({
  page,
}) => {
  await serveFixture(page);
  await page.goto('/?live&keys=set');
  const details = page.locator('details.session-details-disclosure');
  await details.locator('summary').click();
  await expect(details).toContainText(
    'Live list on: about once a minute, recent lines and the list so far go to Anthropic to keep the topics talked about.',
  );

  await page.goto('/?live&keys=set&liveList=off');
  await details.locator('summary').click();
  await expect(details).toContainText('Pause cues stops cue requests');
  await expect(details).not.toContainText('Live list');
});

test('as shipped, the list keeps topics only: the notebook and the dock say so', async ({
  page,
}) => {
  await openNotebook(page);
  const topicsOnly = (elapsed: number): LiveList => ({
    ...midMeeting(elapsed),
    sections: ['topic'],
    items: midMeeting(elapsed).items.filter((i) => i.section === 'topic'),
  });
  await page.evaluate((list) => window.liveTest.publish({ liveList: list }), {
    phase: 'waiting',
    sections: ['topic'],
    items: [],
  } satisfies LiveList);
  await expect(section(page)).toContainText(
    'Topics appear here as the meeting goes.',
  );
  await page.evaluate(
    (list) => window.liveTest.publish({ liveList: list, elapsedMs: 150_000 }),
    topicsOnly(150_000),
  );
  await expect(section(page)).not.toContainText('Actions');
  await expect(section(page).locator('.live-list-topic')).toHaveCount(2);
});

test('as shipped, the dock peek lists earlier topics and pins the one talked about now', async ({
  page,
}) => {
  await openCompanion(page, 232);
  const list = midMeeting(150_000);
  await page.evaluate(
    (value) => window.liveTest.publish({ liveList: value, elapsedMs: 150_000 }),
    {
      ...list,
      sections: ['topic'],
      items: list.items.filter((i) => i.section === 'topic'),
    } satisfies LiveList,
  );
  await page.locator('header.companion-bar .companion-list-toggle').click();
  const peek = page.getByRole('region', { name: 'Live list' });
  await expect(peek.getByRole('heading', { name: 'Topics' })).toBeVisible();
  await expect(peek.getByRole('listitem')).toHaveText(['Seed swap venue']);
  await expect(peek.locator('.companion-list-now')).toContainText(
    'Bench bookings',
  );
  await expect(peek).not.toContainText('Actions');
});

test('beside Pause cues, the list turns off for this session while cues carry on', async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await serveFixture(page);
  await page.goto('/?live&processor&hosted&keys=set');
  await page.waitForFunction(() => !!window.liveTest);
  await page.evaluate(() => window.liveTest.start());
  await expect(
    page.getByRole('button', { name: 'Turn off live list' }),
  ).toHaveCount(0);
  await page.evaluate(
    (list) => window.liveTest.publish({ liveList: list, elapsedMs: 150_000 }),
    midMeeting(150_000),
  );
  const off = page.getByRole('button', { name: 'Turn off live list' });
  await expect(off).toBeVisible();
  await expect(page.getByRole('button', { name: 'Pause cues' })).toBeVisible();
  await off.click();
  await expect(section(page)).toContainText(
    'List off for this session · cues carry on',
  );
  await expect(section(page)).toContainText('Book the potting benches');
  const on = page.getByRole('button', { name: 'Turn on live list' });
  // The name carries the state, as Pause and Resume cues do; a pressed
  // toggle would read "Turn on live list, pressed".
  await expect(on).not.toHaveAttribute('aria-pressed');
  expect(await page.evaluate(() => window.liveTest.session().cuesPaused)).toBe(
    false,
  );
  await on.click();
  await expect(section(page)).toContainText('next in about a minute');
  expect(await page.evaluate(() => window.liveTest.listOffCalls())).toEqual([
    true,
    false,
  ]);
});

test('the list is never read out when it updates; only a stop is said, once and politely', async ({
  page,
}) => {
  await openNotebook(page);
  await page.evaluate((list) => window.liveTest.publish({ liveList: list }), {
    phase: 'waiting',
    sections: ['action', 'topic'],
    items: [],
  } satisfies LiveList);
  // One polite region, there before anything is added, and empty.
  const spoken = section(page).locator('[role="status"], [aria-live]');
  await expect(spoken).toHaveCount(1);
  await expect(spoken).not.toHaveAttribute('aria-live', 'assertive');
  await expect(spoken).toHaveText('');
  await page.evaluate(() => {
    const target = document.querySelector(
      '.live-list [role="status"], .live-list [aria-live]',
    )!;
    const seen: string[] = [];
    new MutationObserver(() => seen.push(target.textContent ?? '')).observe(
      target,
      { childList: true, characterData: true, subtree: true },
    );
    (window as unknown as { listSaid: string[] }).listSaid = seen;
  });
  const said = () =>
    page.evaluate(() => (window as unknown as { listSaid: string[] }).listSaid);
  // Two minutes of updates, items added and changed: nothing is said.
  for (const elapsed of [150_000, 210_000]) {
    await page.evaluate(
      ({ list, elapsedMs }) =>
        window.liveTest.publish({ liveList: list, elapsedMs }),
      { list: midMeeting(elapsed), elapsedMs: elapsed },
    );
    await expect(section(page)).toContainText(
      `Updated ${elapsed === 150_000 ? '2:10' : '3:10'}`,
    );
  }
  expect(await said()).toEqual([]);
  await expect(spoken).toHaveText('');

  const stopped = midMeeting(240_000);
  stopped.phase = 'stopped';
  stopped.stopReason = 'the provider did not answer three times.';
  await page.evaluate(
    (list) => window.liveTest.publish({ liveList: list, elapsedMs: 240_000 }),
    stopped,
  );
  await expect(spoken).toHaveText(
    'List stopped: the provider did not answer three times.',
  );
  await expect(section(page).getByRole('alert')).toHaveCount(0);
  expect(await said()).toEqual([
    'List stopped: the provider did not answer three times.',
  ]);
});

test('with forced colours the new mark stays visible in the notebook and the dock peek', async ({
  page,
}) => {
  await openNotebook(page);
  await page.emulateMedia({ forcedColors: 'active', reducedMotion: 'reduce' });
  await page.evaluate(
    (list) => window.liveTest.publish({ liveList: list, elapsedMs: 150_000 }),
    midMeeting(150_000),
  );
  const markAgainstCanvas = (mark: import('@playwright/test').Locator) =>
    mark.evaluate((node) => {
      const own = getComputedStyle(node).backgroundColor;
      let parent = node.parentElement;
      let behind = 'rgba(0, 0, 0, 0)';
      while (parent && /rgba\(.*, 0\)$/.test(behind)) {
        behind = getComputedStyle(parent).backgroundColor;
        parent = parent.parentElement;
      }
      return { own, behind };
    });
  const notebookMark = section(page).locator('.live-list-new').first();
  await expect(notebookMark).toBeVisible();
  const inNotebook = await markAgainstCanvas(notebookMark);
  expect(inNotebook.own).not.toBe(inNotebook.behind);

  await openCompanion(page, 232);
  await page.emulateMedia({ forcedColors: 'active', reducedMotion: 'reduce' });
  await page.evaluate(
    (list) => window.liveTest.publish({ liveList: list, elapsedMs: 150_000 }),
    midMeeting(150_000),
  );
  await page.locator('header.companion-bar .companion-list-toggle').click();
  const peekMark = page
    .getByRole('region', { name: 'Live list' })
    .locator('.live-list-new')
    .first();
  await expect(peekMark).toBeVisible();
  const inPeek = await markAgainstCanvas(peekMark);
  expect(inPeek.own).not.toBe(inPeek.behind);
});
