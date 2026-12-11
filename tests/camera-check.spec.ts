import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

interface CameraInitConfig {
  mode?:
    | 'ready'
    | 'unavailable'
    | 'denied'
    | 'missing'
    | 'busy-live'
    | 'busy-mic'
    | 'busy-dictation'
    | 'busy-hardware';
  unavailableReason?: string;
  controllerId?: number;
  unregistered?: boolean;
}

async function openCameraApp(
  page: Page,
  config: CameraInitConfig = {},
  query = '',
) {
  await page.addInitScript((init) => {
    window.cameraCheckConfig = init;
  }, config);

  await page.route(/:\d+\/(\?.*)?$/, async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      body: (await response.text()).replace(
        '/src/main.tsx',
        '/tests/fixtures/native-camera-check.ts',
      ),
    });
  });

  const sep = query ? (query.startsWith('?') ? query : `?${query}`) : '';
  const suffix = sep ? `${sep}&live&keys=set` : '?live&keys=set';
  await page.goto(`/${suffix}`);
  await page.waitForFunction(() => !!window.cameraCheckTest);
}

async function openCaptureSettings(page: Page) {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page
    .getByRole('navigation', { name: 'Settings sections' })
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
}

async function axeViolations(page: Page) {
  // Let colour transitions settle first: a section link that has just lost
  // its current state fades for 140 ms, and axe reads a blend of the two
  // states if it samples mid-fade.
  await page.evaluate(() =>
    Promise.all(
      document
        .getAnimations()
        .filter((a) => a.effect?.getTiming().iterations !== Infinity)
        .map((a) => a.finished),
    ),
  );
  const result = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
    .analyze();
  return result.violations.map(
    (v) =>
      `${v.id} (${v.impact}): ${v.nodes.map((n) => n.target.join(' ')).join(', ')}`,
  );
}

test('Settings mount performs passive snapshot only (zero auto-enumeration) and explicit Check camera shows mirrored local preview with Escape stop', async ({
  page,
}) => {
  await openCameraApp(page);
  await openCaptureSettings(page);

  const card = page.getByRole('region', { name: 'Camera check' });
  await expect(card).toBeVisible();
  await expect(card).toHaveAttribute('data-camera-state', 'off');
  await expect(card.getByRole('status').first()).toHaveText('Off');

  // Opening Settings must only invoke passive camera_check_snapshot — never
  // start, enumerate, pull frames, or send heartbeats automatically.
  const mountCalls = await page.evaluate(() => window.cameraCheckTest!.calls());
  expect(mountCalls.length).toBeGreaterThanOrEqual(1);
  expect(Array.from(new Set(mountCalls.map((c) => c.cmd)))).toEqual([
    'camera_check_snapshot',
  ]);
  await expect(card.getByLabel('Camera', { exact: true })).toHaveCount(0);

  // Explicit Check camera starts local preview and pulls bounded frames.
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(card.getByRole('status').first()).toHaveText(
    'Previewing locally',
  );

  const img = card.getByAltText('Mirrored local camera preview');
  await expect(img).toBeVisible();
  await expect(img).toHaveClass(/is-mirrored/);
  await expect(card.getByLabel('Camera', { exact: true })).toBeVisible();

  // Escape stops the active preview and returns focus to Check camera. macOS
  // WebKit, which the installed app runs in, does not focus a clicked button,
  // so start from the body: Escape must work there too.
  await page.evaluate(() => (document.activeElement as HTMLElement).blur());
  await page.keyboard.press('Escape');
  await expect(card).toHaveAttribute('data-camera-state', 'off');
  await expect(img).toHaveCount(0);
  await expect(
    card.getByRole('button', { name: 'Check camera', exact: true }),
  ).toBeFocused();
});

test('stopping remains distinct from off until native confirms release and failed stop never fakes stopping or off', async ({
  page,
}) => {
  await openCameraApp(page);
  await openCaptureSettings(page);

  const card = page.getByRole('region', { name: 'Camera check' });
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(
    card.getByAltText('Mirrored local camera preview'),
  ).toBeVisible();

  // Failed stop must keep native state (previewing), never fake Stopping or Off,
  // and use the truthful unowned label while no frames are shown.
  await page.evaluate(() =>
    window.cameraCheckTest!.failNextStop('Hardware cleanup busy.'),
  );
  await card.getByRole('button', { name: 'Stop camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(card.getByRole('status').first()).toHaveText(
    'Camera may still be active',
  );
  await expect(card.getByRole('alert')).toContainText('Hardware cleanup busy.');

  // Held native stop must show Stopping… strictly while native holds cleanup.
  await page.evaluate(() => window.cameraCheckTest!.holdNextStop());
  await card.getByRole('button', { name: 'Stop camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'stopping');
  await expect(card.getByRole('status').first()).toHaveText('Stopping…');
  await expect(
    card.getByRole('button', { name: 'Stopping camera…', exact: true }),
  ).toBeDisabled();
  await expect(card.getByAltText('Mirrored local camera preview')).toHaveCount(
    0,
  );

  // Only after native confirms cleanup does state transition to Off.
  await page.evaluate(() => window.cameraCheckTest!.releaseHeldStop());
  await expect(card).toHaveAttribute('data-camera-state', 'off');
  await expect(card.getByRole('status').first()).toHaveText('Off');
  await expect(
    card.getByRole('button', { name: 'Check camera', exact: true }),
  ).toBeEnabled();
});

test('switching Settings tabs stops preview and cancels held starting without leaking frames or touching a later preview', async ({
  page,
}) => {
  await openCameraApp(page);
  await openCaptureSettings(page);

  const card = page.getByRole('region', { name: 'Camera check' });
  const nav = page.getByRole('navigation', { name: 'Settings sections' });

  // Hold start after native reservation (waiting on permission/hardware open).
  await page.evaluate(() =>
    window.cameraCheckTest!.holdNextStart({ afterReservation: true }),
  );
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'starting');

  // Switch Settings section (hidden={...} does NOT unmount CameraCheck).
  await nav.getByRole('link', { name: 'Privacy & setup', exact: true }).click();
  await expect(card).toBeHidden();

  // Release the held start after hiding: native must observe cancellation and
  // settle to Off without ever publishing a frame.
  await page.evaluate(() => window.cameraCheckTest!.releaseHeldStart());
  await expect
    .poll(() => page.evaluate(() => window.cameraCheckTest!.snapshot().state))
    .toBe('off');

  // Return to Capture & prompts and start a fresh preview.
  await nav
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  await expect(card).toBeVisible();
  await expect(card).toHaveAttribute('data-camera-state', 'off');
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  const freshSnap = await page.evaluate(() =>
    window.cameraCheckTest!.snapshot(),
  );

  // Re-emitting a stale lower-revision snapshot or wrong controllerId must be ignored.
  await page.evaluate(
    (snap) =>
      window.cameraCheckTest!.emitRawSnapshot({
        ...snap,
        revision: snap.revision - 1,
        state: 'off',
        previewId: null,
      }),
    freshSnap,
  );
  await page.evaluate(
    (snap) =>
      window.cameraCheckTest!.emitRawSnapshot({
        ...snap,
        controllerId: snap.controllerId + 99,
        revision: snap.revision + 10,
        state: 'off',
        previewId: null,
      }),
    freshSnap,
  );
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(
    card.getByAltText('Mirrored local camera preview'),
  ).toBeVisible();
});

test('hidden document with held frame reply and failed Stop halts pull/heartbeat loops and never republishes a cleared frame', async ({
  page,
}) => {
  await openCameraApp(page);
  await openCaptureSettings(page);

  const card = page.getByRole('region', { name: 'Camera check' });
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  const img = card.getByAltText('Mirrored local camera preview');
  await expect(img).toBeVisible();

  // Hold the next frame pull AND make Stop fail so native stays `previewing`
  // while the document becomes hidden.
  const pullsBeforeHold = await page.evaluate(() => {
    const count = window
      .cameraCheckTest!.calls()
      .filter((c) => c.cmd === 'camera_check_frame').length;
    window.cameraCheckTest!.holdNextFrame();
    window.cameraCheckTest!.failNextStop('Transient stop failure.');
    return count;
  });

  // Wait until the held frame pull is actually in flight.
  await expect
    .poll(async () => {
      const pulls = await page.evaluate(() =>
        window
          .cameraCheckTest!.calls()
          .filter((c) => c.cmd === 'camera_check_frame'),
      );
      return pulls.length;
    })
    .toBeGreaterThan(pullsBeforeHold);

  // Simulate OS/window hiding the document (visibilityState = 'hidden').
  await page.evaluate(() => {
    Object.defineProperty(document, 'visibilityState', {
      configurable: true,
      get: () => 'hidden',
    });
    document.dispatchEvent(new Event('visibilitychange'));
  });

  // Frame must clear immediately on document hide.
  await expect(img).toHaveCount(0);

  // Record call counts after document hide, then release the held frame reply.
  await page.evaluate(() => window.cameraCheckTest!.clearCalls());
  await page.evaluate(() => window.cameraCheckTest!.releaseHeldFrame());

  // Wait longer than both pull (70ms) and heartbeat (2500ms) intervals to
  // prove neither loop fires while the document is hidden.
  await page.waitForTimeout(2700);

  // The held frame reply must NOT republish an image while document is hidden.
  await expect(img).toHaveCount(0);

  // Zero subsequent pulls or heartbeats may run while document is hidden,
  // even though Stop failed and native snapshot remained `previewing`.
  const callsAfterHide = await page.evaluate(() =>
    window.cameraCheckTest!.calls(),
  );
  expect(callsAfterHide.filter((c) => c.cmd === 'camera_check_frame')).toEqual(
    [],
  );
  expect(
    callsAfterHide.filter((c) => c.cmd === 'camera_check_heartbeat'),
  ).toEqual([]);

  // Reopen the document (visibilityState = 'visible') before native's lease
  // expires: the retired preview identity must NOT resume pulls, frames, or
  // heartbeats without a new explicit Check camera, while honestly keeping
  // native's unconfirmed `previewing` state (never `off`).
  const retiredPreviewId = await page.evaluate(
    () => window.cameraCheckTest!.snapshot().previewId,
  );
  await page.evaluate(() => {
    window.cameraCheckTest!.clearCalls();
    Object.defineProperty(document, 'visibilityState', {
      configurable: true,
      get: () => 'visible',
    });
    document.dispatchEvent(new Event('visibilitychange'));
  });
  await page.waitForTimeout(2700);

  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(img).toHaveCount(0);
  const callsAfterDocReopen = await page.evaluate(() =>
    window.cameraCheckTest!.calls(),
  );
  expect(
    callsAfterDocReopen.filter((c) => c.cmd === 'camera_check_frame'),
  ).toEqual([]);
  expect(
    callsAfterDocReopen.filter((c) => c.cmd === 'camera_check_heartbeat'),
  ).toEqual([]);

  // Switching away from Capture & prompts (with Stop still failing) and back
  // must likewise keep the retired identity halted without frames or renewals.
  await page.evaluate(() => {
    window.cameraCheckTest!.failNextStop('Still busy.');
    window.cameraCheckTest!.clearCalls();
  });
  const nav = page.getByRole('navigation', { name: 'Settings sections' });
  await nav.getByRole('link', { name: 'Privacy & setup', exact: true }).click();
  await nav
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();

  await page.waitForTimeout(2700);

  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(img).toHaveCount(0);
  const callsAfterTabReopen = await page.evaluate(() =>
    window.cameraCheckTest!.calls(),
  );
  expect(
    callsAfterTabReopen.filter((c) => c.cmd === 'camera_check_frame'),
  ).toEqual([]);
  expect(
    callsAfterTabReopen.filter((c) => c.cmd === 'camera_check_heartbeat'),
  ).toEqual([]);

  // User can explicitly stop the retired preview and start a brand-new preview.
  await card.getByRole('button', { name: 'Stop camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'off');
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  const nextPreviewId = await page.evaluate(
    () => window.cameraCheckTest!.snapshot().previewId,
  );
  expect(nextPreviewId).not.toBe(retiredPreviewId);
  await expect(img).toBeVisible();
});

test('navigating via sidebar to Notebook unmounts Settings and never adopts an unstopped preview or held switch on remount', async ({
  page,
}) => {
  await openCameraApp(page);
  await openCaptureSettings(page);

  const card = page.getByRole('region', { name: 'Camera check' });
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(
    card.getByAltText('Mirrored local camera preview'),
  ).toBeVisible();

  const previewBeforeUnmount = await page.evaluate(
    () => window.cameraCheckTest!.snapshot().previewId,
  );

  // Fail the unmount Stop, then navigate via the sidebar to Notebook (which
  // fully unmounts Settings / CameraCheck).
  await page.evaluate(() => {
    window.cameraCheckTest!.failNextStop('Stop failed on unmount.');
    window.cameraCheckTest!.clearCalls();
  });
  await page.getByRole('button', { name: 'Notebook', exact: true }).click();
  await expect(card).toHaveCount(0);

  // Reopen Settings → Capture & prompts (fresh mount): passive snapshot still
  // reports the native `previewing` preview, which must NOT be adopted for
  // frame pulls or lease heartbeats without a new explicit Check camera.
  await page.evaluate(() => window.cameraCheckTest!.clearCalls());
  await openCaptureSettings(page);

  await expect(card).toBeVisible();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(card.getByAltText('Mirrored local camera preview')).toHaveCount(
    0,
  );
  await expect(card).toContainText('Preview paused');

  await page.waitForTimeout(2700);
  const callsAfterRemount = await page.evaluate(() =>
    window.cameraCheckTest!.calls(),
  );
  expect(
    callsAfterRemount.filter((c) => c.cmd === 'camera_check_frame'),
  ).toEqual([]);
  expect(
    callsAfterRemount.filter((c) => c.cmd === 'camera_check_heartbeat'),
  ).toEqual([]);

  // Scoped Stop retry succeeds and releases the unowned preview to Off.
  await card.getByRole('button', { name: 'Stop camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'off');

  // Explicit Check camera starts a fresh preview, then a held device-switch
  // during sidebar unmount with failed Stop must likewise not be adopted on
  // remount.
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  const secondPreviewId = await page.evaluate(
    () => window.cameraCheckTest!.snapshot().previewId,
  );
  expect(secondPreviewId).not.toBe(previewBeforeUnmount);

  await page.evaluate(() => {
    window.cameraCheckTest!.holdNextSelect({ afterReservation: true });
    window.cameraCheckTest!.failNextStop('Stop failed during held switch.');
  });
  await card.getByLabel('Camera', { exact: true }).selectOption('cam-2');
  await expect
    .poll(() =>
      page.evaluate(() => window.cameraCheckTest!.snapshot().selectedDeviceId),
    )
    .toBe('cam-2');

  // Unmount via sidebar Meetings navigation while switch is held & first stop fails.
  await page.getByRole('button', { name: 'Meetings', exact: true }).click();
  await expect(card).toHaveCount(0);

  // Release held switch, return to Settings: must not adopt or pull frames.
  await page.evaluate(() => window.cameraCheckTest!.releaseHeldSelect());
  await page.evaluate(() => window.cameraCheckTest!.clearCalls());
  await openCaptureSettings(page);
  await expect(card).toBeVisible();
  await expect(card.getByAltText('Mirrored local camera preview')).toHaveCount(
    0,
  );
  await page.waitForTimeout(300);
  const callsAfterHeldUnmount = await page.evaluate(() =>
    window.cameraCheckTest!.calls(),
  );
  expect(
    callsAfterHeldUnmount.filter((c) => c.cmd === 'camera_check_frame'),
  ).toEqual([]);
  expect(
    callsAfterHeldUnmount.filter((c) => c.cmd === 'camera_check_heartbeat'),
  ).toEqual([]);
});

test('explicit Stop without hide during held start or held switch never lets stale reply reauthorize or overwrite a newer preview', async ({
  page,
}) => {
  await openCameraApp(page);
  await openCaptureSettings(page);

  const card = page.getByRole('region', { name: 'Camera check' });
  const img = card.getByAltText('Mirrored local camera preview');

  // --- 1A. Held start + explicit Stop FAILS (no hide) -> releasing start must NOT reauthorize ---
  await page.evaluate(() => {
    window.cameraCheckTest!.holdNextStart({ afterReservation: true });
  });
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'starting');

  await page.evaluate(() => {
    window.cameraCheckTest!.failNextStop('Stop failed while starting.');
    window.cameraCheckTest!.clearCalls();
  });
  await card.getByRole('button', { name: 'Stop camera', exact: true }).click();
  await expect(card.getByRole('status').first()).toHaveText(
    'Camera may still be active',
  );

  // Release held start: native finishes to previewing (because stop failed),
  // but UI owner was explicitly revoked so it must NOT reauthorize or pull frames.
  await page.evaluate(() => window.cameraCheckTest!.releaseHeldStart());
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(card.getByRole('status').first()).toHaveText(
    'Camera may still be active',
  );
  await page.waitForTimeout(300);
  await expect(img).toHaveCount(0);
  const callsAfterFailedStartStop = await page.evaluate(() =>
    window.cameraCheckTest!.calls(),
  );
  expect(
    callsAfterFailedStartStop.filter((c) => c.cmd === 'camera_check_frame'),
  ).toEqual([]);
  expect(
    callsAfterFailedStartStop.filter((c) => c.cmd === 'camera_check_heartbeat'),
  ).toEqual([]);

  // Cleanly stop A now.
  await card.getByRole('button', { name: 'Stop camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'off');

  // --- 1B. Held start A + explicit Stop SUCCEEDS + explicit start B -> releasing stale A must NOT overwrite B ---
  await page.evaluate(() => {
    window.cameraCheckTest!.holdNextStart({ afterReservation: true });
  });
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'starting');

  await card.getByRole('button', { name: 'Stop camera', exact: true }).click();
  await expect
    .poll(() => page.evaluate(() => window.cameraCheckTest!.snapshot().state))
    .toBe('off');

  // Start B explicitly while A's IPC reply is still held.
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(img).toBeVisible();
  const snapB1 = await page.evaluate(() => window.cameraCheckTest!.snapshot());

  // Release stale start A reply: must NOT overwrite owner B or pause B.
  await page.evaluate(() => window.cameraCheckTest!.releaseHeldStart());
  await page.waitForTimeout(200);
  expect(
    await page.evaluate(() => window.cameraCheckTest!.snapshot().previewId),
  ).toBe(snapB1.previewId);
  await expect(card.getByRole('status').first()).toHaveText(
    'Previewing locally',
  );
  await expect(img).toBeVisible();

  // --- 2A. Held switch + explicit Stop FAILS (no hide) -> releasing switch must NOT reauthorize ---
  await page.evaluate(() => {
    window.cameraCheckTest!.holdNextSelect({ afterReservation: true });
  });
  await card.getByLabel('Camera', { exact: true }).selectOption('cam-2');
  await expect
    .poll(() =>
      page.evaluate(() => window.cameraCheckTest!.snapshot().selectedDeviceId),
    )
    .toBe('cam-2');

  await page.evaluate(() => {
    window.cameraCheckTest!.failNextStop('Stop failed on active.');
    window.cameraCheckTest!.failNextStop('Stop failed on switch.');
    window.cameraCheckTest!.clearCalls();
  });
  await card.getByRole('button', { name: 'Stop camera', exact: true }).click();
  await page.evaluate(() => window.cameraCheckTest!.releaseHeldSelect());
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(card.getByRole('status').first()).toHaveText(
    'Camera may still be active',
  );
  await page.waitForTimeout(300);
  await expect(img).toHaveCount(0);
  const callsAfterFailedSwitchStop = await page.evaluate(() =>
    window.cameraCheckTest!.calls(),
  );
  expect(
    callsAfterFailedSwitchStop.filter((c) => c.cmd === 'camera_check_frame'),
  ).toEqual([]);
  expect(
    callsAfterFailedSwitchStop.filter(
      (c) => c.cmd === 'camera_check_heartbeat',
    ),
  ).toEqual([]);

  // Cleanly stop before 2B.
  await card.getByRole('button', { name: 'Stop camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'off');

  // --- 2B. Held switch A + explicit Stop SUCCEEDS + explicit start B -> releasing stale switch must NOT overwrite B ---
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');

  await page.evaluate(() => {
    window.cameraCheckTest!.holdNextSelect({ afterReservation: true });
  });
  await card.getByLabel('Camera', { exact: true }).selectOption('cam-2');
  await expect
    .poll(() =>
      page.evaluate(() => window.cameraCheckTest!.snapshot().selectedDeviceId),
    )
    .toBe('cam-2');

  await card.getByRole('button', { name: 'Stop camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'off');

  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  await expect(img).toBeVisible();
  const snapB2 = await page.evaluate(() => window.cameraCheckTest!.snapshot());

  // Release stale switch reply: must NOT overwrite owner B or pause B.
  await page.evaluate(() => window.cameraCheckTest!.releaseHeldSelect());
  await page.waitForTimeout(200);
  expect(
    await page.evaluate(() => window.cameraCheckTest!.snapshot().previewId),
  ).toBe(snapB2.previewId);
  await expect(card.getByRole('status').first()).toHaveText(
    'Previewing locally',
  );
  await expect(img).toBeVisible();
});

test('held device-switch before and after reservation cancels cleanly on hide without resurrecting or stopping a later preview', async ({
  page,
}) => {
  await openCameraApp(page);
  await openCaptureSettings(page);

  const card = page.getByRole('region', { name: 'Camera check' });
  const nav = page.getByRole('navigation', { name: 'Settings sections' });

  // --- Sub-case A: switch held BEFORE native reservation ---
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  const select = card.getByLabel('Camera', { exact: true });
  await expect(select).toHaveValue('cam-1');

  await page.evaluate(() => {
    window.cameraCheckTest!.clearCalls();
    window.cameraCheckTest!.holdNextSelect({ afterReservation: false });
  });
  await select.selectOption('cam-2');

  // Hide Settings tab while switch is still held before reservation.
  await nav.getByRole('link', { name: 'Privacy & setup', exact: true }).click();
  await expect
    .poll(() => page.evaluate(() => window.cameraCheckTest!.snapshot().state))
    .toBe('off');

  // Verify stop calls never mixed old previewId with the new switch requestId.
  const callsBeforeReopenA = await page.evaluate(() =>
    window.cameraCheckTest!.calls(),
  );
  const selectCallA = callsBeforeReopenA.find(
    (c) => c.cmd === 'camera_check_select_device',
  );
  const stopCallsA = callsBeforeReopenA.filter(
    (c) => c.cmd === 'camera_check_stop',
  );
  expect(selectCallA).toBeTruthy();
  const switchNonceA = selectCallA!.args.requestId;
  const oldPreviewIdA = selectCallA!.args.previewId;
  expect(
    stopCallsA.some(
      (c) =>
        c.args.requestId === switchNonceA && c.args.previewId === undefined,
    ),
  ).toBe(true);
  expect(
    stopCallsA.some(
      (c) =>
        c.args.previewId === oldPreviewIdA && c.args.requestId === switchNonceA,
    ),
  ).toBe(false);

  // Reopen Capture & prompts, start a NEW preview, then release the old held switch.
  await nav
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  const newSnapA = await page.evaluate(() =>
    window.cameraCheckTest!.snapshot(),
  );

  await page.evaluate(() => window.cameraCheckTest!.releaseHeldSelect());
  await page.waitForTimeout(100);

  // New preview must remain active on cam-1, untouched by the old switch.
  const afterReleaseA = await page.evaluate(() =>
    window.cameraCheckTest!.snapshot(),
  );
  expect(afterReleaseA.state).toBe('previewing');
  expect(afterReleaseA.previewId).toBe(newSnapA.previewId);
  expect(afterReleaseA.selectedDeviceId).toBe('cam-1');

  // --- Sub-case B: switch held AFTER native reservation ---
  // Native already moved to cam-1-X / req-switch while JS snapshot still holds
  // the previous previewId/requestId.
  await page.evaluate(() => {
    window.cameraCheckTest!.clearCalls();
    window.cameraCheckTest!.holdNextSelect({ afterReservation: true });
  });
  await card.getByLabel('Camera', { exact: true }).selectOption('cam-2');

  // Confirm native already reserved the new switch generation while reply is held.
  await expect
    .poll(() =>
      page.evaluate(() => window.cameraCheckTest!.snapshot().selectedDeviceId),
    )
    .toBe('cam-2');

  // Hide Settings tab before the select reply returns.
  await nav.getByRole('link', { name: 'Privacy & setup', exact: true }).click();

  // Native MUST have received a scoped stop matching the new switch nonce and
  // retired the reserved switch cleanly to off without waiting on the delayed
  // select IPC reply.
  await expect
    .poll(() => page.evaluate(() => window.cameraCheckTest!.snapshot().state))
    .toBe('off');

  // Reopen and start a fresh preview BEFORE the old switch reply even arrives!
  await nav
    .getByRole('link', { name: 'Capture & prompts', exact: true })
    .click();
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  const freshSnapB = await page.evaluate(() =>
    window.cameraCheckTest!.snapshot(),
  );

  // Now release the stale held switch IPC reply: it must NOT resurrect cam-2
  // and must NOT stop the newly opened preview.
  await page.evaluate(() => window.cameraCheckTest!.releaseHeldSelect());
  await page.waitForTimeout(120);

  const afterReleaseB = await page.evaluate(() =>
    window.cameraCheckTest!.snapshot(),
  );
  expect(afterReleaseB.state).toBe('previewing');
  expect(afterReleaseB.previewId).toBe(freshSnapB.previewId);
  expect(afterReleaseB.selectedDeviceId).toBe('cam-1');
  await expect(
    card.getByAltText('Mirrored local camera preview'),
  ).toBeVisible();
});

test('rejects oversized or mismatched pulled frames and surfaces denied, missing, pre-call busy, disconnected, and unavailable states honestly', async ({
  page,
}) => {
  // 1. Oversized frame (> 64 KiB JPEG / > 640x480) is dropped; valid frame renders.
  await openCameraApp(page);
  await openCaptureSettings(page);
  const card = page.getByRole('region', { name: 'Camera check' });

  await page.evaluate(() => {
    window.cameraCheckTest!.setNextFrameOverride({
      previewId: 'cam-7-1',
      seq: 1,
      width: 1280,
      height: 720,
      mime: 'image/jpeg',
      jpegBytes: 70_000,
      dataUrl: `data:image/jpeg;base64,${'A'.repeat(92_000)}`,
    });
  });
  await card.getByRole('button', { name: 'Check camera', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'previewing');
  // Second pull returns valid 320x240 synthetic frame.
  const img = card.getByAltText('Mirrored local camera preview');
  await expect(img).toBeVisible();
  await expect(img).toHaveAttribute('width', '320');
  await expect(img).toHaveAttribute('height', '240');

  // Mid-preview disconnect transitions cleanly to disconnected.
  await page.evaluate(() => window.cameraCheckTest!.emitDisconnect());
  await expect(card).toHaveAttribute('data-camera-state', 'disconnected');
  await expect(card.getByRole('alert')).toContainText('Camera disconnected');

  // 2. Pre-call-only busy refusal during live session.
  await page.evaluate(() => window.cameraCheckTest!.setMode('busy-live'));
  await card.getByRole('button', { name: 'Try again', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'busy');
  await expect(card.getByRole('alert')).toContainText(
    'Stop the active live session before starting camera preview.',
  );

  // 3. Denied state offers Open Camera privacy settings.
  await page.evaluate(() => window.cameraCheckTest!.setMode('denied'));
  await card.getByRole('button', { name: 'Try again', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'denied');
  await expect(card.getByRole('alert')).toContainText(
    'Camera access was denied',
  );
  await card
    .getByRole('button', { name: 'Open Camera privacy settings', exact: true })
    .click();
  expect(
    await page.evaluate(() => window.cameraCheckTest!.openSettingsCalls()),
  ).toBe(1);

  // 4. Missing camera state.
  await page.evaluate(() => window.cameraCheckTest!.setMode('missing'));
  await card.getByRole('button', { name: 'Try again', exact: true }).click();
  await expect(card).toHaveAttribute('data-camera-state', 'missing');
  await expect(card.getByRole('alert')).toContainText('No camera detected');

  // 5. Non-macOS / unavailable build state stays honest with disabled button.
  await openCameraApp(
    page,
    {
      mode: 'unavailable',
      unavailableReason: 'Local camera preview is available on macOS only.',
    },
    'platform=windows',
  );
  await openCaptureSettings(page);
  const winCard = page.getByRole('region', { name: 'Camera check' });
  await expect(winCard).toHaveAttribute('data-camera-state', 'unavailable');
  await expect(
    winCard.getByRole('button', { name: 'Check camera', exact: true }),
  ).toBeDisabled();
  await expect(winCard).toContainText(
    'Local camera preview is available on macOS only.',
  );
  await expect(winCard).toContainText(
    'Camera check is not available on Windows yet',
  );

  // 6. On macOS, a status read that fails never blames the build and says
  // how to retry.
  await openCameraApp(page, { unregistered: true });
  await openCaptureSettings(page);
  const macCard = page.getByRole('region', { name: 'Camera check' });
  await expect(macCard).toContainText(
    'Camera check is not available right now',
  );
  await expect(macCard).toContainText(
    'TalkQTE could not open camera preview. Leave Settings and open it again to retry. No camera permission has been requested.',
  );
  await expect(macCard).not.toContainText(/\bbuild\b/i);
  await expect(
    macCard.getByRole('button', { name: 'Check camera', exact: true }),
  ).toBeDisabled();
});

test('Settings polish preserves all section nav links and deep links and passes axe-core with zero overflow at 1280px and 390px', async ({
  page,
}) => {
  await openCameraApp(page);

  for (const viewport of [
    { width: 1280, height: 900 },
    { width: 390, height: 844 },
  ]) {
    await page.setViewportSize(viewport);
    await openCaptureSettings(page);

    const nav = page.getByRole('navigation', { name: 'Settings sections' });
    await expect(nav.getByRole('link')).toHaveCount(6);
    for (const label of [
      'Providers & keys',
      'Cues & companion',
      'Capture & prompts',
      'Meetings & storage',
      'Integrations',
      'Privacy & setup',
    ]) {
      await expect(
        nav.getByRole('link', { name: label, exact: true }),
      ).toBeVisible();
    }

    const card = page.getByRole('region', { name: 'Camera check' });
    await expect(card).toBeVisible();

    // Preserved deep-link anchors remain present inside Capture & prompts.
    await expect(page.locator('#settings-capture')).toBeVisible();
    await expect(page.locator('#calendar-agenda-setting')).toBeVisible();
    await expect(page.locator('#direct-calendars-heading')).toBeVisible();

    const overflow = await page.evaluate(
      () =>
        document.documentElement.scrollWidth -
        document.documentElement.clientWidth,
    );
    expect(overflow, `overflow at ${viewport.width}px`).toBe(0);
    expect(
      await axeViolations(page),
      `axe violations at ${viewport.width}px`,
    ).toEqual([]);
  }
});
