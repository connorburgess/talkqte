import { expect, test, type Page } from '@playwright/test';
import { holdKey } from './fixtures/held-keys';
import type {} from './fixtures/native-microphone';
import type {} from './fixtures/native-meeting-notes';
import type {} from './fixtures/native-provider-keys';

async function openNative(page: Page, path = '/') {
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
  await page.goto(path);
}

const LINE = 'The fictional greenhouse keys are in the blue tin.';

async function session(page: Page, status: 'running' | 'ended') {
  await page.evaluate(
    ([text, status]) =>
      window.liveTest.publish({
        live: true,
        status: status as 'running' | 'ended',
        transcript: [
          { id: 't1-0-0', atMs: 5_000, speaker: 'Speaker', text },
          ...(location.search.includes('actions=several')
            ? [
                {
                  id: 't1-0-1',
                  atMs: 10000,
                  speaker: 'Speaker',
                  text: 'Kai will order seeds by Friday.',
                },
                {
                  id: 't1-0-2',
                  atMs: 15000,
                  speaker: 'Speaker',
                  text: 'We should water the herbs.',
                },
              ]
            : []),
        ],
        cue: null,
        meetingNotes: 'none',
      }),
    [LINE, status],
  );
}

const notesSection = (page: Page) =>
  page.getByRole('region', { name: 'Meeting notes', exact: true });
const writeButton = (page: Page) =>
  page.getByRole('button', { name: 'Generate notes' });
const commands = (page: Page) =>
  page.evaluate(() =>
    window.meetingNotesTest.calls.map((call) => call.command),
  );

test('offered only after a session ends, with an optional Include my notes checkbox', async ({
  page,
}) => {
  await openNative(page);
  await expect(writeButton(page)).toHaveCount(0);
  await session(page, 'running');
  await expect(writeButton(page)).toHaveCount(0);
  await session(page, 'ended');
  await expect(writeButton(page)).toBeVisible();
  const include = notesSection(page).getByRole('checkbox', {
    name: 'Include my notes',
  });
  await expect(include).not.toBeChecked();
  expect(await commands(page)).not.toContain('write_meeting_notes');
});

test('generated notes are checked, editable and join the export only when kept', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await page.evaluate(() => window.meetingNotesTest.hold());
  await writeButton(page).click();
  await expect(notesSection(page).getByRole('status')).toContainText(
    'Writing meeting notes…',
  );
  await page.evaluate(() => window.meetingNotesTest.release());
  const editor = page.getByRole('textbox', { name: 'Notes to keep, editable' });
  await expect(editor).toHaveValue(/Owner: not stated\. Due: not stated\./);
  await expect(
    page.getByRole('heading', { name: 'Check, edit, then keep or discard' }),
  ).toBeFocused();
  await expect(notesSection(page)).toContainText(
    'Latest request estimated cost: about $0.04.',
  );
  await page.getByText('Where each item came from').click();
  await expect(notesSection(page)).toContainText(`transcript 00:05 “${LINE}”`);
  // Not in the export before it is kept.
  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  const exportDialog = page.getByRole('dialog', { name: 'Review your export' });
  await expect(exportDialog.locator('pre')).not.toContainText(
    '## Meeting notes',
  );
  await page.keyboard.press('Escape');
  await editor.fill(
    (await editor.inputValue()).replace(
      'Return the keys',
      'Return the spare keys',
    ),
  );
  await page.getByRole('button', { name: 'Keep with this meeting' }).click();
  await expect(notesSection(page)).toContainText('Notes kept.');
  await expect(writeButton(page)).toHaveCount(0);
  // Long enough after the last press there that this one is a new one.
  await page.waitForTimeout(650);
  await page
    .getByRole('button', { name: 'Export Markdown…', exact: true })
    .click();
  await expect(exportDialog.locator('pre')).toContainText(
    'Return the spare keys to the blue tin. Owner: not stated.',
  );
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Remove kept notes' }).click();
  await expect(notesSection(page)).toContainText('Notes discarded.');
  await expect(writeButton(page)).toHaveCount(0);
  expect(
    (await commands(page)).filter((name) => name === 'write_meeting_notes'),
  ).toHaveLength(1);
});

test('a validation failure hides unchecked output and offers a separate retry review', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await page.evaluate(() =>
    window.meetingNotesTest.failNext(
      'None of the notes that came back passed the checks (the action items named owners that their lines do not mention), so none are shown. No notes were written. Nothing will be sent automatically.',
    ),
  );
  await writeButton(page).click();
  await expect(notesSection(page).getByRole('alert')).toContainText(
    'the action items named owners that their lines do not mention',
  );
  await expect(
    page.getByRole('textbox', { name: 'Notes to keep, editable' }),
  ).toHaveCount(0);
  await expect(writeButton(page)).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Review one retry' }),
  ).toBeVisible();
});

test('notes with items left out or shortened are shown with what the checks did', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  const notice =
    'Left out 2 items that failed a check: 1 cited a line that is not in the transcript, 1 only said there was nothing to note. Shortened 1 item at a sentence end to fit 400 characters, marked “shortened”; the cited lines have the rest.';
  await page.evaluate(
    (text) => window.meetingNotesTest.partialNext(text),
    notice,
  );
  await writeButton(page).click();
  const notes = notesSection(page);
  await expect(notes.getByText(notice)).toBeVisible();
  const editor = page.getByRole('textbox', { name: 'Notes to keep, editable' });
  await expect(editor).toHaveValue(
    /Return the keys to the blue tin\. \(shortened\)/,
  );
  await notes.getByText('Where each item came from').click();
  await expect(
    notes
      .locator('details')
      .filter({ has: page.getByText('Where each item came from') })
      .getByText(/blue tin\. \(shortened\)/),
  ).toBeVisible();
  // Not a failure: no alert, no retry, and the notes can be kept.
  await expect(notes.getByRole('alert')).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Review one retry' }),
  ).toHaveCount(0);
  await page.getByRole('button', { name: 'Keep with this meeting' }).click();
  await expect(notes).toContainText('Notes kept.');
});

test('a reply with nothing usable says why, keeps the transcript and states the retry cost once', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await page.evaluate(() =>
    window.meetingNotesTest.failNext(
      'None of the notes that came back passed the checks (the items cited lines that are not in the transcript), so none are shown. No notes were written. Nothing will be sent automatically.',
    ),
  );
  await writeButton(page).click();
  const notes = notesSection(page);
  await expect(notes.getByRole('alert')).toContainText(
    'the items cited lines that are not in the transcript',
  );
  await expect(notes).toContainText(
    'Your transcript is kept. You can review one retry: it sends the transcript again, which can cost another charge (shown before you send).',
  );
  // The cost is stated once, and "nothing is sent automatically" once.
  const text = (await notes.innerText()).replace(/\s+/g, ' ');
  expect(text.match(/another charge/g)).toHaveLength(1);
  expect(text.match(/automatically/g)).toHaveLength(1);
  await expect(
    page.getByRole('button', { name: 'Review one retry' }),
  ).toBeVisible();
  // The transcript is kept.
  await page.getByRole('tab', { name: 'Transcript' }).click();
  await expect(page.getByText(LINE).first()).toBeVisible();
});

test('a key problem sends nothing and leaves the request available', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await page.evaluate(() =>
    window.meetingNotesTest.refuseNext(
      'Add your Anthropic API key in Settings to write meeting notes. Nothing was sent.',
    ),
  );
  await writeButton(page).click();
  await expect(notesSection(page).getByRole('alert')).toContainText(
    'Nothing was sent.',
  );
  await expect(writeButton(page)).toBeVisible();
});

test('a new session clears the notes and offers the request again', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await writeButton(page).click();
  await expect(
    page.getByRole('textbox', { name: 'Notes to keep, editable' }),
  ).toBeVisible();
  await page.evaluate(() => window.meetingNotesTest.reset());
  await session(page, 'running');
  await expect(notesSection(page)).toHaveCount(0);
  await session(page, 'ended');
  await expect(writeButton(page)).toBeVisible();
});

test('the notes model is a plain setting with a careful default', async ({
  page,
}) => {
  await openNative(page);
  await page.getByRole('button', { name: 'Settings' }).first().click();
  await page.getByText('Custom model ID & meeting notes model').click();
  const choice = page.getByRole('combobox', {
    name: 'Model for meeting notes',
  });
  await expect(choice).toHaveValue('claude-opus-5-5');
  await choice.selectOption('claude-sonnet-5-5');
  await expect(choice).toHaveValue('claude-sonnet-5-5');
  expect(
    await page.evaluate(() =>
      window.meetingNotesTest.calls.find(
        (call) => call.command === 'set_meeting_notes_model',
      ),
    ),
  ).toEqual({
    command: 'set_meeting_notes_model',
    args: { model: 'claude-sonnet-5-5' },
  });
});

test('fits a narrow window', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 700 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await openNative(page);
  await session(page, 'ended');
  await expect(writeButton(page)).toBeVisible();
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth - window.innerWidth,
  );
  expect(overflow).toBeLessThanOrEqual(0);
});

test('Stop waiting before anything is sent leaves the request available', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  // The request is held as if the Keychain were still being read.
  await page.evaluate(() => window.meetingNotesTest.hold());
  await writeButton(page).click();
  await page.getByRole('button', { name: 'Stop waiting' }).click();
  await expect(notesSection(page).getByRole('alert')).toContainText(
    'Stopped before anything was sent. Nothing was sent.',
  );
  await expect(writeButton(page)).toBeVisible();
});

test('includes edited notes when Include my notes is checked', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await page.evaluate(() =>
    window.liveTest.publish({
      notes: 'Fictional first line\nFictional second line',
    }),
  );
  // Notes that arrive later turn Generate notes off while the cost is read
  // again, and a click at that moment is lost.
  await expect(
    page.getByRole('textbox', { name: 'Meeting notes', exact: true }),
  ).toHaveValue('Fictional first line\nFictional second line');
  await notesSection(page)
    .getByRole('checkbox', { name: 'Include my notes' })
    .check();
  await writeButton(page).click();
  await expect(
    page.getByRole('textbox', { name: 'Notes to keep, editable' }),
  ).toBeVisible();
  const writeCall = await page.evaluate(() =>
    window.meetingNotesTest.calls.find(
      (call) => call.command === 'write_meeting_notes',
    ),
  );
  expect(writeCall?.args).toMatchObject({ includeNotes: true });
});

test('uses the selected provider and omits cost estimates for custom notes models', async ({
  page,
}) => {
  await openNative(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByLabel('Cue & notes provider').selectOption('openai');
  await page.getByText('Custom model ID & meeting notes model').click();
  await page
    .getByLabel('Custom meeting notes model ID (optional)')
    .fill('gpt-5.4-codex');
  await page.getByRole('button', { name: 'Save notes model' }).click();
  await expect(
    page.getByText('Custom meeting notes model saved: gpt-5.4-codex.'),
  ).toBeVisible();

  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await session(page, 'ended');
  await writeButton(page).click();

  await expect(notesSection(page)).toContainText(
    'Estimated cost unavailable for custom model; check OpenAI Platform.',
  );
});

const INVALID =
  'None of the notes that came back passed the checks (the items cited no line, or more than eight), so none are shown. No notes were written. Nothing will be sent automatically.';
async function failFragmentedMeeting(page: Page) {
  await openNative(page);
  await page.evaluate(() =>
    window.liveTest.publish({
      live: true,
      status: 'ended',
      meetingNotes: 'none',
      transcript: Array.from({ length: 236 }, (_, index) => ({
        id: `fictional-${index}`,
        atMs: index * 1000,
        speaker: 'Speaker 1',
        text: `Fictional fragment ${index}.`,
      })),
      cue: null,
    }),
  );
  await page.evaluate(
    (message) => window.meetingNotesTest.failNext(message),
    INVALID,
  );
  await writeButton(page).click();
  await expect(
    page.getByRole('button', { name: 'Review one retry' }),
  ).toBeVisible();
}

test('236 fragments: reviewing and cancelling a retry sends nothing; confirmation sends once', async ({
  page,
}) => {
  await failFragmentedMeeting(page);
  const review = page.getByRole('button', { name: 'Review one retry' });
  await review.click();
  await expect(
    page.getByRole('heading', { name: 'Review the final retry' }),
  ).toBeFocused();
  await expect(notesSection(page)).toContainText('236 transcript lines');
  await expect(notesSection(page)).toContainText('without your notes');
  await expect(notesSection(page)).toContainText(
    'Combined worst-case estimate: $0.67',
  );
  expect(
    (await commands(page)).filter((c) => c === 'write_meeting_notes'),
  ).toHaveLength(1);
  await page.getByRole('button', { name: 'Cancel review' }).click();
  await expect(review).toBeFocused();
  expect(
    (await commands(page)).filter((c) => c === 'write_meeting_notes'),
  ).toHaveLength(1);
  await review.click();
  await page.getByRole('button', { name: 'Send final retry' }).click();
  await expect(
    page.getByRole('textbox', { name: 'Notes to keep, editable' }),
  ).toBeVisible();
  expect(
    (await commands(page)).filter((c) => c === 'write_meeting_notes'),
  ).toHaveLength(2);
  await expect(review).toHaveCount(0);
});

test('a second failed validation is final, preserves transcript and never offers a third request', async ({
  page,
}) => {
  await failFragmentedMeeting(page);
  await page.getByRole('button', { name: 'Review one retry' }).click();
  await page.evaluate(
    (message) => window.meetingNotesTest.failNext(message),
    INVALID,
  );
  await page.getByRole('button', { name: 'Send final retry' }).click();
  await expect(notesSection(page)).toContainText('No retry is available');
  await expect(notesSection(page).getByRole('alert')).toBeFocused();
  await expect(
    page.getByRole('button', { name: 'Review one retry' }),
  ).toHaveCount(0);
  expect(
    await page.evaluate(() => window.liveTest.session().transcript.length),
  ).toBe(236);
  expect(
    (await commands(page)).filter((c) => c === 'write_meeting_notes'),
  ).toHaveLength(2);
});

test('retry scope changes invalidate review and require another explicit review', async ({
  page,
}) => {
  await failFragmentedMeeting(page);
  await page
    .getByRole('checkbox', { name: 'Include my notes in retry' })
    .check();
  await page.evaluate(() =>
    window.liveTest.publish({ notes: 'Fictional reminder.' }),
  );
  await page.getByRole('button', { name: 'Review one retry' }).click();
  await expect(notesSection(page)).toContainText('with 1 lines of your notes');
  await page.evaluate(() =>
    window.liveTest.publish({
      notes: 'Fictional updated reminder.\nSecond line.',
    }),
  );
  await expect(
    page.getByRole('button', { name: 'Send final retry' }),
  ).toHaveCount(0);
  expect(
    (await commands(page)).filter((c) => c === 'write_meeting_notes'),
  ).toHaveLength(1);
  await page.getByRole('button', { name: 'Review one retry' }).click();
  await expect(notesSection(page)).toContainText('with 2 lines of your notes');
});

test('a stale retry confirmation never silently replans or resends', async ({
  page,
}) => {
  await failFragmentedMeeting(page);
  await page.getByRole('button', { name: 'Review one retry' }).click();
  await page.evaluate(() =>
    window.meetingNotesTest.refuseNext(
      'What would be sent has changed since you looked. Review it again. Nothing was sent.',
    ),
  );
  const before = (await commands(page)).filter(
    (c) => c === 'meeting_notes_plan',
  ).length;
  await page.getByRole('button', { name: 'Send final retry' }).click();
  await expect(notesSection(page).getByRole('alert')).toContainText(
    'Nothing was sent.',
  );
  expect(
    (await commands(page)).filter((c) => c === 'meeting_notes_plan'),
  ).toHaveLength(before);
  await expect(
    page.getByRole('button', { name: 'Send final retry' }),
  ).toHaveCount(0);
  await expect(
    page.getByRole('button', { name: 'Review one retry' }),
  ).toBeFocused();
});

test('unsent retry cancellation restores the failure and permits a fresh review', async ({
  page,
}) => {
  await failFragmentedMeeting(page);
  await page.getByRole('button', { name: 'Review one retry' }).click();
  await page.evaluate(() => window.meetingNotesTest.hold());
  await page.getByRole('button', { name: 'Send final retry' }).click();
  await page.getByRole('button', { name: 'Stop waiting' }).click();
  await expect(notesSection(page).getByRole('alert')).toContainText(
    'Stopped before anything was sent.',
  );
  await page.getByRole('button', { name: 'Review one retry' }).click();
  await expect(
    page.getByRole('heading', { name: 'Review the final retry' }),
  ).toBeFocused();
});

test('transport failure offers transcript review but no validation retry', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await page.evaluate(() =>
    window.meetingNotesTest.failNext(
      'The provider did not finish in time. No notes were written. Nothing will be sent automatically.',
    ),
  );
  await writeButton(page).click();
  await expect(notesSection(page)).toContainText('No retry is available');
  await expect(
    page.getByRole('button', { name: 'Review one retry' }),
  ).toHaveCount(0);
});

test('final retry review fits a narrow window and has no accessibility violations', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await failFragmentedMeeting(page);
  await page.getByRole('button', { name: 'Review one retry' }).click();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth - innerWidth,
    ),
  ).toBeLessThanOrEqual(0);
  const { default: AxeBuilder } = await import('@axe-core/playwright');
  expect(
    (await new AxeBuilder({ page }).include('.meeting-notes').analyze())
      .violations,
  ).toEqual([]);
});

test('unknown model pricing blocks retry planning without a second write', async ({
  page,
}) => {
  await failFragmentedMeeting(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByText('Custom model ID & meeting notes model').click();
  await page
    .getByLabel('Custom meeting notes model ID (optional)')
    .fill('fictional-custom-notes-model');
  await page.getByRole('button', { name: 'Save notes model' }).click();
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await page.getByRole('button', { name: 'Review one retry' }).click();
  await expect(notesSection(page).getByRole('alert')).toContainText(
    'unknown model pricing',
  );
  await expect(
    page.getByRole('button', { name: 'Send final retry' }),
  ).toHaveCount(0);
  expect(
    (await commands(page)).filter((c) => c === 'write_meeting_notes'),
  ).toHaveLength(1);
});

test('a replacement session drops a late retry result and its review', async ({
  page,
}) => {
  await failFragmentedMeeting(page);
  await page.getByRole('button', { name: 'Review one retry' }).click();
  await page.evaluate(() => window.meetingNotesTest.hold());
  await page.getByRole('button', { name: 'Send final retry' }).click();
  await expect(notesSection(page)).toContainText('Writing meeting notes');
  await page.evaluate(() =>
    window.liveTest.publish({
      session: 'fictional-replacement-session',
      status: 'running',
      meetingNotes: 'none',
      transcript: [],
    }),
  );
  await page.evaluate(() => window.meetingNotesTest.release());
  await expect(notesSection(page)).toHaveCount(0);
  await expect(
    page.getByRole('textbox', { name: 'Notes to keep, editable' }),
  ).toHaveCount(0);
});

test('only the edited follow-up reaches the clipboard on explicit copy', async ({
  page,
}) => {
  await openNative(page, '/?actions=several');
  const writes: string[] = [];
  await page.exposeFunction('recordCopy', (value: string) => {
    writes.push(value);
  });
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: Reflect.get(window, 'recordCopy') },
    });
  });
  await session(page, 'ended');
  await writeButton(page).click();
  const notes = notesSection(page);
  await notes.getByText('Prepare a follow-up').click();
  const before = await commands(page);
  const preview = notes.getByRole('button', { name: 'Preview follow-up' });
  await expect(preview).toBeDisabled();
  await notes.getByRole('checkbox', { name: /Order seeds/ }).check();
  await expect(
    notes.getByText(/Kai will order seeds by Friday/).filter({ visible: true }),
  ).toBeVisible();
  await notes.getByRole('checkbox', { name: /Return the keys/ }).check();
  await preview.click();
  const editor = notes.getByRole('textbox', { name: 'Follow-up to copy' });
  await expect(editor).toBeFocused();
  await expect(editor).toHaveValue(
    '- Return the keys to the blue tin.\n- Order seeds. Owner: Kai · Due: Friday',
  );
  const copy = notes.getByRole('button', { name: 'Copy follow-up' });
  await editor.fill(' ');
  await expect(copy).toBeDisabled();
  const edited = 'Return the keys.\nKai will order seeds by Friday.';
  await editor.fill(edited);
  expect(writes).toEqual([]);
  await copy.click();
  await expect(notes.getByText('Follow-up copied.')).toBeVisible();
  expect(writes).toEqual([edited]);
  expect(await commands(page)).toEqual(before);
  await notes
    .getByRole('button', { name: 'Discard preview and reselect' })
    .click();
  await expect(editor).toHaveCount(0);
  await preview.click();
  await expect(editor).not.toHaveValue(edited);
  await notes.getByRole('button', { name: 'Discard', exact: true }).click();
  await expect(notes.getByText('Prepare a follow-up')).toHaveCount(0);
  expect(writes).toEqual([edited]);
});

test('blocked clipboard selects the preview for manual copy', async ({
  page,
}) => {
  await openNative(page);
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', { value: undefined });
  });
  await session(page, 'ended');
  await writeButton(page).click();
  const notes = notesSection(page);
  await notes.getByText('Prepare a follow-up').click();
  await notes.getByRole('checkbox', { name: /Return the keys/ }).check();
  await notes.getByRole('button', { name: 'Preview follow-up' }).click();
  await notes.getByRole('button', { name: 'Copy follow-up' }).click();
  await expect(notes.getByText(/Clipboard unavailable/)).toBeVisible();
  const editor = notes.getByRole('textbox', { name: 'Follow-up to copy' });
  await expect(editor).toBeFocused();
  expect(
    await editor.evaluate((el: HTMLTextAreaElement) =>
      el.value.slice(el.selectionStart, el.selectionEnd),
    ),
  ).toEqual(await editor.inputValue());
  await notes.getByRole('button', { name: 'Keep with this meeting' }).click();
  await expect(editor).toHaveCount(0);
});

test('draft without actions offers no follow-up', async ({ page }) => {
  await openNative(page, '/?actions=none');
  await session(page, 'ended');
  await writeButton(page).click();
  await expect(
    notesSection(page).getByText('Where each item came from'),
  ).toBeVisible();
  await expect(notesSection(page).getByText('Prepare a follow-up')).toHaveCount(
    0,
  );
});

async function editedFollowUp(page: Page) {
  await openNative(page, '/?actions=several');
  await session(page, 'ended');
  await writeButton(page).click();
  const notes = notesSection(page);
  await notes.getByText('Prepare a follow-up').click();
  await notes.getByRole('checkbox', { name: /Order seeds/ }).check();
  await notes.getByRole('button', { name: 'Preview follow-up' }).click();
  const editor = notes.getByRole('textbox', { name: 'Follow-up to copy' });
  await editor.fill('Kai will order sunflower seeds.');
  return { editor, notes };
}

test('follow-up survives navigation and warns before losing uncopied edits', async ({
  page,
}) => {
  const { editor, notes } = await editedFollowUp(page);
  for (const name of ['Meetings', 'Settings']) {
    await page.getByRole('button', { name, exact: true }).click();
    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    await expect(editor).toHaveValue('Kai will order sunflower seeds.');
    await expect(
      notes.getByRole('checkbox', { name: /Order seeds/ }),
    ).toBeChecked();
  }
  await notes.getByRole('button', { name: 'Keep with this meeting' }).click();
  await expect(notes.getByRole('alert')).toContainText('edited follow-up');
  await notes.getByRole('button', { name: 'Cancel', exact: true }).click();
  await notes.getByRole('button', { name: 'Discard', exact: true }).click();
  await expect(editor).toHaveValue('Kai will order sunflower seeds.');
  await notes
    .getByRole('button', { name: 'Discard notes and follow-up' })
    .click();
  await expect(editor).toHaveCount(0);
});

test('a follow-up citation focuses the exact transcript line and returns with edits', async ({
  page,
}) => {
  const { editor, notes } = await editedFollowUp(page);
  const source = notes.getByRole('button', { name: 'transcript 00:10' });
  await source.click();
  const line = page.locator('#transcript-line-t1-0-1');
  await expect(line).toBeFocused();
  await expect(line).toContainText('Kai will order seeds by Friday.');
  await page.getByRole('button', { name: 'Back to follow-up' }).click();
  await expect(source).toBeFocused();
  await expect(editor).toHaveValue('Kai will order sunflower seeds.');
});

test('a slow copy offers manual selection and cannot mark a later edit copied', async ({
  page,
}) => {
  const { editor, notes } = await editedFollowUp(page);
  await page.evaluate(() => {
    Object.defineProperty(navigator, 'clipboard', {
      value: {
        writeText: () =>
          new Promise<void>((resolve) =>
            window.addEventListener('finish-copy', () => resolve(), {
              once: true,
            }),
          ),
      },
    });
  });
  const copy = notes.getByRole('button', { name: 'Copy follow-up' });
  await copy.click();
  await expect(copy).toBeFocused();
  await expect(editor).toBeEditable();
  await expect(
    notes.getByRole('button', { name: 'Discard preview and reselect' }),
  ).toBeEnabled();
  await expect(notes.getByText(/Clipboard unavailable/)).toBeVisible();
  expect(
    await editor.evaluate((el: HTMLTextAreaElement) =>
      el.value.slice(el.selectionStart, el.selectionEnd),
    ),
  ).toEqual('Kai will order sunflower seeds.');
  await editor.fill('Revised after copy');
  await page.evaluate(() => window.dispatchEvent(new Event('finish-copy')));
  await expect(editor).toHaveValue('Revised after copy');
  await expect(notes.getByText('Follow-up copied.')).toHaveCount(0);
});

test('corrected citations never redirect to a substitute within the same second', async ({
  page,
}) => {
  const { notes } = await editedFollowUp(page);
  const link = notes.getByRole('button', { name: 'transcript 00:10' });
  await expect(link).toBeVisible();
  await page.evaluate(() => {
    const transcript = window.liveTest.session().transcript;
    const original = transcript[1];
    return window.liveTest.publish({
      transcript: [
        transcript[0],
        { ...original, text: 'Kai will order pots instead.' },
        { ...original, id: 't1-0-3', atMs: 10500 },
        transcript[2],
      ],
    });
  });
  await expect(link).toHaveCount(0);
  await expect(
    notes.getByText(/Kai will order seeds by Friday/).filter({ visible: true }),
  ).toBeVisible();
});

test('only deleting the source meeting removes an edited follow-up', async ({
  page,
}) => {
  await openNative(page, '/?actions=several');
  await page.evaluate(() =>
    window.historyTest.add({
      title: 'Fictional other meeting',
      startedAtMs: Date.UTC(2026, 10, 4, 10),
      durationMs: 900000,
      sources: 'microphone',
      transcript: [{ atMs: 1500, text: 'Check the orchard.' }],
      notes: '',
      cues: [],
    }),
  );
  await session(page, 'running');
  await session(page, 'ended');
  await expect(page.locator('.session-badge.is-saved')).toHaveText('Saved');
  await writeButton(page).click();
  const notes = notesSection(page);
  await notes.getByText('Prepare a follow-up').click();
  await notes.getByRole('checkbox', { name: /Order seeds/ }).check();
  await notes.getByRole('button', { name: 'Preview follow-up' }).click();
  const editor = notes.getByRole('textbox', { name: 'Follow-up to copy' });
  await editor.fill('Edited sunflower order');
  for (const source of [false, true]) {
    await page.getByRole('button', { name: 'Meetings', exact: true }).click();
    await page
      .locator('.history-item')
      .filter({ hasText: source ? /Meeting, / : /Fictional other meeting/ })
      .click();
    await page
      .getByRole('button', { name: 'Delete meeting…', exact: true })
      .click();
    const confirm = page.getByRole('group', { name: /Delete “/ });
    await expect(confirm.getByText(/uncopied follow-up edits/)).toHaveCount(
      source ? 1 : 0,
    );
    await confirm
      .getByRole('button', { name: 'Delete meeting', exact: true })
      .click();
    await expect(confirm).toHaveCount(0);
    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    if (source) {
      await expect(
        page.getByRole('heading', { name: 'No session yet' }),
      ).toBeVisible();
    } else {
      await expect(editor).toHaveValue('Edited sunflower order');
    }
  }
  await expect(editor).toHaveCount(0);
  await expect(notes.getByText('Prepare a follow-up')).toHaveCount(0);
});

for (const all of [false, true]) {
  test(`deleting ${all ? 'all meetings' : 'the source'} while writing rejects a late notes result`, async ({
    page,
  }) => {
    await openNative(page);
    await session(page, 'running');
    await session(page, 'ended');
    await expect(page.locator('.session-badge.is-saved')).toHaveText('Saved');
    await page.evaluate(() => window.meetingNotesTest.hold());
    await writeButton(page).click();
    await expect(
      notesSection(page).getByText(/Writing meeting notes/),
    ).toBeVisible();
    if (all) {
      await page.getByRole('button', { name: 'Settings', exact: true }).click();
      await page
        .getByRole('link', { name: 'Meetings & storage', exact: true })
        .click();
      await page.getByRole('button', { name: 'Delete all meetings…' }).click();
      await page
        .getByRole('button', { name: 'Delete all meetings', exact: true })
        .click();
      await expect(page.getByText('All saved meetings deleted.')).toBeVisible();
    } else {
      await page.getByRole('button', { name: 'Meetings', exact: true }).click();
      await page.locator('.history-item').click();
      await page
        .getByRole('button', { name: 'Delete meeting…', exact: true })
        .click();
      await page
        .getByRole('button', { name: 'Delete meeting', exact: true })
        .click();
      await expect(page.locator('.history-item')).toHaveCount(0);
    }
    // Deleting the source resets the working copy; releasing the held response
    // cannot restore meeting notes or recreate the deleted meeting.
    await page.evaluate(() => window.meetingNotesTest.release());
    await expect
      .poll(() => page.evaluate(() => window.liveTest.session().meetingNotes))
      .toBe('none');
    await page.getByRole('button', { name: 'Notebook', exact: true }).click();
    await expect(
      page.getByRole('heading', { name: 'No session yet' }),
    ).toBeVisible();
    const notes = notesSection(page);
    await expect(notes.getByRole('textbox')).toHaveCount(0);
    await expect(notes.getByText('Prepare a follow-up')).toHaveCount(0);
    expect(await page.evaluate(() => window.historyTest.meetings())).toEqual(
      [],
    );
  });
}

const costLine = (page: Page) =>
  notesSection(page).locator('.meeting-notes-cost');
const writes = async (page: Page) =>
  (await commands(page)).filter((c) => c === 'write_meeting_notes').length;
const narrowAndWide = [
  { width: 390, height: 780 },
  { width: 1320, height: 900 },
];

test('the model and its likely and highest cost are shown before the first press', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await expect(costLine(page)).toHaveText(
    'Uses claude-opus-5-5. Likely $0.07, at most $0.34 (estimates).',
  );
  await expect(writeButton(page)).toHaveAccessibleDescription(
    /Uses claude-opus-5-5\. Likely \$0\.07/,
  );
  expect(await writes(page)).toBe(0);

  // The next notes request follows a choice made in Settings meanwhile, and a
  // cost under a cent is not shown as nothing.
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByLabel('Cue & notes provider').selectOption('openai');
  await page.getByText('Custom model ID & meeting notes model').click();
  await page.getByLabel('Model for meeting notes').selectOption('gpt-6-luna');
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await expect(costLine(page)).toHaveText(
    'Uses gpt-6-luna. Likely under $0.01, at most $0.01 (estimates).',
  );
  // One press still sends.
  await writeButton(page).click();
  await expect(page.getByLabel('Notes to keep, editable')).toBeVisible();
  expect(await writes(page)).toBe(1);
});

test('a model without a price and a plan that cannot be read say so plainly', async ({
  page,
}) => {
  await openNative(page);
  await page.evaluate(() => {
    window.providerKeysTest.setSavedModels('openai', null, 'fictional-tuned-1');
    window.meetingNotesTest.failPlan(
      "This meeting's transcript is longer than one request can take. Nothing was sent.",
    );
  });
  await session(page, 'ended');
  await expect(costLine(page)).toHaveText(
    "The model and cost could not be read, so nothing can be sent yet. This meeting's transcript is longer than one request can take. Nothing was sent.",
  );
  // A press without a line to go by reads it again and sends nothing.
  const reads = async () =>
    (await commands(page)).filter((c) => c === 'meeting_notes_plan').length;
  const before = await reads();
  await writeButton(page).click();
  await expect.poll(reads).toBe(before + 1);
  await expect(costLine(page)).toContainText('could not be read');
  await expect(writeButton(page)).toBeFocused();
  expect(await writes(page)).toBe(0);
  await page.evaluate(() => window.meetingNotesTest.failPlan(null));
  await writeButton(page).click();
  await expect(costLine(page)).toHaveText(
    'Uses fictional-tuned-1. Cost unknown: TalkQTE has no price for this model.',
  );
  await expect(writeButton(page)).toBeFocused();
  expect(await writes(page)).toBe(0);
  await writeButton(page).click();
  await expect(page.getByLabel('Notes to keep, editable')).toBeVisible();
});

test('a price that changed since it was shown is not sent; the new line is shown', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await expect(costLine(page)).toContainText('Likely $0.07');
  await page.evaluate(() => window.meetingNotesTest.changePrice());
  await writeButton(page).click();
  await expect(notesSection(page).getByRole('alert')).toContainText(
    'Nothing was sent. Check the new line, then press Generate notes again.',
  );
  await expect(costLine(page)).toContainText('Likely $0.15');
  await expect(writeButton(page)).toBeFocused();
  // Refused once, and never sent again without a press.
  expect(await writes(page)).toBe(1);
  await expect(page.getByLabel('Notes to keep, editable')).toHaveCount(0);
  await writeButton(page).click();
  await expect(page.getByLabel('Notes to keep, editable')).toBeVisible();
  expect(await writes(page)).toBe(2);
});

test('changing what would be sent reads the model and cost again', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await expect(writeButton(page)).toBeEnabled();
  await page
    .getByRole('checkbox', { name: 'Include my notes', exact: true })
    .check();
  await page.evaluate(() =>
    window.liveTest.publish({ notes: 'A fictional reminder.' }),
  );
  await writeButton(page).click();
  await expect(page.getByLabel('Notes to keep, editable')).toBeVisible();
  expect(await writes(page)).toBe(1);
});

for (const viewport of narrowAndWide) {
  test(`a retired notes model is answered beside Generate notes before anything is sent, ${viewport.width}px`, async ({
    page,
  }) => {
    await page.setViewportSize(viewport);
    await openNative(page);
    await page.evaluate(() =>
      window.providerKeysTest.setSavedModels('openai', null, 'gpt-4.1'),
    );
    await session(page, 'ended');
    const notice = notesSection(page).getByText('You chose gpt-4.1.');
    await expect(notice).toBeVisible();
    await expect(notice).toContainText('now uses gpt-6-luna');
    await expect(costLine(page)).toContainText('Uses gpt-6-luna.');
    await expect(writeButton(page)).toBeDisabled();
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > window.innerWidth,
      ),
    ).toBe(false);

    await page.getByRole('button', { name: 'Keep gpt-6-luna' }).click();
    await expect(notice).toHaveCount(0);
    await expect(writeButton(page)).toBeFocused();
    await expect(costLine(page)).toContainText('Uses gpt-6-luna.');
    expect(await writes(page)).toBe(0);
    await writeButton(page).click();
    await expect(page.getByLabel('Notes to keep, editable')).toBeVisible();
    expect(await writes(page)).toBe(1);
  });
}

for (const press of ['held', 'pressed twice'] as const)
  test(`Enter ${press} on Keep never goes on to send the notes request`, async ({
    page,
  }) => {
    await openNative(page);
    await page.evaluate(() =>
      window.providerKeysTest.setSavedModels('openai', null, 'gpt-4.1'),
    );
    await session(page, 'ended');
    await page.getByRole('button', { name: 'Keep gpt-6-luna' }).focus();
    if (press === 'held') await holdKey(page);
    else await page.keyboard.press('Enter');
    // Focus is handed to the button that sends and is billed.
    await expect(writeButton(page)).toBeFocused();
    if (press === 'pressed twice') await page.keyboard.press('Enter');
    await page.waitForTimeout(650);
    expect(await writes(page)).toBe(0);
    await expect(writeButton(page)).toBeFocused();
    // A press of its own sends.
    await page.keyboard.press('Enter');
    await expect(page.getByLabel('Notes to keep, editable')).toBeVisible();
    expect(await writes(page)).toBe(1);
  });

test('focus stays in Meeting notes when the pressed button goes with its step', async ({
  page,
}) => {
  await openNative(page);
  await session(page, 'ended');
  await page.evaluate(() => window.meetingNotesTest.hold());
  await writeButton(page).press('Enter');
  await expect(
    page.getByRole('button', { name: 'Stop waiting' }),
  ).toBeVisible();
  await expect(notesSection(page)).toBeFocused();
  await page.evaluate(() => window.meetingNotesTest.release());
  await expect(
    page.getByRole('heading', { name: 'Check, edit, then keep or discard' }),
  ).toBeFocused();
  await page
    .getByRole('button', { name: 'Keep with this meeting' })
    .press('Enter');
  await expect(notesSection(page)).toContainText('Notes kept.');
  await expect(notesSection(page)).toBeFocused();
  await page.getByRole('button', { name: 'Remove kept notes' }).press('Enter');
  await expect(notesSection(page)).toContainText('Notes discarded.');
  await expect(notesSection(page)).toBeFocused();
});
