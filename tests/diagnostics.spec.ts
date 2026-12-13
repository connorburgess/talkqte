import { expect, test } from '@playwright/test';
import { firstCue, firstLine, standIn } from './fixtures/stand-in';

// Settings → Diagnostics on the fictional native stand-in: the report holds
// versions, settings and fixed codes, and nothing from the meeting. Every
// value here is fictional.

const NOTE = 'Fictional note: the greenhouse keys are in the blue tin.';
const FOCUS = 'Agree the fictional potluck seating chart';
const NAME = 'Marisol';
const APPLICATION = 'Fictional Call';
const DEVICE = 'Fictional Studio Microphone';
// A meeting title as a Google Calendar event would set it.
const CALENDAR_TITLE = 'Fictional Quarterly Orchard Review';

test('diagnostics show codes and settings, never meeting content, and copy only after review', async ({
  page,
  context,
  browserName,
}) => {
  // Only Chromium lets a test read the clipboard back.
  const readable = browserName === 'chromium';
  if (readable)
    await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await standIn(page, '/?live');
  await page
    .getByRole('textbox', { name: 'Meeting notes', exact: true })
    .fill(NOTE);
  await page.evaluate(() => window.liveTest.start());
  await page.evaluate(
    ([line, question]) => window.liveTest.say(line, question),
    [firstLine, firstCue],
  );
  await page.evaluate(
    ({ application, focus, name, device, title }) =>
      window.liveTest.publish({
        focus: [focus],
        userName: name,
        meetingTitle: title,
        sources: {
          microphone: true,
          application,
          applicationAttached: true,
          applicationEnded: 'network',
          echoDropped: 3,
          echoes: [
            { id: 'e1', atMs: 2_000, speaker: 'You', text: 'Fictional echo.' },
          ],
        },
        transcription: {
          provider: 'Deepgram',
          stopped: 'stalled',
          reconnects: 2,
          lostMs: 4_200,
        },
        // Not a field the report reads; checked in case one ever carries it.
        deviceName: device,
      } as never),
    {
      application: APPLICATION,
      focus: FOCUS,
      name: NAME,
      device: DEVICE,
      title: CALENDAR_TITLE,
    },
  );

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Privacy & setup', exact: true })
    .click();
  const section = page.getByRole('region', { name: 'Diagnostics' });
  await expect(
    section.getByRole('button', { name: 'Copy diagnostics' }),
  ).toHaveCount(0);
  await section.getByRole('button', { name: 'Show diagnostics' }).click();
  const report = section.getByLabel('Diagnostics report');
  await expect(report).toBeFocused();
  const text = (await report.textContent()) ?? '';
  for (const expected of [
    'TalkQTE: 0.1 alpha',
    'Build: desktop',
    'Deepgram key: set',
    'ElevenLabs key: set',
    'Anthropic key: set',
    'OpenAI key: notSet',
    'Gemini key: notSet',
    'Transcription provider: deepgram',
    'Cue provider: anthropic',
    'Session: live',
    'Application source: yes',
    'Application stopped: network',
    'Echo lines marked: 3',
    'Transcription service: Deepgram',
    'Transcription stopped: stalled',
    'Transcription reconnects: 2',
    'Speech lost to reconnects (s): 4',
  ])
    expect(text).toContain(expected);
  for (const content of [
    NOTE,
    'greenhouse',
    FOCUS,
    'potluck',
    NAME,
    APPLICATION,
    DEVICE,
    CALENDAR_TITLE,
    'Orchard Review',
    firstLine,
    'welcome guide',
    firstCue,
    'Fictional echo',
    'fictional-initial',
    'sk-ant',
  ])
    expect(text, `the report holds "${content}"`).not.toContain(content);

  await section.getByRole('button', { name: 'Copy diagnostics' }).click();
  if (readable) {
    await expect(section.getByRole('status')).toHaveText(
      'Copied. Paste it into your report.',
    );
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
      text,
    );
  } else {
    await expect(section.getByRole('status')).toHaveText(
      /^(Copied\. Paste it into your report\.|Could not copy\. Select the text above and copy it yourself\.)$/,
    );
  }
  // Nothing is kept by the page.
  expect(
    await page.evaluate(() => [
      Object.keys(localStorage).length,
      Object.keys(sessionStorage).length,
    ]),
  ).toEqual([0, 0]);
});

test('diagnostics do not attribute stale usage to a provider-free or unrelated session', async ({
  page,
}) => {
  await page.goto('/');
  const reports = await page.evaluate(async () => {
    const modulePath = '/src/lib/diagnostics.ts';
    const { diagnosticsReport } = await import(/* @vite-ignore */ modulePath);
    const base = {
      desktop: true,
      liveAvailable: true,
      session: {
        live: true,
        simulated: false,
        status: 'running',
        elapsedMs: 1_000,
        transcript: [],
      },
      processing: {
        phase: 'unavailable',
        processor: null,
        approved: null,
        issue: null,
        capture: 'running',
      },
      usage: {
        provider: 'anthropic',
        model: 'claude-haiku-5-5',
        requests: 12,
        requestCap: null,
        spentMicroUsd: 1_000,
        customModel: false,
      },
      keys: null,
      microphone: null,
      preferences: null,
      transcriptionProvider: null,
      language: null,
    };
    const report = (
      processor: string | null,
      live = true,
      status = 'running',
      requestCap: number | null = null,
    ) =>
      diagnosticsReport({
        ...base,
        usage: { ...base.usage, requestCap },
        session: { ...base.session, live, simulated: !live, status },
        processing: {
          ...base.processing,
          processor: processor ? { id: processor } : null,
        },
      });
    return {
      noProcessor: report(null),
      otherProvider: report('openai-api'),
      lab: report('lab-api-selected-prior-v2'),
      simulated: report('anthropic-api', false),
      current: report('anthropic-api'),
      ended: report('anthropic-api', true, 'ended'),
      capped: report('anthropic-api', true, 'running', 100),
    };
  });
  for (const name of [
    'noProcessor',
    'otherProvider',
    'lab',
    'simulated',
  ] as const) {
    expect(reports[name], name).toContain('Cue requests: -\n');
    expect(reports[name], name).toContain('Estimated cue spend (USD): -\n');
  }
  for (const name of ['current', 'ended'] as const) {
    expect(reports[name], name).toContain('Cue requests: 12\n');
    expect(reports[name], name).toContain('Estimated cue spend (USD): 0.001\n');
  }
  expect(reports.capped).toContain('Cue requests: 12 of 100\n');
});

test('the diagnostics preview samples only a listening microphone with recognized backend provenance', async ({
  page,
}) => {
  await standIn(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Privacy & setup', exact: true })
    .click();
  const section = page.getByRole('region', { name: 'Diagnostics' });
  const report = section.getByLabel('Diagnostics report');
  await section.getByRole('button', { name: 'Show diagnostics' }).click();
  const refresh = section.getByRole('button', { name: 'Refresh' });
  const backend = 'Current microphone backend: ';
  const stage = 'VoiceProcessingIO fallback stage: ';
  const osStatus = 'VoiceProcessingIO fallback OSStatus: ';
  await expect(report).toContainText(backend + '-');
  await page.evaluate(() =>
    window.microphoneTest.send({
      status: 'listening',
      currentBackend: { backend: 'voiceProcessingIO' },
    }),
  );
  await expect(report).toContainText(backend + '-');
  await refresh.click();
  await expect(report).toContainText(backend + 'VoiceProcessingIO');
  await expect(report).toContainText(stage + '-');
  await expect(report).toContainText(osStatus + '-');
  await page.evaluate(() =>
    window.microphoneTest.send({
      currentBackend: { backend: 'cpal', fallbackStage: 'inputFormat' },
    }),
  );
  await refresh.click();
  await expect(report).toContainText(backend + 'CPAL');
  await expect(report).toContainText(stage + 'inputFormat');
  await expect(report).toContainText(osStatus + '-');
  await page.evaluate(() =>
    window.microphoneTest.send({
      currentBackend: {
        backend: 'cpal',
        fallbackStage: 'inputIo',
        fallbackOsStatus: -10865,
      },
    }),
  );
  await refresh.click();
  await expect(report).toContainText(backend + 'CPAL');
  await expect(report).toContainText(stage + 'inputIo');
  await expect(report).toContainText(osStatus + '-10865');
  await page.evaluate(() =>
    window.microphoneTest.send({ currentBackend: { backend: 'cpal' } }),
  );
  await refresh.click();
  await expect(report).toContainText(backend + 'CPAL');
  await expect(report).toContainText(stage + '-');
  await expect(report).toContainText(osStatus + '-');
  for (const invalid of [
    { backend: 'FictionalMicrophone' },
    { backend: 'cpal', fallbackStage: 'FictionalMicrophone' },
    {
      backend: 'cpal',
      fallbackStage: 'inputIo',
      fallbackOsStatus: 'FictionalMicrophone',
    },
    { backend: 'voiceProcessingIO', fallbackStage: 'initialize' },
    { backend: 'cpal', deviceName: 'FictionalMicrophone' },
  ]) {
    await page.evaluate(
      (value) => window.microphoneTest.send({ currentBackend: value as never }),
      invalid,
    );
    await refresh.click();
    await expect(report).toContainText(backend + '-');
    await expect(report).toContainText(stage + '-');
    await expect(report).toContainText(osStatus + '-');
    await expect(report).not.toContainText('FictionalMicrophone');
  }
  await page.evaluate(() =>
    window.microphoneTest.send({
      status: 'stopping',
      currentBackend: { backend: 'cpal', fallbackStage: 'initialize' },
    }),
  );
  await refresh.click();
  await expect(report).toContainText(backend + '-');
  await expect(report).toContainText(stage + '-');
});

test('the diagnostics preview names the default devices a listening microphone opened beside, without names', async ({
  page,
}) => {
  await standIn(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Privacy & setup', exact: true })
    .click();
  const section = page.getByRole('region', { name: 'Diagnostics' });
  const report = section.getByLabel('Diagnostics report');
  await section.getByRole('button', { name: 'Show diagnostics' }).click();
  const refresh = section.getByRole('button', { name: 'Refresh' });
  const input = 'Default input device type: ';
  const output = 'Default output device type: ';
  const shared = 'Input and output on one device: ';
  await expect(report).toContainText(input + '-');
  await page.evaluate(() =>
    window.microphoneTest.send({
      status: 'listening',
      currentBackend: {
        backend: 'cpal',
        fallbackStage: 'initialize',
        fallbackOsStatus: -10875,
      },
      currentRoute: {
        input: { transport: 'builtIn', sampleRate: 48000 },
        output: { transport: 'virtual', sampleRate: null },
        sharedDevice: false,
      },
    }),
  );
  await refresh.click();
  await expect(report).toContainText(input + 'builtIn, 48000 Hz');
  await expect(report).toContainText(output + 'virtual, rate unknown');
  await expect(report).toContainText(shared + 'no');
  await page.evaluate(() =>
    window.microphoneTest.send({
      currentRoute: {
        input: { transport: 'bluetooth', sampleRate: 16000 },
        output: null,
        sharedDevice: null,
      },
    }),
  );
  await refresh.click();
  await expect(report).toContainText(input + 'bluetooth, 16000 Hz');
  await expect(report).toContainText(output + '-');
  await expect(report).toContainText(shared + '-');
  for (const invalid of [
    {
      input: { transport: 'FictionalMicrophone', sampleRate: 48000 },
      output: null,
      sharedDevice: true,
    },
    {
      input: {
        transport: 'usb',
        sampleRate: 48000,
        name: 'FictionalMicrophone',
      },
      output: null,
      sharedDevice: true,
    },
    {
      input: { transport: 'usb', sampleRate: 1.5 },
      output: null,
      sharedDevice: true,
    },
    {
      input: null,
      output: null,
      sharedDevice: true,
      deviceName: 'FictionalMicrophone',
    },
  ]) {
    await page.evaluate(
      (value) => window.microphoneTest.send({ currentRoute: value as never }),
      invalid,
    );
    await refresh.click();
    await expect(report).toContainText(input + '-');
    await expect(report).not.toContainText('FictionalMicrophone');
  }
  await page.evaluate(() =>
    window.microphoneTest.send({
      status: 'stopping',
      currentRoute: {
        input: { transport: 'usb', sampleRate: 48000 },
        output: { transport: 'usb', sampleRate: 48000 },
        sharedDevice: true,
      },
    }),
  );
  await refresh.click();
  await expect(report).toContainText(input + '-');
  await expect(report).toContainText(shared + '-');
});

test('diagnostics format fixed-category quiet reasons when non-zero and reject unsafe keys', async ({
  page,
}) => {
  await page.goto('/');
  const reports = await page.evaluate(async () => {
    const modulePath = '/src/lib/diagnostics.ts';
    const { diagnosticsReport } = await import(/* @vite-ignore */ modulePath);
    const base = {
      desktop: true,
      liveAvailable: true,
      session: {
        live: true,
        simulated: false,
        session: 'session-quiet-1',
        status: 'ended',
        elapsedMs: 60_000,
        transcript: [],
      },
      processing: {
        session: 'session-quiet-1',
        phase: 'ended',
        processor: { id: 'anthropic-api' },
        approved: null,
        issue: null,
        capture: 'off',
      },
      usage: null,
      keys: null,
      microphone: null,
      preferences: null,
      transcriptionProvider: null,
      language: null,
    };
    const outcomes = {
      registered: true,
      dispatched: 8,
      pending: 0,
      quiet: 8,
      shown: 0,
      resolved: 0,
      withdrawn: 0,
      suppressed: 0,
      stale: 0,
      cancelled: 0,
      errors: 0,
      blocked: 0,
      lastIssue: null,
    };
    const withReasons = (quietReasons?: Record<string, unknown>) =>
      diagnosticsReport({
        ...base,
        processing: {
          ...base.processing,
          outcomes:
            quietReasons === undefined
              ? outcomes
              : { ...outcomes, quietReasons },
        } as never,
      });
    return {
      omitted: withReasons(undefined),
      empty: withReasons({}),
      populated: withReasons({
        garbledTranscript: 2,
        alreadyAnswered: 1,
        nothingActionable: 3,
        tooEarly: 1,
        other: 1,
      }),
      unknownKey: withReasons({ FICTIONAL_PRIVATE_SENTINEL: 1 }),
      exceedsQuiet: withReasons({ garbledTranscript: 9 }),
      zeroEntry: withReasons({ other: 0 }),
    };
  });

  expect(reports.omitted).not.toContain('Quiet reasons:');
  expect(reports.empty).not.toContain('Quiet reasons:');
  expect(reports.populated).toContain(
    'Quiet reasons: garbled transcript 2, already answered 1, nothing actionable 3, too early 1, other 1',
  );
  for (const name of ['unknownKey', 'exceedsQuiet', 'zeroEntry'] as const) {
    expect(reports[name], name).toContain(
      'Session cue outcomes: Outcome details are unavailable for this meeting.',
    );
    expect(reports[name], name).not.toContain('Quiet reasons:');
    expect(reports[name], name).not.toContain('SENTINEL');
  }
});
