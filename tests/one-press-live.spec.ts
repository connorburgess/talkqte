import { expect, test, type Locator, type Page } from '@playwright/test';
import {
  doubleClickInPlace,
  heldArrowIsLeftAlone,
  holdKey,
} from './fixtures/held-keys';
import type {} from './fixtures/native-meeting-history';
import type {} from './fixtures/native-speaker-names';
import { cue, liveCue, standIn, startLive } from './fixtures/stand-in';

// Fictional checks that one press does one thing on the screens of a call: a
// held key, a second Enter or a double click never presses what took the
// button's place, and the keyboard stays with the person.

const button = (page: Page, name: string | RegExp) =>
  page.getByRole('button', { name, exact: typeof name === 'string' }).first();
const count = (page: Page, command: string) =>
  page.evaluate(
    (name) =>
      window.microphoneTest.calls.filter((call) => call === name).length,
    command,
  );
/** Two presses of Enter, as fast as a double click. */
async function pressTwice(page: Page) {
  await page.keyboard.press('Enter');
  await page.waitForTimeout(150);
  await page.keyboard.press('Enter');
}
/** Every command answers late, so a button is disabled for a while. */
const slowly = (page: Page) =>
  page.evaluate(() => {
    const native = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (...args: unknown[]) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const { invoke } = native;
    native.invoke = async (...args) => {
      await new Promise((done) => setTimeout(done, 300));
      return invoke(...args);
    };
  });
/** Long enough for the work of a press to be over. */
const settled = (page: Page) => page.waitForTimeout(700);

async function live(page: Page, query = '/?live&processor=1') {
  await standIn(page, query);
  await button(page, 'Start live session').click();
  await expect(button(page, 'Stop live session')).toBeEnabled();
  await settled(page);
}
async function dock(page: Page, more: object = {}) {
  await page.setViewportSize({ width: 320, height: 392 });
  await standIn(page, '/?window=cue&live');
  await startLive(page);
  await page.evaluate(
    (more) =>
      window.liveTest.publish({
        transcript: [
          { id: 'a', atMs: 1, speaker: 'You', text: 'Fictional rota.' },
        ],
        preparedNotes: {
          sessionMode: 'meeting',
          focus: ['Rota'],
          notes: 'Fictional.',
          priorNotes: [],
        },
        ...more,
      } as never),
    more,
  );
}
async function transcript(page: Page, more: object = {}) {
  await standIn(page, '/?live&processor=1');
  await startLive(page);
  await page.evaluate(
    (more) =>
      window.liveTest.publish({
        elapsedMs: 9_000,
        sources: {
          microphone: true,
          application: 'Fictional Call',
          applicationAttached: true,
        },
        transcript: [
          {
            id: 'a',
            atMs: 1_000,
            speaker: 'Speaker 1',
            speakerId: 0,
            text: 'My name is River.',
          },
          {
            id: 'c',
            atMs: 4_000,
            speaker: 'Speaker 2',
            speakerId: 1,
            text: 'The fictional rota is short.',
          },
        ],
        ...more,
      } as never),
    more,
  );
  await page.getByRole('tab', { name: /Transcript/ }).click();
}
const echoes = {
  sources: {
    microphone: true,
    application: 'Fictional Call',
    applicationAttached: true,
    echoes: [
      { id: 'e1', atMs: 2_000, speaker: 'You', text: 'My name is' },
      { id: 'e2', atMs: 3_000, speaker: 'You', text: 'River' },
    ],
    echoDropped: 2,
  },
};
async function unsavedMeeting(page: Page, waiting = 0) {
  await page.addInitScript(() => {
    (window as unknown as { standInRecovery: unknown }).standInRecovery = {
      title: 'Fictional garden',
      startedAtMs: 1_764_000_000_000,
      durationMs: 600_000,
      sources: 'both',
      transcript: [{ atMs: 1_000, text: 'Fictional seeds.', label: 'you' }],
      notes: '',
      cues: [],
    };
  });
  await standIn(page, `/?live&waiting-recoveries=${waiting}`);
  await expect(button(page, 'Keep in Meetings')).toBeVisible();
}

for (const [how, press] of [
  ['held', holdKey],
  ['pressed twice', pressTwice],
] as const) {
  test(`Enter ${how} on End and save does not start another session`, async ({
    page,
  }) => {
    await live(page);
    await button(page, 'Stop live session').click();
    const end = button(page, /^End (and save|meeting)$/);
    await end.focus();
    await press(page);
    await settled(page);
    expect(await count(page, 'stop_capture')).toBe(1);
    expect(await count(page, 'start_live_session')).toBe(1);
    // A press of its own there still starts one.
    await expect(button(page, 'Start live session')).toBeFocused();
    await page.keyboard.press('Enter');
    await expect.poll(() => count(page, 'start_live_session')).toBe(2);
  });

  test(`Enter ${how} on Cancel start does not start again`, async ({
    page,
  }) => {
    await standIn(page, '/?live');
    await page.evaluate(() => window.captureTest.holdStart());
    await button(page, 'Start live session').focus();
    await page.keyboard.press('Enter');
    await expect(button(page, 'Cancel start')).toBeFocused();
    await settled(page);
    await page.evaluate(() => {
      const { calls } = window.microphoneTest;
      const timer = setInterval(() => {
        if (!calls.includes('stop_capture')) return;
        clearInterval(timer);
        window.captureTest.releaseStart();
      }, 10);
    });
    await press(page);
    await settled(page);
    expect(await count(page, 'stop_capture')).toBe(1);
    expect(await count(page, 'start_live_session')).toBe(1);
    await expect(button(page, 'Start live session')).toBeFocused();
  });

  test(`Enter ${how} on Dismiss types nothing in the notes`, async ({
    page,
  }) => {
    await standIn(page, '/?live&processor=1');
    await liveCue(page);
    await button(page, 'Dismiss').focus();
    await press(page);
    const notes = page.locator('#meeting-notes');
    await expect(notes).toBeFocused();
    await settled(page);
    await expect(notes).toHaveValue('');
    // Typing there is not held back, and nor is a held Enter.
    await page.keyboard.type('Rota');
    await page.keyboard.down('Enter');
    await page.keyboard.down('Enter');
    await page.keyboard.up('Enter');
    await expect(notes).toHaveValue('Rota\n\n');
  });

  test(`Enter ${how} on Clear types nothing in the focus`, async ({ page }) => {
    await live(page);
    await page.locator('.focus-disclosure > summary').click();
    const focus = page.locator('#meeting-focus');
    await focus.fill('Rota');
    await button(page, 'Clear').focus();
    await press(page);
    await expect(focus).toBeFocused();
    await settled(page);
    await expect(focus).toHaveValue('');
  });

  test(`Enter ${how} on Dismiss in the companion does not pause cues`, async ({
    page,
  }) => {
    await dock(page, {
      cue: cue({ kind: 'Owner', question: 'Who takes it?' }),
    });
    await button(page, 'Dismiss').focus();
    await press(page);
    await settled(page);
    expect(await count(page, 'respond_to_cue')).toBe(1);
    expect(await count(page, 'set_live_cues_paused')).toBe(0);
    await expect(button(page, 'Pause cues')).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(button(page, 'Resume cues')).toBeVisible();
  });
}

test('A held Enter on Start does not cancel the start, and a press of its own does', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await page.evaluate(() => window.captureTest.holdStart());
  await button(page, 'Start live session').focus();
  await holdKey(page);
  expect(await count(page, 'stop_capture')).toBe(0);
  await expect(button(page, 'Cancel start')).toBeFocused();
  await page.keyboard.press('Enter');
  await expect.poll(() => count(page, 'stop_capture')).toBe(1);
});

test('Stopping is never held back by the press before it', async ({ page }) => {
  await standIn(page, '/?live');
  await page.evaluate(() => window.captureTest.holdStart());
  const start = (await button(page, 'Start live session').boundingBox())!;
  const at = [start.x + start.width / 2, start.y + start.height / 2] as const;
  await page.mouse.click(...at);
  await expect(button(page, 'Cancel start')).toBeEnabled();
  // On the same spot, but not counted as part of a double click.
  await page.mouse.click(...at);
  await expect.poll(() => count(page, 'stop_capture')).toBe(1);
});

for (const [kind, between, shown] of [
  ['that waits for no second press', /^Transcript/, 'tab'],
  ['with a wait of its own', 'Start turn', 'button'],
] as const)
  test(`A press elsewhere, on a control ${kind}, makes the next press on the first spot count`, async ({
    page,
  }) => {
    await live(page, '/?live');
    const middle = async (control: Locator) => {
      const box = (await control.boundingBox())!;
      return [box.x + box.width / 2, box.y + box.height / 2] as const;
    };
    const other = page.getByRole(shown, { name: between });
    const first = await middle(button(page, 'Pause cues'));
    const elsewhere = await middle(other);
    await page.mouse.click(...first);
    await expect(button(page, 'Resume cues')).toBeEnabled();
    await page.mouse.click(...elsewhere);
    await page.mouse.click(...first);
    await expect(button(page, 'Pause cues')).toBeEnabled();
    expect(await count(page, 'set_live_cues_paused')).toBe(2);
    if (shown === 'tab')
      await expect(other).toHaveAttribute('aria-selected', 'true');
    else await expect(button(page, 'Restart turn')).toBeVisible();
    // A plain double click there still acts once.
    await settled(page);
    await doubleClickInPlace(page, button(page, 'Pause cues'));
    await settled(page);
    expect(await count(page, 'set_live_cues_paused')).toBe(3);
  });

/** The place on the screen that every mouse event reports: always the same, as
 * in WebKit on Linux, or that of a companion whose window keeps its bottom or
 * its top edge while it grows. */
const screenPlace = (page: Page, place: 'constant' | 'bottom' | 'top') =>
  page.addInitScript((place) => {
    const report = (name: string, get: (this: MouseEvent) => number) =>
      Object.defineProperty(MouseEvent.prototype, name, { get });
    report('screenX', function () {
      return place === 'constant' ? 0 : this.clientX + 900;
    });
    report('screenY', function () {
      if (place === 'constant') return 0;
      return this.clientY + (place === 'bottom' ? 1000 - innerHeight : 100);
    });
  }, place);

test('Where the screen gives no place, a press elsewhere acts and a double click acts once', async ({
  page,
}) => {
  await screenPlace(page, 'constant');
  await live(page, '/?live');
  await button(page, 'Pause cues').click();
  await button(page, 'Start turn').click();
  await expect(button(page, 'Restart turn')).toBeVisible();
  await settled(page);
  expect(await count(page, 'set_live_cues_paused')).toBe(1);
  await doubleClickInPlace(page, button(page, 'Resume cues'));
  await settled(page);
  expect(await count(page, 'set_live_cues_paused')).toBe(2);
});

for (const edge of ['bottom', 'top'] as const)
  test(`A double click acts once while the companion grows from its ${edge} edge`, async ({
    page,
  }) => {
    await screenPlace(page, edge);
    await dock(page);
    await page.setViewportSize({ width: 320, height: 76 });
    const notes = button(page, 'Prepared notes');
    const box = (await notes.boundingBox())!;
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    const press = async (y: number, clickCount: number) => {
      await page.mouse.move(x, y);
      await page.mouse.down({ clickCount });
      await page.mouse.up({ clickCount });
    };
    await press(y, 1);
    await expect.poll(() => count(page, 'set_companion_notes_peek')).toBe(1);
    // The window grows, and the pointer stays where it is on the screen.
    await page.setViewportSize({ width: 320, height: 232 });
    const under = edge === 'bottom' ? y + 232 - 76 : y;
    await page.evaluate(() => {
      const seen = { through: 0 };
      document.addEventListener('click', () => seen.through++);
      (window as unknown as { seen: typeof seen }).seen = seen;
    });
    const through = () =>
      page.evaluate(
        () => (window as unknown as { seen: { through: number } }).seen.through,
      );
    await press(under, 2);
    expect(await through()).toBe(0);
    // Elsewhere in the grown window a press on a control goes through at once.
    // The ground between controls is a handle: a press there is a drag. So
    // the control has to be drawn at that point first.
    const elsewhere = under > 116 ? 40 : 190;
    await expect
      .poll(() =>
        page.evaluate(
          ([x, y]) =>
            !!document.elementFromPoint(x, y)?.closest('button, summary'),
          [x, elsewhere],
        ),
      )
      .toBe(true);
    await press(elsewhere, 1);
    expect(await through()).toBe(1);
  });

test('Stop asks its question right after Pause, and a double click on Stop does not answer it', async ({
  page,
}) => {
  await live(page);
  await button(page, 'Pause cues').click();
  await button(page, 'Stop live session').click();
  await expect(button(page, 'Keep the meeting going')).toBeFocused();
  await button(page, 'Keep the meeting going').click();
  await settled(page);
  await doubleClickInPlace(page, button(page, 'Stop live session'));
  await settled(page);
  expect(await count(page, 'stop_capture')).toBe(0);
});

for (const answer of ['Keep in Meetings', 'Discard for good'])
  test(`A double click on ${answer} answers one unsaved meeting`, async ({
    page,
  }) => {
    await unsavedMeeting(page, 2);
    if (answer === 'Discard for good') {
      await button(page, 'Discard').click();
      await settled(page);
    }
    await doubleClickInPlace(page, button(page, answer));
    await settled(page);
    expect(await count(page, 'answer_recovery')).toBe(1);
    await expect(button(page, 'Keep in Meetings')).toBeVisible();
  });

test('The keyboard goes to the page heading after the last unsaved meeting', async ({
  page,
}) => {
  await unsavedMeeting(page);
  await slowly(page);
  await button(page, 'Keep in Meetings').focus();
  await page.keyboard.press('Enter');
  await expect(button(page, 'Keep in Meetings')).toHaveCount(0);
  await expect(page.getByRole('heading', { level: 1 })).toBeFocused();
});

test('The keyboard goes to the page heading after Not this one', async ({
  page,
}) => {
  await standIn(page, '/?live&processor=1');
  await page.evaluate(() => window.historyTest.setAfterSessionKeep('ask'));
  await startLive(page);
  await page.evaluate(async () => {
    await window.liveTest.say('Fictional: the rota needs two names.');
    await window.liveTest.publish({ status: 'ended' } as never);
  });
  await button(page, 'Not this one').focus();
  await page.keyboard.press('Enter');
  await expect(button(page, 'Not this one')).toHaveCount(0);
  await expect(page.getByRole('heading', { level: 1 })).toBeFocused();
});

for (const [how, press] of [
  ['held Enter', holdKey],
  ['double Enter', pressTwice],
  ['double click', undefined],
] as const)
  test(`A ${how} on Keep meeting in the companion does not open it`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 320, height: 232 });
    await standIn(page, '/?window=cue');
    await page.evaluate(async () => {
      window.historyTest.setAfterSessionKeep('ask');
      const session = { cue: null, sources: { microphone: true } };
      await window.liveTest.publish({
        ...session,
        live: true,
        status: 'running',
      } as never);
      await window.liveTest.publish({
        ...session,
        status: 'ended',
        elapsedMs: 900_000,
        transcript: [
          { id: 'a', atMs: 1, speaker: 'You', text: 'Fictional rota.' },
        ],
      } as never);
    });
    const keep = button(page, 'Keep meeting');
    await expect(keep).toBeEnabled();
    if (press) {
      await keep.focus();
      await press(page);
    } else await doubleClickInPlace(page, keep);
    const kept = page.getByRole('region', { name: 'Meeting saved' });
    await expect(kept).toBeVisible();
    await settled(page);
    await expect(kept).toBeVisible();
    expect(await count(page, 'respond_to_end_prompt')).toBe(1);
    if (press) await expect(button(page, 'Open')).toBeFocused();
  });

for (const [name, open, command] of [
  ['the notebook', live, 'set_live_cues_paused'],
  ['the companion', dock, 'set_live_cues_paused'],
] as const)
  test(`One press of Pause cues in ${name} pauses once and keeps the keyboard`, async ({
    page,
  }) => {
    await open(page, ...((name === 'the notebook' ? ['/?live'] : []) as []));
    await button(page, 'Pause cues').focus();
    await holdKey(page);
    await settled(page);
    expect(await count(page, command)).toBe(1);
    await expect(button(page, 'Resume cues')).toBeFocused();
    await doubleClickInPlace(page, button(page, 'Resume cues'));
    await settled(page);
    expect(await count(page, command)).toBe(2);
    await slowly(page);
    await button(page, 'Pause cues').focus();
    await page.keyboard.press('Enter');
    await expect(button(page, 'Resume cues')).toBeFocused();
  });

for (const [name, command] of [
  ['Prepared notes', 'set_companion_notes_peek'],
  [/^Live transcript/, 'set_companion_transcript_peek'],
  ['Transcript and Ask', 'open_meeting_panel'],
] as const)
  test(`One press of ${name} in the companion does one thing`, async ({
    page,
  }) => {
    await dock(page);
    await button(page, name).focus();
    await holdKey(page);
    expect(await count(page, command)).toBe(1);
    await settled(page);
    await slowly(page);
    await button(page, name).focus();
    await page.keyboard.press('Enter');
    await expect.poll(() => count(page, command)).toBe(2);
    await settled(page);
    await expect(button(page, name)).toBeFocused();
  });

test('The keyboard stays in the companion after Keep recording', async ({
  page,
}) => {
  await dock(page, { callEndPrompt: { id: 3, reason: 'callEnded' } });
  await button(page, 'Keep recording').focus();
  await pressTwice(page);
  await expect(button(page, 'Keep recording')).toHaveCount(0);
  await settled(page);
  await expect(button(page, 'Pause cues')).toBeFocused();
  expect(await count(page, 'set_live_cues_paused')).toBe(0);
});

test('The keyboard follows a slow start and a slow resume', async ({
  page,
}) => {
  await standIn(page, '/?live&processor=1');
  await slowly(page);
  await button(page, 'Start live session').focus();
  await page.keyboard.press('Enter');
  const stop = button(page, 'Stop live session');
  await expect(stop).toBeEnabled();
  await expect(stop).toBeFocused();
  await page.evaluate(() =>
    window.liveTest.say('Fictional: the rota needs two names.'),
  );
  await page.keyboard.press('Enter');
  await expect(button(page, 'Keep the meeting going')).toBeFocused();
  await button(page, /^End (and save|meeting)$/).focus();
  await page.keyboard.press('Enter');
  await expect(button(page, 'Start live session')).toBeFocused();
  const resume = button(page, 'Resume this meeting');
  await expect(resume).toBeEnabled();
  await resume.focus();
  await page.keyboard.press('Enter');
  await expect(stop).toBeEnabled();
  await expect(stop).toBeFocused();
});

test('A double click on Remove removes one likely echo', async ({ page }) => {
  await transcript(page, echoes);
  await button(page, /likely echo/).click();
  await settled(page);
  // As the app does, take the answered line away, so the next one moves up.
  await page.evaluate((sources) => {
    const { calls } = window.microphoneTest;
    const timer = setInterval(() => {
      if (!calls.includes('resolve_echo_line')) return;
      clearInterval(timer);
      void window.liveTest.publish({
        sources: { ...sources, echoes: sources.echoes.slice(1) },
      } as never);
    }, 10);
  }, echoes.sources);
  await doubleClickInPlace(page, button(page, 'Remove'));
  await settled(page);
  expect(await count(page, 'resolve_echo_line')).toBe(1);
});

test('A held Enter on Remove removes one likely echo and stays on its line', async ({
  page,
}) => {
  await transcript(page, echoes);
  await button(page, /likely echo/).click();
  await button(page, 'Remove').focus();
  await holdKey(page);
  expect(await count(page, 'resolve_echo_line')).toBe(1);
  await expect(page.locator('#transcript-line-e1')).toBeFocused();
});

test('A held Enter starts dictating once', async ({ page }) => {
  await standIn(page, '/?live&processor=1');
  await button(page, 'Dictate note').focus();
  await holdKey(page);
  expect(await count(page, 'start_note_dictation')).toBe(1);
  expect(await count(page, 'stop_note_dictation')).toBe(0);
  await expect(button(page, 'Stop dictating')).toBeFocused();
});

test('A double click on Start live session leaves the session starting', async ({
  page,
}) => {
  await standIn(page, '/?live');
  await page.evaluate(() => window.captureTest.holdStart());
  const start = (await button(page, 'Start live session').boundingBox())!;
  const at = [start.x + start.width / 2, start.y + start.height / 2] as const;
  await doubleClickInPlace(page, button(page, 'Start live session'));
  const cancel = button(page, 'Cancel start');
  await expect(cancel).toBeEnabled();
  // Cancel start really is under the pointer.
  expect(
    await page.evaluate(
      ([x, y]) =>
        document.elementFromPoint(x, y)?.closest('button')?.textContent,
      at,
    ),
  ).toBe('Cancel start');
  await settled(page);
  expect(await count(page, 'stop_capture')).toBe(0);
  await page.mouse.click(...at);
  await expect.poll(() => count(page, 'stop_capture')).toBe(1);
});

test('A double click on Resume this meeting leaves the session starting', async ({
  page,
}) => {
  await live(page);
  await page.evaluate(() =>
    window.liveTest.say('Fictional: the rota needs two names.'),
  );
  await button(page, 'Stop live session').click();
  await button(page, /^End (and save|meeting)$/).click();
  await expect(button(page, 'Resume this meeting')).toBeEnabled();
  await settled(page);
  await page.evaluate(() => window.captureTest.holdStart());
  await doubleClickInPlace(page, button(page, 'Resume this meeting'));
  await expect(button(page, 'Cancel start')).toBeEnabled();
  await settled(page);
  expect(await count(page, 'resume_live_session')).toBe(1);
  expect(await count(page, 'stop_capture')).toBe(1);
});

for (const target of ['note', 'focus'] as const)
  test(`A double click on Dictate ${target} leaves it dictating, and a separate quick press stops it`, async ({
    page,
  }) => {
    await standIn(page, '/?live&processor=1');
    if (target === 'focus')
      await page.locator('.focus-disclosure > summary').click();
    const dictate = button(page, `Dictate ${target}`);
    const stop = button(page, 'Stop dictating');
    await doubleClickInPlace(page, dictate);
    await expect(stop).toBeEnabled();
    await settled(page);
    await expect(stop).toBeVisible();
    expect(await count(page, 'stop_note_dictation')).toBe(0);
    // The double click that stops it does not start it again.
    await doubleClickInPlace(page, stop);
    await expect(dictate).toBeEnabled();
    await settled(page);
    expect(await count(page, 'start_note_dictation')).toBe(1);
    expect(await count(page, 'stop_note_dictation')).toBe(1);
    // A press of its own on the same spot is not held back.
    await dictate.click();
    await stop.click();
    await expect.poll(() => count(page, 'stop_note_dictation')).toBe(2);
  });

test('A slow start of dictation gives the keyboard back', async ({ page }) => {
  await standIn(page, '/?live&processor=1');
  await slowly(page);
  await button(page, 'Dictate note').focus();
  await page.keyboard.press('Enter');
  await expect(button(page, 'Stop dictating')).toBeEnabled();
  await expect(button(page, 'Stop dictating')).toBeFocused();
});

async function microphoneCheck(page: Page) {
  await standIn(page, '/?live');
  await button(page, 'Settings').click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
}
/** Stops the page's clock. From then on it moves only by `passTime`. */
async function holdClock(page: Page) {
  await page.evaluate(() => {
    let now = performance.now();
    performance.now = () => now;
    Object.assign(window, { passTime: (ms: number) => (now += ms) });
  });
}
type HeldClock = { passTime: (ms: number) => void };

test('In Settings one press starts the microphone, and Stop there is a press of its own', async ({
  page,
}) => {
  await microphoneCheck(page);
  await doubleClickInPlace(page, button(page, 'Start microphone'));
  await settled(page);
  const stop = button(page, 'Stop microphone');
  await expect(stop).toBeEnabled();
  expect(await count(page, 'stop_microphone')).toBe(0);
  await stop.click();
  await expect.poll(() => count(page, 'stop_microphone')).toBe(1);
});

test('In Settings a double click that a busy page handles slowly leaves the microphone on', async ({
  page,
}) => {
  await microphoneCheck(page);
  await holdClock(page);
  // Longer than a second press is ignored passes right after the first one.
  await page.evaluate(() =>
    window.addEventListener(
      'click',
      () => (window as unknown as HeldClock).passTime(600),
      { once: true },
    ),
  );
  await doubleClickInPlace(page, button(page, 'Start microphone'));
  await settled(page);
  await expect(button(page, 'Stop microphone')).toBeEnabled();
  expect(await count(page, 'start_microphone')).toBe(1);
  expect(await count(page, 'stop_microphone')).toBe(0);
});

test('In Settings a quick press counted apart from the first does nothing, and a later one stops the microphone', async ({
  page,
}) => {
  await microphoneCheck(page);
  const start = button(page, 'Start microphone');
  await start.scrollIntoViewIfNeeded();
  const box = (await start.boundingBox())!;
  const at = [box.x + box.width / 2, box.y + box.height / 2] as const;
  await holdClock(page);
  await page.mouse.click(...at);
  const stop = button(page, 'Stop microphone');
  await expect(stop).toBeEnabled();
  await page.mouse.click(...at);
  await settled(page);
  await expect(stop).toBeEnabled();
  expect(await count(page, 'stop_microphone')).toBe(0);
  await page.evaluate(() => (window as unknown as HeldClock).passTime(600));
  await page.mouse.click(...at);
  await expect.poll(() => count(page, 'stop_microphone')).toBe(1);
});

test('A held Enter opens each part of the transcript once', async ({
  page,
}) => {
  await transcript(page, echoes);
  const opens: [string | RegExp, Locator][] = [
    ['Rename Speaker 1', page.getByLabel('Speaker 1 name')],
    [/^Show 2 likely echo/, button(page, /^Hide 2 likely echo/)],
    ['Last two minutes', button(page, 'Back to live')],
  ];
  for (const [name, opened] of opens) {
    await button(page, name).focus();
    await holdKey(page);
    await expect(opened).toBeVisible();
    await page.keyboard.press('Escape');
    await settled(page);
  }
});

test('Using a suggested name keeps the keyboard in the transcript', async ({
  page,
}) => {
  await transcript(page);
  await page.evaluate(() =>
    window.speakerNamesTest.set([
      {
        id: '1',
        speakerId: 0,
        name: 'River',
        conflicted: false,
        sources: [{ id: 'a', atMs: 1_000, text: 'My name is River.' }],
      },
      {
        id: '2',
        speakerId: 1,
        name: 'Sky',
        conflicted: false,
        sources: [
          { id: 'c', atMs: 4_000, text: 'The fictional rota is short.' },
        ],
      },
    ] as never),
  );
  // The next suggestions come at once; only the answer itself is slow.
  await page.evaluate(() => {
    const native = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (name: string, ...rest: unknown[]) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const { invoke } = native;
    native.invoke = async (name, ...rest) => {
      if (name === 'respond_speaker_name')
        await new Promise((done) => setTimeout(done, 400));
      return invoke(name, ...rest);
    };
  });
  await button(page, 'Use name').focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('#transcript-line-a')).toBeFocused();
  await settled(page);
  await expect(page.locator('#transcript-line-a')).toBeFocused();
});

test('Other keys, and Find that steps, still repeat', async ({ page }) => {
  await transcript(page, echoes);
  await heldArrowIsLeftAlone(page, [
    button(page, 'Stop live session'),
    button(page, 'Rename Speaker 1'),
    button(page, 'Last two minutes'),
  ]);
  await button(page, 'Last two minutes').focus();
  await page.keyboard.down('Tab');
  await page.keyboard.down('Tab');
  await page.keyboard.up('Tab');
  await expect(button(page, 'Last two minutes')).not.toBeFocused();
  const find = page.getByLabel('Find in live transcript');
  await find.focus();
  await page.keyboard.down('Space');
  await page.keyboard.down('Space');
  await page.keyboard.up('Space');
  await expect(find).toHaveValue('  ');
  await find.fill('i');
  const next = button(page, 'Next');
  await expect(next).toBeEnabled();
  await next.focus();
  const stopped = await page.evaluate(() => {
    const seen: boolean[] = [];
    window.addEventListener('keydown', (event) => {
      if (event.repeat) seen.push(event.defaultPrevented);
    });
    (window as unknown as { seen: boolean[] }).seen = seen;
    return seen.length;
  });
  expect(stopped).toBe(0);
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  expect(
    await page.evaluate(() => (window as unknown as { seen: boolean[] }).seen),
  ).toEqual([false]);
});
