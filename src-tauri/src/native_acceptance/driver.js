// Debug host only. Nothing runs until an operator chooses a fixture action.
// No external modules, requests, paths, credentials or arbitrary text inputs.
(() => {
  const invoke = (name, args = {}) =>
    window.__TAURI_INTERNALS__.invoke(name, args);
  const check = (condition, message) => {
    if (!condition) throw new Error(message);
  };
  let feeding;
  let seeded;
  let busy = false;
  const steps = {
    async seedKnownTurn() {
      await invoke('native_fixture_step', { mode: 'seedKnownTurn' });
      const evidence = await invoke('native_fixture_observe');
      const seed = evidence.receiptMode.seed;
      check(seed?.phase === 'Ready', 'seed did not publish Ready');
      check(!seed.workerRetained, 'seed worker still retained');
      check(seed.outcome?.log.meetingId, 'seed meeting identity missing');
      seeded = { receipt: evidence.fixtureId, id: seed.outcome.log.meetingId };
      report(evidence);
    },
    async baseline() {
      await invoke('start_live_session', {
        title: 'Fictional Orchard planning',
      });
      const state = await invoke('snapshot');
      check(
        state.overlayEnabled === true,
        'new live session did not enable dock',
      );
      check(
        state.cuesPaused === false,
        'new live session did not reset cue pause',
      );
      await invoke('update_notes', {
        notes: 'Synthetic checklist: inspect the fictional east gate.',
      });
      await invoke('native_fixture_step');
    },
    async feed() {
      if (feeding) {
        clearInterval(feeding);
        feeding = undefined;
        return;
      }
      // Feed fixture chunks on real wall time. The production five-second
      // recorder checkpoint interval is unchanged; no shortened test clock.
      feeding = setInterval(
        () => invoke('native_fixture_step').catch(report),
        500,
      );
    },
    async checkpointFault() {
      await invoke('native_fixture_fault', { phase: 'checkpoint' });
      if (!feeding) await steps.feed();
    },
    async finalFault() {
      await invoke('native_fixture_fault', { phase: 'final' });
    },
    async hidePause() {
      await invoke('set_overlay', { enabled: false });
      await invoke('set_live_cues_paused', { paused: true });
      const state = await invoke('snapshot');
      check(
        !state.overlayEnabled && state.cuesPaused,
        'current-session controls not retained',
      );
    },
    async approveFictional() {
      const status = await invoke('processing_snapshot');
      const expected = {
        session: status.session,
        scopeRevision: status.scopeRevision,
      };
      const review = await invoke('review_processing_scope', {
        expected,
        scope: { conversation: 'newSpeechOnly', notes: [] },
      });
      await invoke('approve_processing_scope', { id: review.id });
    },
    async withdraw() {
      const status = await invoke('processing_snapshot');
      await invoke('revoke_processing', {
        expected: {
          session: status.session,
          scopeRevision: status.scopeRevision,
        },
      });
      await invoke('set_overlay', { enabled: true });
      await invoke('set_live_cues_paused', { paused: false });
      const evidence = await invoke('native_fixture_observe');
      check(!evidence.permission, 'show/unpause restored withdrawn processing');
    },
    async stopAsk() {
      if (feeding) await steps.feed();
      await invoke('stop_live_session');
      const status = await invoke('meeting_history_status');
      report(status);
    },
    async endAndSave() {
      if (feeding) await steps.feed();
      const status = await invoke('processing_snapshot');
      await invoke('stop_capture', { target: status.stopTarget, save: true });
    },
    async keepFromPrompt() {
      const status = await invoke('meeting_history_status');
      await invoke('respond_to_end_prompt', {
        session: status.session,
        action: 'keep',
      });
    },
    async resume() {
      await invoke('resume_live_session');
      const state = await invoke('snapshot');
      check(
        state.overlayEnabled && !state.cuesPaused,
        'resume did not reset dock/cue pause',
      );
      check(
        !(await invoke('native_fixture_observe')).permission,
        'resume restored withdrawn grant',
      );
      await invoke('native_fixture_step');
    },
    async reopen() {
      const listing = await invoke('kept_meetings', { query: null });
      check(listing.meetings.length > 0, 'no synthetic meeting saved');
      if (seeded) {
        const evidence = await invoke('native_fixture_observe');
        check(evidence.fixtureId === seeded.receipt, 'seed receipt changed');
        check(
          listing.meetings.some((m) => m.id === seeded.id),
          'seed meeting missing',
        );
      }
      const id = seeded?.id ?? listing.meetings[0].id;
      const meeting = await invoke('open_kept_meeting', { id });
      check(
        meeting.notes.includes('Synthetic checklist'),
        'fixture notes missing',
      );
      const parts = await invoke('kept_meeting_audio_parts', { id });
      if (seeded) {
        check(meeting.sources === 'both', 'seed source selection changed');
        check(
          meeting.transcript.length === 2,
          'seed segment inventory changed',
        );
        check(
          meeting.transcript[0].atMs === 10000 &&
            meeting.transcript[0].endMs === 20000,
          'first saved segment timing changed',
        );
        check(
          meeting.transcript[1].atMs === 20000 &&
            meeting.transcript[1].endMs === 28000,
          'final saved segment timing changed',
        );
        check(
          parts.length === 1 && parts[0].tracks.length === 2,
          'seed Both attachment missing',
        );
      }
      report({ meeting, parts, actualDecodedExtentVerified: false });
      // Open Meetings in the real notebook for playback/seek. This report is
      // not evidence that WebKit decoded/played or VoiceOver announced it.
    },
    async diagnosticFailure() {
      const listing = await invoke('kept_meetings', { query: null });
      check(listing.meetings.length > 0, 'keep a synthetic meeting first');
      const id = listing.meetings[0].id;
      await invoke('native_fixture_issue');
      const before = await invoke('meeting_history_status');
      check(
        before.cueOutcomeHistoryIssue === 'limit',
        'fixture issue did not reach real status',
      );
      await invoke('native_fixture_fault', { phase: 'primary', id });
      let rejected = false;
      try {
        await invoke('update_kept_session_meeting');
      } catch {
        rejected = true;
      }
      check(rejected, 'armed primary write unexpectedly succeeded');
      const after = await invoke('meeting_history_status');
      check(
        after.cueOutcomeHistoryIssue === before.cueOutcomeHistoryIssue,
        'failed primary write erased prior outcome',
      );
      await invoke('update_kept_session_meeting');
      check(
        !(await invoke('meeting_history_status')).cueOutcomeHistoryIssue,
        'complete write did not clear diagnostic issue',
      );
    },
    async denyExternal() {
      for (const command of [
        'live_status',
        'provider_keys_status',
        'start_microphone',
        'default_input_device_name',
        'camera_check_start',
        'connect_granola',
        'check_for_updates',
        'export_kept_meeting',
      ]) {
        let rejected = false;
        try {
          await invoke(command);
        } catch {
          rejected = true;
        }
        check(rejected, 'forbidden command accepted: ' + command);
      }
      report(
        'External command denial checks completed; no forbidden handler accepted.',
      );
    },
    async inspect() {
      report({
        native: await invoke('native_fixture_observe'),
        snapshot: await invoke('snapshot'),
        history: await invoke('meeting_history_status'),
      });
    },
  };
  let output;
  function report(value) {
    if (output)
      output.textContent =
        value instanceof Error ? value.message : JSON.stringify(value, null, 2);
    if (value instanceof Error && feeding) {
      clearInterval(feeding);
      feeding = undefined;
    }
  }
  function mount() {
    const panel = document.createElement('details');
    panel.open = true;
    panel.style.cssText =
      'position:fixed;right:12px;bottom:12px;z-index:2147483647;max-width:520px;max-height:55vh;overflow:auto;background:#fff;color:#111;padding:12px;border:2px solid #111';
    const title = document.createElement('summary');
    title.textContent = 'SYNTHETIC ACCEPTANCE — no capture/providers';
    panel.append(title);
    for (const [name, action] of Object.entries(steps)) {
      const button = document.createElement('button');
      button.textContent = name;
      button.addEventListener('click', async () => {
        if (busy) return;
        busy = true;
        try {
          await action();
        } catch (error) {
          report(error);
        } finally {
          busy = false;
        }
      });
      panel.append(button);
    }
    output = document.createElement('pre');
    panel.append(output);
    document.body.append(panel);
    report(
      'No action started. Choose seedKnownTurn FIRST on a fresh receipt for saved 10–28 playback, or baseline/inspect for existing live cases. These modes cannot be combined. Input duration is not decoded extent or audible acceptance.',
    );
  }
  if (document.readyState === 'loading')
    document.addEventListener('DOMContentLoaded', mount, { once: true });
  else mount();
})();
