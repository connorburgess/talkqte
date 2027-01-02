# First-run onboarding and provider keys

23 November 2026. This note records the four-step onboarding flow (`src/components/Onboarding.tsx`) and how it shares the single provider-keys surface (`src/components/ProviderKeys.tsx`, `src/lib/providerKeys.ts`) with **Settings → Your API keys**.

## Backend interface and availability

`src/lib/providerKeys.ts` calls the main-window Tauri commands from PR #408 and PR #411:

- `provider_keys_status()` — reads `{ deepgram, elevenlabs?, anthropic, openai, gemini, anyMissing, store? }`, where each key is `{ state: 'notSet' | 'set' | 'rejected' | 'unreadable', verified: boolean }`. `anyMissing` is true when no transcription key is set or no cue provider key is set (an `unreadable` key is not treated as missing).
- `set_provider_key({ provider, key })` — checks key shape in Rust and stores or replaces the key in the macOS Keychain; sends nothing to the provider.
- `test_provider_key({ provider })` — makes one read-only request with the stored key; passing checks set `verified: true` (`Saved · checked`), refusals set `state: 'rejected'`.
- `remove_provider_key({ provider })` — deletes the stored key from the Keychain.
- Event `provider-keys:changed` — keeps **Settings → Your API keys** and onboarding step 2 in sync after any change.
- `cue_usage()` — reads `{ provider, model, requests, requestCap, spentMicroUsd, customModel }` (no fixed spend cap) (or `null` before a session uses a cue provider) for the Settings usage status line.

If the desktop key commands are unavailable (rejecting as unknown or returning an invalid payload), onboarding never opens automatically, **Settings → Your API keys** shows `"Your keys could not be read. Try again later."`, and `"Set up TalkQTE again"` is hidden. In browser preview (`!bridge.desktop`), `src/lib/providerKeys.ts` runs its in-memory fake and onboarding does not auto-open.

In Playwright tests, `tests/fixtures/native-provider-keys.ts` is the single native provider-key fixture used by `tests/fixtures/native-microphone.ts`. It defaults to both keys `notSet` on `/` and accepts `?keys=set`, `?keys=unreadable`, `?keys=unreadable-one`, and `?keys=unavailable` to exercise every initial Keychain state.

## What the flow does

On desktop, onboarding opens automatically inside the notebook window (in place of the notebook body) once per launch only when all of the following hold:

- key commands are available (`provider_keys_status()` returns a valid status),
- all five provider keys (`deepgram`, `elevenlabs`, `anthropic`, `openai`, `gemini`) are `notSet` (if any key is `set`, `rejected`, or `unreadable`, onboarding does not auto-open),
- live transcription is unavailable (`live_status` reports `available: false`), so a development or lab launch that already has its own credentials stays on the notebook,
- setup has not been skipped or finished in this launch, and
- no live session is preparing, running, or active.

The four steps:

1. **Step 1 of 4 — What TalkQTE does:** One line on the quiet source-backed cue beside a live call (the chip says alpha), shows a non-interactive **Fictional example** cue that quotes the line it came from, and presents **Two ways to use TalkQTE** (**Free**, with your own keys, active; **Pro**, pay as you go per meeting hour with no keys, shown as Planned and not selectable). Neither card names a provider.
2. **Step 2 of 4 — Your keys:** Reuses `ProviderKeysRows` from `src/components/ProviderKeys.tsx`, marking the person's actually selected transcription provider (Deepgram or ElevenLabs) and cue provider (Anthropic, OpenAI, or Gemini) as **Selected**, adding plain text naming each provider's dashboard (zero external fetches from the app). Its lead names those selected providers, a live status line lists every selected key that is missing or was refused at once, and on macOS with Keychain it notes that macOS may show a Keychain permission prompt when saving or reading a key. Behaviour, accessible names, validation, password clearing, non-echoing, `Save key`, `Test key`, `Remove key…` and its question, and `provider-keys:changed` updates are identical to **Settings → Your API keys**.
3. **Step 3 of 4 — macOS permissions:** Informational only. Covers **Microphone**, **System Audio Recording Only**, and **Keychain access** (noting that macOS may show a Keychain permission prompt when saving or reading provider keys); nothing is requested or captured on this screen. Windows and Linux show their own platform-appropriate Step 3 without macOS Keychain copy.
4. **Step 4 of 4 — Start a first session:** One line naming the selected transcription and cue services (Deepgram or ElevenLabs, and Anthropic, OpenAI, or Gemini), then Start, Pause or Turn off cues, and Stop; what each service receives opens from **What is sent**. Ends with **Go to the notebook** and **Start live session**. While a session cannot start (keys missing, refused, or unreadable), the chip reads **Not ready**, a **Not ready to start** card names both selected keys at once when each is missing or was refused (otherwise the app's own reason), and **Add keys in Step 2** returns to the keys.

Every step uses a static `Step N of 4` label (no animated progress bar), moves focus programmatically to the step heading (`h2`), offers **Skip setup**, **Back**, and **Next**, opens a focus-trapped **Skip setup for now?** confirmation dialog on `Escape`, and disables all transitions under `prefers-reduced-motion: reduce`. Users can always reopen onboarding from **Settings → Setup walkthrough → Set up TalkQTE again** (under **Privacy & setup**) when key commands are available.

## What is sent over the network

Nothing is sent during onboarding except a key test, and only when the person explicitly presses **Test key**. No external dashboard links are fetched, no permissions are requested during onboarding, and **Settings → Your API keys** labels the per-session cue usage line explicitly as an estimate rather than a bill.

## Checks

Browser checks in `tests/onboarding-keys.spec.ts` run in Chromium and WebKit against the fictional test fixture, covering unavailable key commands, automatic first-run launch, no automatic launch when live transcription is already available, `unreadable` Keychain state not auto-opening, step navigation, heading focus, `Escape` confirmation, key shape rejection messages, password clearing and non-echoing, saved masked display + checkmark badges + `Replace key` / `Cancel`, `Test key` → `Checking…` → `Rejected` → `Replace` → `Saved · checked`, unreachable error messages, `Remove key…` and its question, `provider-keys:changed` sync, Step 4 `Start live session` enabling immediately after saving keys in Step 2, Settings re-entry, keyboard-only operation, `390px` narrow layout without overflow, and reduced motion. `tests/first-run-journey.spec.ts` walks the whole path from a fresh profile at 1320 px and 390 px: blank and wrong-shaped keys, the **Not ready** Step 4, saving both keys, starting a fictional live session from setup and stopping it from the notebook, with no off-origin request. `tests/provider-keys.spec.ts` and `tests/keep-meeting.spec.ts` cover **Your API keys** and the export dialog's saved-meeting controls unchanged.
