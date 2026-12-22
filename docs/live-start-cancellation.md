# Live startup cancellation

A Stop request must prevent a delayed startup from opening capture, and queued speech must not restart cues after processing permission is revoked. [Notebook capture controls](notebook-capture-controls.md) describes **Cancel start** and **Stop** as the person sees them.

## Implemented boundary

`start_live_session` reserves one startup ticket before its blocking start step. Until 16 November 2026 that step verified and loaded the local speech model; on-device transcription has since been removed, and the step now only hands over the cloud transcription settings checked before it. It opens nothing: the [cloud stream](cloud-transcription.md) opens later, once the session's cue processing is approved: by Start itself in an ordinary build, by the review in a lab run. The blocking step owns that ticket until it exits. Stop cancels it; a step already in progress may finish, but its result cannot install a live engine or request capture. Another start is rejected until that step releases its reservation. Failure, panic and cancellation release ownership for an explicit retry.

After installing the live engine, microphone startup records its capture generation in that exact session before requesting permission. A stopped or replaced session rejects the reservation. Stop can therefore retire that generation while permission or device startup is pending; a late device response cannot revive it or stop a newer capture. The callback records ownership without holding the microphone mutex.

Explicit Stop, end-session and microphone-loss cleanup revoke cue-processing permission under the runtime lock before queued transcription drains.

## Dictation and the camera check

A person may be dictating or checking the camera when a session starts from the notebook, the companion, or automatically. A start first asks everything that can refuse it: the reviewed application, the meeting being resumed, any running or loading session, and the provider keys. Dictation and the camera check carry on through all of that, so a start refused there leaves them alone.

The start gate is held from the first of those checks to installation, and dictation and the camera check refuse to begin while it is. Once admitted, the start asks both to stop, then waits up to eight seconds in total for both devices, including a **Stop dictating** that is still sending its last audio. If either is still held after that, or the person cancels during the wait, the start fails and the gate is free again. Closing the device continues on its own. Until it is released, later starts, a new dictation and a new camera check are refused.

The last dictated words depend on where the start comes from:

- **Start or Resume in the notebook.** The notebook first asks the native side whether the start would be refused, which runs the same checks and changes nothing. If so, it shows the reason and dictation carries on. Otherwise it stops dictation, waits until the last words are in Notes or Focus and saved there, and only then starts. The native side checks everything again. If dictation has not finished within eight seconds, the notebook gives up and says so. **Cancel start** works throughout: the notebook remembers it, still saves the last words if dictation was already stopping, and does not send the start. Cancelled before that, dictation carries on.
- **Start in the companion, or an automatic start.** Dictation is aborted, and words not yet returned are lost, as before.

If another meeting is still opening, a notebook Start also waits for that. Just before it is sent, the notebook checks that the meeting or notes the person chose are still the ones shown ([while a meeting opens](prepared-meetings.md#while-a-meeting-opens)).

A new session after an ended prepared meeting still opens the free draft: words dictated into the ended meeting's text stay with that text.

### Known gaps

- Something can change between the notebook's question and the start itself: another session starts, or a key becomes unreadable. The start is then refused after dictation has ended. Its last words are saved. The camera check is only stopped by the start itself, so it carries on.
- A start that fails after it was admitted has already ended the camera check, and any dictation the notebook did not end first.
- **Cancel start** is unavailable for a moment after the start is sent, until the notebook's status shows that start. After a cancel, the notebook shows **Cancelling…** until the last words are saved, for up to eight seconds.
- A start while dictating reads each provider key from the Keychain twice: once for the question and once for the start. Keys are not kept in between.
- The companion and automatic starts discard a start's error, so nobody sees "Dictation is still stopping" there. The session does not start.
- If a microphone never finishes closing, dictation stays unavailable until it does or the app is quit.
- [Tests](../src-tauri/src/live_admission.rs) use fictional devices. No real microphone or camera handover has been timed.

## Headless acceptance

Seven fictional regression tests exercise the production runtime and microphone gates without loading a model, requesting permission, opening a device or contacting a service:

- Stop during a gated load prevents engine installation and blocks overlapping loads; a later explicit start succeeds.
- Cancellation before the worker starts skips its loader entirely.
- A failed or panicking loader releases ownership for retry.
- Foreign, cancelled and previous-session tickets cannot install or claim a new session's capture.
- Stop revokes processing and pending reviews before queued speech enters the transcript; manual notes remain, and the fictional evaluator receives no work.
- Stop between engine installation and microphone reservation rejects the permission path.
- Stop after generation registration retires that start; a late fictional stream is dropped without being played.

Run `cargo test --manifest-path src-tauri/Cargo.toml --locked` for these and the existing lifecycle tests. The tests above were written when the gated step loaded a model; they now exercise the same ticket around the cloud settings hand-over.

## Remaining acceptance

No real device was used. On macOS, dictate a fictional note, press **Start live session**, and confirm the last words are saved and the microphone passes to the session. Repeat with the camera check on instead. Then try each with a start that is refused, which must leave it running. Microphone permission, device release, app shutdown and cross-window operation also need a native check.
