// The quiet live list: its notebook section under Cues, the dock's control
// and read-only peek, its off switch in Settings, and how a stopped list
// reads. Rust keeps the list (src-tauri/src/live_list.rs, tested there);
// these tests publish fictional lists through the stand-in fixture. No
// microphone, provider or network request is involved.
import { expect, test, type Locator, type Page } from '@playwright/test';
import type {} from './fixtures/native-microphone';
import { cue } from './fixtures/stand-in';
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
  // Topics read inline in the order raised; the last recorded topic is
  // marked, in words for screen readers.
  await expect(list.locator('.live-list-topic')).toHaveText([
    'Seed swap venue',
    / · ● Bench bookings \(last topic\) 1:01$/,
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

test('the dock shows a count of new items, and its peek lists open actions with the last topic pinned in view', async ({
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
  // The last recorded topic stays in view below the items.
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
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Cues & companion', exact: true })
    .click();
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

test('as shipped, the dock peek lists earlier topics and pins the last recorded topic', async ({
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
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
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

const retainedStates = [
  ['paused', 'List paused while cues are off'],
  ['off', 'List off for this session · cues carry on'],
  ['stopped', 'List stopped: the provider did not answer.'],
  ['skipped', 'Last update 12:00 · the last minute was skipped'],
] as const;

function retained(
  phase: LiveList['phase'],
  mixed = false,
  fresh = false,
): LiveList {
  const base = midMeeting(740_000);
  const topic = item({
    id: 'Delivery',
    section: 'topic',
    current: true,
    text: fresh ? 'Staffing' : 'Delivery',
  });
  return {
    ...base,
    phase,
    updatedAtMs: fresh ? 780_000 : 720_000,
    sections: mixed ? base.sections : ['topic'],
    items: mixed ? [...base.items.filter((i) => !i.current), topic] : [topic],
  };
}

const publishList = (page: Page, value: LiveList) =>
  page.evaluate(
    (liveList) =>
      window.liveTest.publish({
        liveList,
        elapsedMs: liveList.updatedAtMs === 780_000 ? 780_000 : 755_000,
        cuesPaused: liveList.phase === 'paused',
      }),
    value,
  );

test('retained notebook topics describe the snapshot through resume and session end', async ({
  page,
}) => {
  await openNotebook(page);
  await page.evaluate(() => window.liveTest.say('Delivery will be on Friday.'));
  const list = section(page);
  for (const [phase, status] of retainedStates) {
    await publishList(page, retained(phase));
    await expect(list.locator('.live-list-status')).toHaveText(status);
    await expect(list.locator('.live-list-topic')).toHaveText(
      'Delivery (last topic)',
    );
    await expect(list.locator('.live-list-current, .is-current')).toHaveCount(
      0,
    );
    await expect(list.getByRole('status')).toHaveText(
      phase === 'stopped' ? status : '',
    );
    await expect(list.locator(':focus')).toHaveCount(0);
  }
  await publishList(page, retained('paused'));
  await expect(list).toContainText('List paused');
  await publishList(page, retained('updated'));
  await expect(list).toContainText('Updated 12:00');
  await expect(list).toContainText('Delivery (last topic)');
  await publishList(page, retained('updated', false, true));
  await expect(list).toContainText('Updated 13:00');
  await expect(list.locator('.is-current')).toContainText(
    'Staffing (last topic)',
  );
  await expect(list.locator('.live-list-current')).toHaveAttribute(
    'aria-hidden',
    'true',
  );
  await page.evaluate(
    (liveList) =>
      window.liveTest.publish({
        status: 'ended',
        endPrompt: undefined,
        liveList,
      }),
    retained('ended', false, true),
  );
  await expect(list).toContainText('Last update 13:00');
  await expect(list.locator('.live-list-topic')).toHaveText('Staffing');
  await expect(list.locator('.live-list-current, .is-current')).toHaveCount(0);
});

for (const mixed of [false, true]) {
  test(`retained topic and status in the narrow dock with ${mixed ? 'mixed items' : 'one topic'}`, async ({
    page,
  }) => {
    await openCompanion(page, 232);
    const toggle = page.locator('header.companion-bar .companion-list-toggle');
    const peek = page.getByRole('region', { name: 'Live list' });
    const pin = peek.locator('.companion-list-now');
    const close = peek.getByRole('button', { name: 'Close live list' });
    await publishList(page, retained('updated', mixed));
    await toggle.press('Enter');
    await close.focus();
    for (const [phase, status] of retainedStates) {
      await publishList(page, retained(phase, mixed));
      const reason = peek.locator('.companion-list-status');
      await expect(reason).toHaveText(status);
      await expect(reason).toBeInViewport({ ratio: 1 });
      await expect(pin).toBeInViewport({ ratio: 1 });
      await expect(pin).toContainText('Last topic');
      await expect(pin).toContainText('Delivery');
      await expect(pin).not.toContainText(/\bnow\b/i);
      await expect(peek.getByRole('status')).toHaveCount(
        mixed && phase !== 'skipped' ? 1 : 0,
      );
      await expect(peek.locator('.companion-list-empty')).toHaveCount(0);
      await expect(close).toBeFocused();
    }
    await publishList(page, retained('paused', mixed));
    await expect(peek).toContainText('List paused');
    await page.keyboard.press('Escape');
    await expect(toggle).toBeFocused();
    await publishList(page, retained('updated', mixed));
    await toggle.press('Enter');
    await expect(peek).toContainText('Updated 12:00');
    await expect(pin).toContainText('Delivery');
    await expect(pin).not.toContainText(/\bnow\b/i);
    await publishList(page, retained('updated', mixed, true));
    await expect(peek).toContainText('Updated 13:00');
    await expect(pin).toContainText('Staffing');
    await expect(peek.getByRole('status')).toHaveCount(0);
    await publishList(page, { ...retained('paused'), items: [] });
    await expect(peek.locator('.companion-list-empty')).toHaveText(
      'List paused while cues are off',
    );
    await expect(peek.locator('.companion-list-status')).toHaveCount(0);
    await page.evaluate(() =>
      window.liveTest.publish({ status: 'ended', endPrompt: undefined }),
    );
    await expect(peek).toHaveCount(0);
  });
}

for (const mixed of [false, true]) {
  test(`keyboard disclosure of the last topic with ${mixed ? 'mixed rows' : 'a lone pin'}`, async ({
    page,
    browserName,
  }) => {
    await openCompanion(page, 232);
    const toggle = page.locator('header.companion-bar .companion-list-toggle');
    const peek = page.getByRole('region', { name: 'Live list' });
    const scroll = peek.getByRole('group', { name: 'Live list items' });
    const pin = peek.getByRole('button', { name: /Last topic/i });
    const question = 'Who will receive the crates?';
    await page.evaluate(
      (next) => window.liveTest.setCue(next),
      cue({ kind: 'Owner', question, held: true }),
    );
    const replace = async (text: string) => {
      const list = retained('stopped', mixed);
      list.items.find((row) => row.current)!.text = text;
      await publishList(page, list);
    };
    await replace('Delivery');
    await toggle.press('Enter');
    await expect(peek).toContainText('Delivery');
    await expect(pin).toHaveCount(0);
    const prefix =
      'Friday delivery schedule for refrigerated containers at the distribution warehouse — entrance: ';
    await replace(prefix + 'northern');
    await expect(pin).toHaveAccessibleName(
      'Last topic: ' + prefix + 'northern',
    );
    await scroll.focus();
    // macOS WebKit uses Option+Tab to include buttons in keyboard travel.
    const tab =
      browserName === 'webkit' && process.platform === 'darwin'
        ? 'Alt+Tab'
        : 'Tab';
    for (let i = 0; i < (mixed ? 4 : 1); i++) await page.keyboard.press(tab);
    await expect(pin).toBeFocused();
    const detail = scroll.locator('.companion-list-detail');
    const visibleLines = () =>
      detail.evaluate((node) => {
        const range = document.createRange();
        range.selectNodeContents(node);
        const box = node.parentElement!.getBoundingClientRect();
        return Array.from(
          range.getClientRects(),
          (line) =>
            line.bottom <= box.bottom + 1 &&
            line.top >= box.top - 1 &&
            line.left >= box.left - 1 &&
            line.right <= box.right + 1,
        );
      });
    const readingEnd = async () => (await visibleLines()).at(-1);
    const readWithArrows = async () => {
      await page.keyboard.press('Home');
      const seen = await visibleLines();
      expect(seen[0]).toBe(true);
      // Bounded keyboard travel. Each wrapped line must be completely
      // readable at some step, including the final distinguishing word.
      for (let step = 0; step < 40 && !seen.at(-1); step++) {
        await page.keyboard.press('ArrowDown');
        const visible = await visibleLines();
        visible.forEach((value, index) => {
          seen[index] ||= value;
        });
      }
      expect(seen).toEqual(Array(seen.length).fill(true));
      expect(await readingEnd()).toBe(true);
      await expect(pin).toBeFocused();
    };
    for (const tall of [false, true]) {
      if (tall) {
        await peek
          .getByRole('button', { name: 'Expand live list' })
          .press('Enter');
        await page.setViewportSize({ width: 320, height: 392 });
        await pin.focus();
      }
      await page.keyboard.press('Enter');
      await expect(pin).toHaveAttribute('aria-expanded', 'true');
      await expect(detail).toHaveAttribute('aria-hidden', 'true');
      await expect(detail).toHaveText(prefix + 'northern');
      if (!tall) expect(await readingEnd()).toBe(false);
      await page.keyboard.press('End');
      await expect.poll(readingEnd).toBe(true);
      await expect(pin).toBeFocused();
      await expect(peek.locator('.companion-list-status')).toBeInViewport({
        ratio: 1,
      });
      await expect(
        peek.getByRole('button', { name: 'Show the current cue' }),
      ).toBeInViewport({ ratio: 1 });
      await readWithArrows();
      if (!tall) {
        const lastPosition = await scroll.evaluate((node) => node.scrollTop);
        await page.keyboard.press('ArrowUp');
        expect(await scroll.evaluate((node) => node.scrollTop)).toBeLessThan(
          lastPosition,
        );
        await page.keyboard.press('Home');
        await expect.poll(readingEnd).toBe(false);
      }
      await page.keyboard.press('Space');
      await expect(detail).toHaveCount(0);
      await page.keyboard.press('Space');
      await expect(pin).toHaveAttribute('aria-expanded', 'true');
      await replace(prefix + 'southern');
      await expect(pin).toHaveAccessibleName(
        'Last topic: ' + prefix + 'southern',
      );
      await expect(pin).toBeFocused();
      await expect(pin).toHaveAttribute('aria-expanded', 'false');
      await page.keyboard.press('Enter');
      await expect(detail).toHaveText(prefix + 'southern');
      await readWithArrows();
      await page.keyboard.press('Home');
      await page.keyboard.press('End');
      await expect.poll(readingEnd).toBe(true);
      await page.keyboard.press('Enter');
      await replace(prefix + 'northern');
      await expect(pin).toHaveAccessibleName(
        'Last topic: ' + prefix + 'northern',
      );
    }
    await replace('Delivery');
    await expect(scroll).toBeFocused();
    await expect(pin).toHaveCount(0);
    await replace('Friday delivery schedule for the northern warehouse');
    await expect(pin).toHaveAccessibleName(/northern warehouse/);
    await pin.press('Space');
    await page.setViewportSize({ width: 900, height: 392 });
    await expect(pin).toHaveCount(0);
    await expect(scroll).toBeFocused();
    await page.setViewportSize({ width: 320, height: 392 });
    await expect(pin).toHaveAttribute('aria-expanded', 'false');
    await pin.press('Enter');
    await page.keyboard.press('Escape');
    await expect(toggle).toBeFocused();
    await toggle.press('Enter');
    await expect(pin).toHaveAttribute('aria-expanded', 'false');
    await pin.press('Enter');
    await peek
      .getByRole('button', { name: 'Show the current cue' })
      .press('Enter');
    await expect(peek).toHaveCount(0);
    await expect(
      page.getByRole('region', { name: 'Suggested question' }),
    ).toContainText(question);
    expect(
      await page.evaluate(() =>
        window.qaTest.calls.filter(
          (call) => call.command === 'open_meeting_panel',
        ),
      ),
    ).toEqual([]);
  });
}

// Rust sends surviving sources in priority order, independent of clock order.
const topicSnapshot = (sources: Segment[]): LiveList => ({
  phase: 'updated',
  updatedAtMs: 120_000,
  sections: ['topic'],
  items: [
    item({
      id: 'venue',
      section: 'topic',
      text: 'Seed swap venue',
      current: true,
      citations: sources.map(({ id, atMs, text }) => ({ id, atMs, text })),
      sourceRemoved: sources.length === 0,
    }),
  ],
});

async function watchTopicRequests(page: Page) {
  const origin = new URL(page.url()).origin;
  let external = 0;
  await page.route(
    (url) => url.origin !== origin,
    (route) => {
      external++;
      return route.abort();
    },
  );
  // Opening the notebook can finish before the startup reads resolve.
  // Wait for their replies, then verify the entire history at both boundaries.
  const startup = [
    'provider_keys_status',
    'transcription_provider',
    'transcription_provider',
  ];
  await page.waitForFunction(
    (expected) => window.providerKeysTest.replies.length >= expected,
    startup.length,
  );
  const checkRequests = async () => {
    const requests = await page.evaluate(() => ({
      askOrPanel: window.qaTest.calls.filter(
        ({ command }) =>
          command === 'ask_question' || command === 'open_meeting_panel',
      ).length,
      providerKeys: window.providerKeysTest.calls.map(({ command }) => command),
      replies: window.providerKeysTest.replies.length,
    }));
    expect(requests).toEqual({
      askOrPanel: 0,
      providerKeys: startup,
      replies: startup.length,
    });
    expect(external).toBe(0);
  };
  await checkRequests();
  return checkRequests;
}

test('notebook topic source follows keyboard activation and stays on the cited line during updates', async ({
  page,
  browserName,
}) => {
  await openNotebook(page);
  const checkRequests = await watchTopicRequests(page);
  const notes = page.locator('#notes-tab');
  await notes.focus();
  const liveList = topicSnapshot([lines[0]]);
  await page.evaluate((value) => window.liveTest.publish(value), {
    liveList,
    transcript: lines,
    elapsedMs: 150_000,
  });
  const list = section(page);
  const source = list.getByRole('button', {
    name: 'Show source for Seed swap venue at 1:01',
    exact: true,
  });
  await expect(source).toHaveText('1:01');
  await expect(list).toContainText('Seed swap venue (last topic)');
  await expect(notes).toBeFocused();
  await expect(notes).toHaveAttribute('aria-selected', 'true');
  const tab =
    browserName === 'webkit' && process.platform === 'darwin'
      ? 'Alt+Tab'
      : 'Tab';
  for (
    let i = 0;
    i < 20 &&
    !(await source.evaluate((node) => node === document.activeElement));
    i++
  )
    await page.keyboard.press(tab);
  await expect(source).toBeFocused();
  await page.keyboard.press('Enter');
  const target = page.locator('#transcript-line-g1');
  await expect(target).toBeFocused();
  await expect(target).toHaveClass(/is-cited/);
  const next = {
    ...lines[1],
    id: 'g3',
    atMs: 151_000,
    text: 'The benches arrive tomorrow.',
  };
  await page.evaluate((value) => window.liveTest.publish(value), {
    liveList,
    transcript: [...lines, next],
    elapsedMs: 152_000,
  });
  await expect(page.locator('#transcript-line-g3')).toContainText(next.text);
  await expect(target).toBeFocused();
  await expect(target).toHaveClass(/is-cited/);
  await expect(list.getByRole('status')).toBeEmpty();
  await checkRequests();
});

test('notebook topic source uses supplied order and drops removed targets', async ({
  page,
}) => {
  await openNotebook(page);
  const checkRequests = await watchTopicRequests(page);
  const list = section(page);
  const buttons = list.getByRole('button');
  const update = async (sources: Segment[]) =>
    page.evaluate((value) => window.liveTest.publish(value), {
      liveList: topicSnapshot(sources),
      transcript: [...sources].sort((a, b) => a.atMs - b.atMs),
      elapsedMs: 150_000,
    });
  const backup = { ...lines[1], text: 'The north greenhouse has room.' };
  const earlier = {
    ...lines[0],
    id: 'g0',
    atMs: 30_000,
    text: 'Where should we hold the seed swap?',
  };
  await update([lines[0], backup, earlier]);
  await expect(buttons).toHaveCount(1);
  await expect(buttons).toHaveAccessibleName(
    'Show source for Seed swap venue at 1:01',
  );
  await update([backup, earlier]);
  await expect(buttons).toHaveAccessibleName(
    'Show source for Seed swap venue at 1:15',
  );
  await buttons.press('Enter');
  await expect(page.locator('#transcript-line-g2')).toBeFocused();
  await expect(page.locator('#transcript-line-g2')).toHaveClass(/is-cited/);
  await update([]);
  await expect(buttons).toHaveCount(0);
  await expect(list).toContainText('Seed swap venue (last topic)');
  await expect(page.locator('#transcript-line-g2')).toHaveCount(0);
  await checkRequests();
});

for (const kind of ['topic', 'action'] as const) {
  test(`Notes citation returns to the original ${kind} control after a refresh without opening Ask`, async ({
    page,
  }) => {
    await openNotebook(page);
    const checkRequests = await watchTopicRequests(page);
    const liveList =
      kind === 'topic' ? topicSnapshot([lines[0]]) : midMeeting(150_000);
    await page.evaluate((value) => window.liveTest.publish(value), {
      liveList,
      transcript: lines,
      elapsedMs: 150_000,
    });
    const source = section(page).getByRole('button', {
      name:
        kind === 'topic'
          ? 'Show source for Seed swap venue at 1:01'
          : 'Show the line at 1:15 in the transcript',
    });
    const notes = page.locator('#notes-tab');
    await expect(notes).toHaveAttribute('aria-selected', 'true');
    const calls = () =>
      page.evaluate(() => window.qaTest.calls.map((c) => c.command));
    const before = await calls();
    await source.press('Enter');
    const line = page.locator(
      kind === 'topic' ? '#transcript-line-g1' : '#transcript-line-g2',
    );
    await expect(line).toBeFocused();
    await expect(line).toHaveClass(/is-cited/);
    const back = page.getByRole('button', { name: 'Back to Notes' });
    await expect(page.getByRole('button', { name: 'Back to Ask' })).toHaveCount(
      0,
    );
    await page.evaluate((value) => window.liveTest.publish(value), {
      liveList: { ...liveList, updatedAtMs: 160_000 },
      elapsedMs: 165_000,
    });
    await expect(section(page)).toContainText('Updated 2:40');
    await expect(line).toBeFocused();
    await back.press('Enter');
    await expect(notes).toHaveAttribute('aria-selected', 'true');
    await expect(source).toBeFocused();
    await page.locator('#transcript-tab').press('Enter');
    await expect(line).not.toHaveClass(/is-cited/);
    await expect(back).toHaveCount(0);
    expect(await calls()).toEqual(before);
    await checkRequests();
  });
}

test('Notes citation falls back to Notes when the source disappears or changes', async ({
  page,
}) => {
  await openNotebook(page);
  const checkRequests = await watchTopicRequests(page);
  const notes = page.locator('#notes-tab');
  const update = (sources: Segment[]) =>
    page.evaluate((value) => window.liveTest.publish(value), {
      liveList: topicSnapshot(sources),
      transcript: sources,
      elapsedMs: 150_000,
    });
  const before = await page.evaluate(() => window.qaTest.calls.length);
  for (const survivors of [[lines[1]], []]) {
    await update(lines);
    await section(page)
      .getByRole('button', { name: /Seed swap venue at 1:01/ })
      .press('Enter');
    await expect(page.locator('#transcript-line-g1')).toBeFocused();
    await update(survivors);
    await expect(page.locator('#transcript-line-g1')).toHaveCount(0);
    await page.getByRole('button', { name: 'Back to Notes' }).press('Enter');
    await expect(notes).toBeFocused();
    await expect(notes).toHaveAttribute('aria-selected', 'true');
  }
  expect(await page.evaluate(() => window.qaTest.calls.length)).toBe(before);
  await checkRequests();
});

test('a live list citation respects the active tab and the separate Ask action', async ({
  page,
}) => {
  await openNotebook(page);
  await page.evaluate((value) => window.liveTest.publish(value), {
    liveList: topicSnapshot(lines),
    transcript: lines,
    elapsedMs: 150_000,
  });
  const source = section(page).getByRole('button', {
    name: /Seed swap venue at 1:01/,
  });
  const target = page.locator('#transcript-line-g1');
  await page.locator('#transcript-tab').press('Enter');
  await source.press('Enter');
  await expect(target).toBeFocused();
  await expect(
    page.getByRole('button', { name: /^Back to (Ask|Notes)$/ }),
  ).toHaveCount(0);
  await page
    .getByRole('button', { name: 'Ask about transcript' })
    .press('Enter');
  await expect(page.locator('#ask-question')).toBeFocused();
  await source.press('Enter');
  await expect(target).toBeFocused();
  await page.getByRole('button', { name: 'Back to Ask' }).press('Enter');
  await expect(page.locator('#ask-question')).toBeFocused();
});

test('a Notes citation cannot carry over to a new session with the same line ID', async ({
  page,
}) => {
  await openNotebook(page);
  const show = () =>
    page.evaluate((value) => window.liveTest.publish(value), {
      liveList: topicSnapshot(lines),
      transcript: lines,
      elapsedMs: 150_000,
    });
  await show();
  const session = await page.evaluate(() => window.liveTest.session().session);
  await section(page)
    .getByRole('button', { name: /Seed swap venue at 1:01/ })
    .press('Enter');
  const line = page.locator('#transcript-line-g1');
  await expect(line).toBeFocused();
  await page.evaluate(() =>
    window.liveTest.publish({ status: 'ended', endPrompt: undefined }),
  );
  await page.evaluate(() => window.liveTest.start());
  await show();
  expect(await page.evaluate(() => window.liveTest.session().session)).not.toBe(
    session,
  );
  await expect(section(page)).toContainText('Seed swap venue');
  await expect(
    page.getByRole('button', { name: /^Back to (Ask|Notes)$/ }),
  ).toHaveCount(0);
  await expect(page.locator('.transcript-line.is-cited')).toHaveCount(0);
  await expect(line).not.toBeFocused();
});

test('a focused line gives up focus when a new session starts with the same line ID at once', async ({
  page,
}) => {
  await openNotebook(page);
  const value = {
    liveList: topicSnapshot(lines),
    transcript: lines,
    elapsedMs: 150_000,
  };
  await page.evaluate((value) => window.liveTest.publish(value), value);
  await section(page)
    .getByRole('button', { name: /Seed swap venue at 1:01/ })
    .press('Enter');
  const line = page.locator('#transcript-line-g1');
  await expect(line).toBeFocused();
  // All in one go, so the page never shows the time between the sessions.
  await page.evaluate(async (value) => {
    window.liveTest.publish({ status: 'ended', endPrompt: undefined });
    await window.liveTest.start();
    window.liveTest.publish(value);
  }, value);
  await expect(line).toBeVisible();
  await expect(page.locator('.transcript-line.is-cited')).toHaveCount(0);
  await expect(line).not.toBeFocused();
});

// Locator.press would focus its target even if keyboard traversal missed it.
async function tabTo(page: Page, target: Locator, key: string) {
  await expect(target).toBeVisible();
  for (let i = 0; i < 70; i++) {
    if (await target.evaluate((el) => document.activeElement === el)) return;
    await page.keyboard.press(key);
  }
  await expect(target).toBeFocused();
}

async function reachAnswerCitation(
  page: Page,
  question: Locator,
  tab: string,
  time: string,
) {
  await tabTo(page, question, tab);
  await page.keyboard.type('What did we choose?');
  const send = page.getByRole('button', { name: 'Send', exact: true });
  await expect(send).toBeEnabled();
  await tabTo(page, send, tab);
  await page.keyboard.press('Enter');
  await tabTo(
    page,
    page.getByRole('button', { name: `Transcript ${time}`, exact: true }),
    tab,
  );
}

async function expectReturnVisible(button: Locator) {
  await expect(button).toBeFocused();
  const result = await button.evaluate(async (el) => {
    await new Promise<void>((resolve) =>
      requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
    );
    const panel = el.closest('.transcript-scroll')!;
    const bounds = panel.getBoundingClientRect();
    const toolbar = panel.querySelector('.live-find')!.getBoundingClientRect();
    const rect = el.getBoundingClientRect();
    const style = getComputedStyle(el);
    const width = parseFloat(style.outlineWidth);
    const extent = width + parseFloat(style.outlineOffset);
    // Hit testing ignores outlines. Intersect each clipping axis separately
    // using the client area, excluding borders and classic scrollbars.
    let left = 0;
    let right = innerWidth;
    let top = Math.max(0, toolbar.bottom);
    let bottom = innerHeight;
    for (let parent = el.parentElement; parent; parent = parent.parentElement) {
      const { overflowX, overflowY } = getComputedStyle(parent);
      const box = parent.getBoundingClientRect();
      if (overflowX !== 'visible') {
        const x = box.left + parent.clientLeft;
        left = Math.max(left, x);
        right = Math.min(right, x + parent.clientWidth);
      }
      if (overflowY !== 'visible') {
        const y = box.top + parent.clientTop;
        top = Math.max(top, y);
        bottom = Math.min(bottom, y + parent.clientHeight);
      }
    }
    const root = document.documentElement;
    const hit = document.elementFromPoint(
      rect.left + rect.width / 2,
      rect.top + rect.height / 2,
    );
    return {
      outlined:
        el.matches(':focus-visible') &&
        style.outlineStyle !== 'none' &&
        width > 0 &&
        extent >= width,
      clippedBy: {
        left: Math.max(0, left - (rect.left - extent)),
        right: Math.max(0, rect.right + extent - right),
        top: Math.max(0, top - (rect.top - extent)),
        bottom: Math.max(0, rect.bottom + extent - bottom),
      },
      noHorizontalScroll:
        panel.scrollWidth <= panel.clientWidth &&
        root.scrollWidth <= root.clientWidth,
      focused: document.activeElement === el,
      topVisible: rect.top >= Math.max(0, bounds.top, toolbar.bottom),
      bottomVisible: rect.bottom <= Math.min(innerHeight, bounds.bottom),
      sidesVisible:
        rect.left >= Math.max(0, bounds.left) &&
        rect.right <= Math.min(innerWidth, bounds.right),
      centerReachable: el.contains(hit),
    };
  });
  expect(result).toEqual({
    outlined: true,
    clippedBy: { left: 0, right: 0, top: 0, bottom: 0 },
    noHorizontalScroll: true,
    focused: true,
    topVisible: true,
    bottomVisible: true,
    sidesVisible: true,
    centerReachable: true,
  });
}

for (const [width, height] of [
  [320, 660],
  [390, 660],
  [390, 844],
  [800, 660],
]) {
  for (const path of ['refresh', 'replacement', 'Ask']) {
    test(`keyboard citation return stays visible after ${path} at ${width}×${height}`, async ({
      page,
      browserName,
    }) => {
      await page.setViewportSize({ width, height });
      const tab =
        browserName === 'webkit' && process.platform === 'darwin'
          ? 'Alt+Tab'
          : 'Tab';
      const notes = page.locator('#notes-tab');
      const question = page.getByRole('textbox', { name: 'Your question' });
      const source = section(page).getByRole('button', {
        name: /Seed swap venue at 1:01/,
      });
      const ask = path === 'Ask';
      let checkRequests: (() => Promise<void>) | undefined;
      if (ask) {
        await serveFixture(page);
        await page.goto('/');
        await page.evaluate(() =>
          window.liveTest.publish({
            live: true,
            status: 'running',
            transcript: [
              {
                id: 'qa-0',
                atMs: 0,
                speaker: 'Speaker',
                text: 'Fictional greenhouse discussion 0.',
              },
              {
                id: 'qa-1',
                atMs: 1000,
                speaker: 'Speaker',
                text: 'We chose a Saturday greenhouse check.',
              },
            ],
          }),
        );
        await tabTo(page, notes, tab);
        await page.keyboard.press('End');
        await reachAnswerCitation(page, question, tab, '0:01');
      } else {
        await openNotebook(page);
        checkRequests = await watchTopicRequests(page);
        await page.evaluate((value) => window.liveTest.publish(value), {
          liveList: topicSnapshot([lines[0]]),
          transcript: lines,
          elapsedMs: 150_000,
        });
        await tabTo(page, source, tab);
      }
      const calls = () =>
        page.evaluate(() => window.qaTest.calls.map((c) => c.command));
      const before = await calls();
      if (ask)
        expect(
          before.filter((command) => command === 'ask_question'),
        ).toHaveLength(1);
      await page.keyboard.press('Enter');
      await expect(
        page.locator(ask ? '#transcript-line-qa-1' : '#transcript-line-g1'),
      ).toBeFocused();
      if (!ask) {
        await page.evaluate((value) => window.liveTest.publish(value), {
          liveList: {
            ...topicSnapshot([lines[path === 'replacement' ? 1 : 0]]),
            updatedAtMs: 160_000,
          },
          transcript: lines,
          elapsedMs: 160_000,
        });
        await expect(section(page)).toContainText('Updated 2:40');
        if (path === 'replacement') await expect(source).toHaveCount(0);
      }
      const back = page.getByRole('button', {
        name: ask ? 'Back to Ask' : 'Back to Notes',
      });
      await tabTo(page, back, 'Shift+' + tab);
      await expectReturnVisible(back);
      await page.keyboard.press('Shift+' + tab);
      await expect(back).not.toBeFocused();
      await page.keyboard.press(tab);
      await expectReturnVisible(back);
      await page.keyboard.press('Enter');
      await expect(
        ask ? question : path === 'replacement' ? notes : source,
      ).toBeFocused();
      if (ask) {
        // Remounting Ask reads its history and prepares a fresh scope.
        const actions = (commands: string[]) =>
          commands.filter(
            (command) =>
              command === 'ask_question' || command === 'open_meeting_panel',
          );
        expect(actions(await calls())).toEqual(actions(before));
      } else {
        expect(await calls()).toEqual(before);
      }
      await checkRequests?.();
    });
  }
}

test('silent topic updates preserve keyboard position before activation', async ({
  page,
  browserName,
}) => {
  await page.setViewportSize({ width: 390, height: 640 });
  await openNotebook(page);
  const tab =
    browserName === 'webkit' && process.platform === 'darwin'
      ? 'Alt+Tab'
      : 'Tab';
  const transcript = Array.from({ length: 7 }, (_, i) => ({
    id: 's' + (i + 1),
    atMs: i * 60_000 + 15_000,
    speaker: 'You',
    text:
      'Fictional: the seed exchange will use the greenhouse, round ' + (i + 1),
  }));
  const topic = (id: string, current: boolean, ...ids: number[]) =>
    item({
      id,
      current,
      section: 'topic',
      sourceRemoved: false,
      text: id === 'L1' ? 'Seed swap venue' : 'Greenhouse location',
      addedAtMs: id === 'L1' ? 60_000 : 120_000,
      changedAtMs: ids[0] * 60_000,
      citations: ids.map((n) => transcript[n - 1]),
    });
  const publish = async (minute: number, ...items: ListItem[]) => {
    const elapsedMs = minute * 60_000;
    const liveList: LiveList = {
      phase: 'updated',
      updatedAtMs: elapsedMs,
      sections: ['topic'],
      items,
    };
    await page.evaluate((value) => window.liveTest.publish(value), {
      elapsedMs,
      liveList,
      transcript: transcript.slice(0, minute),
    });
    await expect(section(page)).toContainText('Updated ' + minute + ':00');
  };
  const venue = section(page).getByRole('button', { name: /Seed swap venue/ });
  const duplicate = section(page).getByRole('button', {
    name: /Greenhouse location/,
  });
  const reach = async (button: Locator) => {
    await page.locator('#notes-tab').focus();
    await tabTo(page, button, tab);
    await expect(button).toBeFocused();
  };
  const check = async (step: string, target: Locator) => {
    await expect(target, step).toBeFocused();
    await expect(target, step).toBeInViewport({ ratio: 0.95 });
    expect
      .soft(await target.evaluate((el) => el.matches(':focus-visible')), step)
      .toBe(true);
  };
  await publish(1, topic('L1', true, 1));
  await reach(venue);
  await publish(2, topic('L1', false, 1), topic('L2', true, 2));
  await check('unrelated add', venue);
  await page.keyboard.press(tab);
  await expect(duplicate).toBeFocused();
  await publish(3, topic('L1', true, 3, 1), topic('L2', false, 2));
  await check('moved away from L1', duplicate);
  await reach(venue);
  // Releasing Space must not activate a replacement source.
  await page.keyboard.down('Space');
  await publish(4, topic('L1', true, 4, 3, 1), topic('L2', false, 2));
  await expect(venue).toHaveText('3:15');
  await check('new source before cap', venue);
  await page.keyboard.up('Space');
  await expect(page.locator('#notes-tab')).toHaveAttribute(
    'aria-selected',
    'true',
  );
  // Scrolling away from the focused source must not pull the reader back.
  await page.locator('#notes-tab').evaluate((el) => el.scrollIntoView());
  await expect(venue).not.toBeInViewport();
  await publish(5, topic('L1', true, 5, 4, 3, 1), topic('L2', false, 2));
  await expect(venue).toBeFocused();
  await expect(venue).not.toBeInViewport();
  await reach(venue);
  await publish(6, topic('L1', true, 6, 5, 4, 3), topic('L2', false, 2));
  await expect(venue).toHaveText('5:15');
  await check('fifth source', venue);
  await reach(duplicate);
  await duplicate.evaluate((button) =>
    button.scrollIntoView({ block: 'start' }),
  );
  await expect(duplicate).toBeInViewport({ ratio: 0.95 });
  await publish(7, { ...topic('L1', true, 2, 6, 5, 4), changedAtMs: 420_000 });
  await expect(duplicate).toHaveCount(0);
  await expect(venue).toHaveText('1:15');
  await check(
    'merged duplicate',
    section(page).getByRole('heading', { name: 'Live list' }),
  );
  await page.keyboard.press(tab);
  await expect(venue).toBeFocused();
  await expect(page.locator('#notes-tab')).toHaveAttribute(
    'aria-selected',
    'true',
  );
});

for (const width of [390, 1440]) {
  for (const origin of ['an Ask answer', 'a live topic']) {
    test(`echo correction after a jump from ${origin} preserves Back to Ask at ${width}px`, async ({
      page,
      browserName,
    }) => {
      await page.setViewportSize({ width, height: 844 });
      const tab =
        browserName === 'webkit' && process.platform === 'darwin'
          ? 'Alt+Tab'
          : 'Tab';
      const line = {
        id: 'qa-1',
        atMs: 50_000,
        speaker: 'You',
        text: 'We chose a Saturday greenhouse check.',
      };
      const sources = {
        microphone: true,
        application: 'Fictional Call',
        applicationAttached: true,
      };
      const topic = origin === 'a live topic';
      await serveFixture(page);
      await page.goto('/');
      await page.evaluate((value) => window.liveTest.publish(value), {
        live: true,
        status: 'running' as const,
        elapsedMs: 64_000,
        transcript: [line],
        sources,
        ...(topic && {
          liveList: { ...topicSnapshot([line]), updatedAtMs: 62_000 },
        }),
      });
      await tabTo(page, page.locator('#notes-tab'), tab);
      await page.keyboard.press('End');
      const question = page.getByRole('textbox', { name: 'Your question' });
      await expect(question).toBeVisible();
      if (topic) {
        await tabTo(
          page,
          section(page).getByRole('button', {
            name: /Seed swap venue at 0:50/,
          }),
          tab,
        );
      } else {
        await reachAnswerCitation(page, question, tab, '0:50');
      }
      await page.keyboard.press('Enter');
      const cited = page.locator('#transcript-line-qa-1');
      await expect(cited).toBeFocused();

      // The application final replaces the microphone duplicate in one snapshot.
      // Identical words under a new ID must not inherit the citation.
      await page.evaluate((value) => window.liveTest.publish(value), {
        elapsedMs: 65_000,
        transcript: [{ ...line, id: 'call', atMs: 50_120, speaker: 'Them' }],
        sources: {
          ...sources,
          echoDropped: 1,
          echoes: [{ ...line, kept: false }],
        },
        ...(topic && {
          liveList: { ...topicSnapshot([]), updatedAtMs: 62_000 },
        }),
      });
      await expect(cited).toHaveCount(0);
      const panel = page.locator('#transcript-panel');
      await expect(panel).toBeFocused();
      await expect(panel).toHaveCSS('outline-style', 'solid');
      await expect(panel.locator('#transcript-line-call')).toContainText(
        line.text,
      );
      await expect(panel.locator('.is-cited')).toHaveCount(0);
      const back = page.getByRole('button', { name: 'Back to Ask' });
      await tabTo(page, back, tab);
      await expectReturnVisible(back);
      await page.keyboard.press('Enter');
      await expect(question).toBeFocused();
      expect(
        await page.evaluate(
          () =>
            window.qaTest.calls.filter((c) => c.command === 'ask_question')
              .length,
        ),
      ).toBe(topic ? 0 : 1);
    });
  }
}
