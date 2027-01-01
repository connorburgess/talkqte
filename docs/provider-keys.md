# Provider keys

TalkQTE runs on the person's own provider accounts: a transcription key (your
**Deepgram** API key, the default, or your **ElevenLabs** API key) and an API
key for the chosen cue provider (`Anthropic`, `OpenAI`, or `Gemini`). This page
describes how the keys are stored and the commands the notebook uses. Live
sessions use the chosen transcription provider's key for
[transcription](cloud-transcription.md) and the selected cue provider's key for
[cues and the live list](own-key-cues.md). The transcription key is also used for
dictation. The cue provider's key also answers [Ask](live-questions.md) questions
and writes [meeting notes](meeting-notes.md), each only when the person sends it.

## In Settings

**Settings → Your API keys** (`src/components/ProviderKeys.tsx`) has one form
per provider (`deepgram`, `elevenlabs`, `anthropic`, `openai`, `gemini`): what
the key is for and how it is billed, its state (**Not set**, **Saved · not
checked yet**, **Saved · checked**, **Rejected by … Replace it with a new
key.**, **Could not be read from the Keychain**, or **Unavailable**), a
non-editable fixed-length masked display with **Replace key** (revealing the
password field with **Save key** and **Cancel**) when a key is saved, or the
password field directly when not set, rejected, or unreadable, plus **Test key**
and **Remove key…**. That one asks first, in place of the row's buttons: it names
the service, says what cannot be used until a key is added, and offers **Remove
key** and **Keep key**, with the focus on **Keep key**. Nothing is removed until
the answer, and a removal that fails leaves the key and the question in place.
First-run setup asks the same. Errors are the fixed messages below, announced as
alerts.
Below the key forms, the current session's cue requests and estimated spend are
shown as `"This session: 12 cue requests, about $0.03 (an estimate, not
your bill), model claude-haiku-5-5."` (no fixed spend cap) for built-in models, or
`"This session: 7 cue requests. Estimated spend unavailable for custom
model …."` when a custom model ID is used, read when Settings opens. Below the
usage line, Settings also holds **Transcription provider** (**Deepgram**,
default, or **ElevenLabs**), **Cue & notes provider** (`Anthropic`, `OpenAI`, or
`Gemini`), **Cue model** + **Custom cue model ID (optional)**, **Transcription
language**, and **Model for meeting notes** + **Custom meeting notes model ID
(optional)**. The browser preview keeps fictional keys in memory and cannot check
one.

![Settings with both keys not set, in the browser preview](assets/provider-keys-settings.png)

## Models and prices

All prices were checked against the providers' own pages on
**26 December 2026**. **No real OpenAI or Gemini request has confirmed these
models yet**: the requests are built from the documentation and checked offline.

US dollars per million tokens, standard rates:

| Model                   | Used by default for  | Input | Cache write | Cached input | Output |
| ----------------------- | -------------------- | ----: | ----------: | -----------: | -----: |
| `claude-haiku-5-5`      | Cues, live list, Ask |  0.10 |       0.125 |         0.01 |   0.50 |
| `claude-sonnet-5-5`     |                      |  2.00 |        2.50 |         0.10 |  10.00 |
| `claude-opus-5-5`       | Meeting notes        |  4.00 |        5.00 |         0.20 |  20.00 |
| `gpt-6-luna`            | Cues, live list, Ask |  0.10 |       0.125 |         0.01 |   0.50 |
| `gpt-6.2-sol`           | Meeting notes        |  2.00 |        2.50 |         0.10 |  10.00 |
| `gpt-6.3-astra`         |                      |  8.00 |       10.00 |         0.40 |  40.00 |
| `gemini-3.5-flash-lite` | Cues, live list, Ask |  0.30 |        0.30 |         0.03 |   2.50 |
| `gemini-helium`         | Meeting notes        |  1.50 |       1.875 |        0.075 |   7.50 |
| `gemini-4-carbon`       |                      |  4.00 |        5.00 |         0.20 |  20.00 |

- **Long prompts.** Some models charge more for the whole request once its
  prompt is long, and the estimates do the same:
  - Claude Haiku 5.5 over 100,000 input tokens, counting cache reads and
    writes: $0.50 input, $0.625 cache write, $0.05 cached input and $2.50
    output.
  - The OpenAI models over 272,000 input tokens: twice the input and cache
    rates and 1.5 times the output rate.
  - Claude Opus 5.5, Claude Sonnet 5.5 and the Gemini models have no such tier.
- **Cache writes.** Google starts charging the write rate for Helium and Carbon
  on 12 January 2027. The app already counts all their uncached input at it,
  because Gemini doesn't report what was written. Until then the estimate is a
  little high.
- **Free tier.** Google offers none for `gemini-4-carbon`.
- **Regional processing.** OpenAI adds 10% for it; the estimates don't.

Sources: Anthropic
[pricing](https://platform.claude.com/docs/en/about-claude/pricing); OpenAI
[pricing](https://developers.openai.com/api/docs/pricing) and
[deprecations](https://developers.openai.com/api/docs/deprecations); Google
[pricing](https://aistudio.google.com/docs/pricing) and
[deprecations](https://aistudio.google.com/docs/deprecations).

### If you chose a model that was retired

These are no longer offered. If one is saved as your choice, the app uses
another model instead: for cues, the live list and Ask, the provider's default,
which is its cheapest; for meeting notes, the offered model nearest in price.

| Saved choice       | Cues, live list, Ask    | Meeting notes           |
| ------------------ | ----------------------- | ----------------------- |
| `gpt-5`            | `gpt-6-luna`            | `gpt-6.2-sol`           |
| `gpt-5-mini`       | `gpt-6-luna`            | `gpt-6-luna`            |
| `gpt-4.1`          | `gpt-6-luna`            | `gpt-6-luna`            |
| `gpt-4.1-mini`     | `gpt-6-luna`            | `gpt-6-luna`            |
| `gemini-2.5-pro`   | `gemini-3.5-flash-lite` | `gemini-helium`         |
| `gemini-2.5-flash` | `gemini-3.5-flash-lite` | `gemini-3.5-flash-lite` |

Settings says so beside the model, with the reason and the new price, until you
press **Keep …**, which keeps the model named, or choose another. For meeting
notes the same note is beside **Generate notes** and in the review of a saved
meeting's regeneration, and no notes request is sent until you answer it. Your
saved choice stays in `settings.json` until then, so an older build still reads
the file. Typing one of these IDs as a custom model is refused with the reason.

`gemini-2.5-flash-lite` is no longer offered either, but Google keeps it for
projects that already used a 2.5 model. If you chose it, it stays in use at its
own price ($0.10 input, $0.01 cached, $0.40 output).

Any other ID you typed is used as typed, with no cost estimate. TalkQTE can't
tell a typed `gpt-5` from one picked in the old list, so it treats them alike.

### When the model in the reply isn't the one asked for

Each reply names the model that wrote it. If that isn't the chosen model or a
dated version of it, the reply isn't used: the app would be showing the wrong
price, and you didn't choose that model. The message says the provider answered
with a different model and that the request may be billed. If a provider says a
model doesn't exist, the message asks you to choose another one. For meeting
notes that is for your next request: the one you sent is used up.

A saved meeting records either stop as “could not be reached”, because older
builds can't read the newer reasons. The open session shows the exact one.

## Storage

- Keys are kept only in the system's secret store, under the service
  `app.talkqte.provider-key` with the accounts `deepgram`, `elevenlabs`,
  `anthropic`, `openai`, and `gemini` (`src-tauri/src/provider_keys.rs`). TalkQTE
  writes no key to a file.
  - **macOS:** the login Keychain, as generic passwords. The Keychain encrypts
    them.
  - **Windows:** Credential Manager, as generic credentials named
    `app.talkqte.provider-key/deepgram`, `app.talkqte.provider-key/elevenlabs`,
    `app.talkqte.provider-key/anthropic`, `app.talkqte.provider-key/openai`, and
    `app.talkqte.provider-key/gemini`,
    persisted for this user on this computer (not the roaming "enterprise"
    persistence). Windows protects them with the user's logon credentials
    (DPAPI). They are visible and removable in **Control Panel → Credential
    Manager → Windows Credentials** (`provider_keys/windows.rs`).
  - **Linux:** the desktop keyring through the freedesktop Secret Service on
    the session D-Bus (GNOME Keyring on Ubuntu, or KWallet and others that
    implement it), one item per key in the default collection with the
    attributes `service` and `account`, labelled "TalkQTE provider key (…)".
    The keyring encrypts what it stores. The key crosses the local session bus
    in the Secret Service's plain transfer to that keyring
    (`provider_keys/secret_service.rs`).
  - **No store:** Linux without a session bus or a Secret Service provider
    (headless, minimal or some tiling-window-manager sessions). Keys cannot be
    saved: both read as `unreadable`, the status reports the store unavailable,
    saving is refused with "This system has no keyring TalkQTE can use, so keys
    cannot be saved here yet. Nothing was changed." and Settings says so. They
    are never kept anywhere else instead.
- A key crosses from the notebook to Rust once, when it is entered. It is never
  sent back to the webview, never logged and never put in an error message;
  its in-memory copy is wiped once used, and its `Debug` form is redacted.
- A key's shape is checked before it is stored. Anthropic: a Console API key
  starting `sk-ant-api` or `sk-ant-usr-` (admin keys and other `sk-ant-`
  credentials are refused), 40 to 256 characters of letters, digits, `-` and
  `_`. OpenAI: a standard API key starting `sk-` (excluding `sk-ant-`), 20 to
  256 characters of letters, digits, `-` and `_`. Gemini: a Google AI Studio key
  starting `AIza`, 30 to 128 characters of letters, digits, `-` and `_`.
  Deepgram: 32 to 128 letters and digits. ElevenLabs: a key starting with `sk_`
  followed by letters, digits, `-` and `_` (32 to 256 characters total), or a
  32-to-64-character hexadecimal key. Whitespace around a pasted key is removed;
  anything else is refused without quoting what was pasted.
- Whether a key was checked or rejected is kept in memory for the app run.
- Authentication observations are tied to an opaque, in-memory revision of the
  credential actually read. App-managed replacement/removal (including re-adding
  the same text) retires old observations. A delayed refusal cannot reject a
  replacement, and a delayed successful check cannot mark it verified. Other
  providers' changes do not retire a still-current credential's result.
- Credential reads, app-managed writes and conditional status updates share one
  synchronization boundary. No lock is held during a provider response
  wait. Revisions contain no key text or digest and never cross IPC, persist, or
  appear in diagnostics. Existing cancellation/source-withdrawal checks apply
  before the revision check; an already-sent request cannot be recalled.
- A failed store write or removal also retires older observations and clears
  cached presence, verification and rejection, including when the platform may have changed the item before
  returning an error. It does not infer success or verify any credential. A
  fresh read can obtain a new receipt for whatever the store actually contains.
- Checking whether a key is set does not unlock the Linux keyring: it searches
  the items' attributes only. Reading a key for a session or a check may show
  the keyring's own unlock prompt.
- macOS may ask the person to allow TalkQTE to use a key it stored, for
  example after a development rebuild changes the app's signature. This has
  not been checked on a signed build.

### Credential result ownership

The cue adapter owns a non-cloneable credential reader and a separate rejection
handle. `Worker` moves that adapter into one thread: `evaluate(&mut self)` runs
serially, and cancellation keeps it occupied until the transport returns.
Reconfiguration builds a new adapter and receipt cell. Each Deepgram/ElevenLabs
stream similarly owns its reader; reconnecting constructs a new stream source.
A later generation cannot overwrite an older generation's receipt. The reader's
mutable access also prevents concurrent acquisition through the same reader.

The lock order is the credential memo followed by the platform store during a
read or app-managed mutation. The read releases both before capturing its
receipt in the adapter cell, and the rejection handle releases the cell before
acquiring the memo. Conditional identity comparison and status mutation happen
under that same memo guard. Store implementations never call back into `Keys`.
No provider request, socket handshake or response wait holds these locks.
Ask validates source/attempt acceptance under its existing state lock before
applying a credential result. Notes, cue adapters and streams check their
withdrawal flags before applying auth observations (including after bounded
Gemini error-body reads). Key operations do not acquire those source/attempt
locks. There is no reverse nested acquisition.

Offline fake transports exercise old/new generations held simultaneously,
current-credential rejection, withdrawn work and failed/ambiguous store
mutations. Changes made directly in the OS credential store are outside this
app-managed receipt guarantee; native store failure/recovery still needs
separate platform acceptance.

## Commands

These commands are main-window commands (`provider_keys_*` return the same
status payload). The first-run screen reads `provider_keys_status` at launch.

| Command                      | Arguments           | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ---------------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `provider_keys_status`       | none                | Reads which keys are stored. Sends nothing.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `set_provider_key`           | `{ provider, key }` | Checks the shape, then stores or replaces the key. Sends nothing to the provider.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `test_provider_key`          | `{ provider }`      | One read-only request with the stored key: `GET https://api.deepgram.com/v1/projects` (`Authorization: Token …`), `GET https://api.elevenlabs.io/v1/user` (`xi-api-key: …`), `GET https://api.anthropic.com/v1/models?limit=1` (`x-api-key`, `anthropic-version: 2026-10-21`), `GET https://api.openai.com/v1/models` (`Authorization: Bearer …`), or `GET https://generativelanguage.googleapis.com/v1beta/models?pageSize=1` (`x-goog-api-key` header only, never in the URL query string). None is billed. HTTP 200 marks the key checked; 401 or 403 (or 400 `API_KEY_INVALID` on Gemini) marks it rejected; anything else is reported as unreachable and changes nothing. The response body is never read (except the bounded Gemini 400 error reason check). |
| `remove_provider_key`        | `{ provider }`      | Deletes the key from the Keychain.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `transcription_provider`     | none                | Returns the saved transcription provider (`"deepgram"` or `"elevenlabs"`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `set_transcription_provider` | `{ provider }`      | Saves the transcription provider in `settings.json` when no live session is starting, running, or finishing.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `provider_preferences`       | none                | Reads active cue & notes provider and model selections/overrides. Sends nothing.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `set_cue_provider`           | `{ provider }`      | Selects `"anthropic"`, `"openai"`, or `"gemini"` between live sessions and clears provider-specific custom model overrides.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `set_cue_model_override`     | `{ model }`         | Sets or clears an optional cue model ID (`[A-Za-z0-9._:/-]+`, max 96 chars, no `..`; retired models are refused) between live sessions.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `set_notes_model_override`   | `{ model }`         | Sets or clears an optional meeting notes model ID (`[A-Za-z0-9._:/-]+`, max 96 chars, no `..`; retired models are refused).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |

`provider` for key commands is `"deepgram"`, `"elevenlabs"`, `"anthropic"`, `"openai"`, or `"gemini"`. The payload:

```json
{
  "deepgram": { "state": "notSet", "verified": false },
  "elevenlabs": { "state": "notSet", "verified": false },
  "anthropic": { "state": "set", "verified": true },
  "openai": { "state": "notSet", "verified": false },
  "gemini": { "state": "notSet", "verified": false },
  "anyMissing": true,
  "store": { "kind": "keychain", "available": true }
}
```

`store.kind` is `keychain`, `credentialManager` or `secretService` (`memory`
only in tests); `store.available` is false only where that store does not
exist on the system. `state` is `notSet`, `set`, `rejected` or `unreadable`
(the store could not be read, so whether a key is stored is unknown; nothing is attempted with
it, and it does not count as missing). Each new status operation checks stored-key metadata again, so a key deleted or added outside TalkQTE is seen. On macOS, this requests attributes, not password data. One live-readiness operation shares that snapshot; concurrent notebook status consumers share only an in-flight request. Completed results are not cached. Save, remove, test, and key-change events invalidate pending status requests so an older reply cannot restore outdated state. `verified` is true only after a
passing check in this app run, and is cleared when the key is replaced or
rejected. `anyMissing` is true while neither `deepgram` nor `elevenlabs` is
set, or none of `anthropic`, `openai`, or `gemini` is set: the "no keys set"
state a first-run screen asks for. A failed command returns one fixed message,
for example "That does not look like an Anthropic API key. It starts with
sk-ant-api." or "Deepgram could not be reached to check the key. Nothing was
changed." After every change the main window also receives
`provider-keys:changed` with the same payload.

`cue_usage` (no arguments) returns the current session's
`{ provider, model, requests, requestCap, spentMicroUsd, customModel }`
for the active cue connection (`requestCap` is `null` for own-key live
sessions, and there is no fixed spend cap; `spentMicroUsd` is `null` when
`customModel` is `true`), or `null` before a session has used it.

## Evidence

Offline Rust tests in `provider_keys` use an in-memory store and a scripted
check. They cover a new install reporting no keys, storing without contacting
the provider, shape refusals, a check sending the key only to its own
provider, rejected and unreachable results, removal, a key found at launch, a
store failure, a system with no store, and redacted debug output. On CI, a
fictional key under the test-only service `app.talkqte.provider-key.ci-test`
is written, read, replaced and removed in the runner's real Credential Manager
(Windows x64) and in a throwaway GNOME Keyring in its own session bus
(Ubuntu x64 and ARM64), and a session bus with no Secret Service is reported
unavailable. The test build cannot reach the
real Keychain or network. Not yet checked: the real Keychain on a signed
build, Credential Manager and GNOME Keyring in a person's desktop session
(including the keyring's unlock prompt), KWallet, and either provider's real
response to the check.

Revision regressions use held fake authentication results and memory-only keys:
replacement, removal/re-addition, same-text saves, unrelated-provider changes,
late success, wrong-store receipts and genuinely current rejection. Ask completion
also requires its original source/ticket; speech handshake regressions cover
replacement and abort. These are offline boundaries, not real-provider or native
credential-store acceptance. App revisions track writes made through TalkQTE;
they do not supply an OS version for a credential replaced by another application.

## Repeated macOS access prompts

A prompt naming a Keychain item is different from microphone, system-audio or
Calendar permission. Record the dialog wording and whether it follows an app
rebuild or an unchanged relaunch before diagnosing it; metadata deduplication
is not evidence that access prompts are fixed.

Local ad-hoc builds have a designated requirement tied to that exact binary
(`cdhash H"…"`). A rebuilt app is therefore different code to the Keychain and
to macOS privacy settings, and is asked for access again: one Keychain dialog
per saved key, and again on every read after a plain **Allow**. Owner installs
built with `npm run release -- --local-identity SHA1` carry a fixed requirement
(`identifier "com.talkqte.desktop" and certificate leaf = H"…"`), so the same
certificate keeps being recognised across builds; see
[release path](release-path.md#24-sign-notarize-staple-package-verify-npm-run-release).
Developer ID signing does the same for releases.
See Apple's [code identity explanation](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/).

**Keys are read before capture, never mid-meeting.** Start live session reads
every stored key the session will use (transcription, cues, meeting notes and
Ask) once, before any capture and while Start can still be cancelled
(`Keys::prepare`). Requests during the session use that in-memory copy, so no
Keychain read, and no Keychain dialog, happens in the middle of a meeting. A
refused or missing key stops the start with a message naming the provider;
nothing is captured. The copy is kept for the rest of this app run (meeting
notes after the call use it too); saving or removing a key drops it, each new
start reads again, and quitting clears it. The read holds no other lock while
a dialog is open, so status reads and other providers are not blocked.
**Settings → Providers & keys → Permissions → Check permissions** does the same
read for every saved key, and asks for microphone access, in one go outside a
meeting. Cancelled or expired work is still checked before a key is used, and
external removal is still detected by subsequent status/use checks.

## In brief

**Live transcription and model cues.** Choose Deepgram or ElevenLabs for transcription, and Anthropic, OpenAI, or Gemini for cue decisions and meeting notes. The app calls your chosen services directly with your keys; each provider bills your account. [Provider setup](provider-keys.md).
