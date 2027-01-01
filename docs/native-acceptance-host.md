# Isolated native acceptance host — review candidate

This is an isolated integration test branch, **not a product capability or an
authorization to build or launch**. No native execution is recorded here. The
normal app and installed app are not the fixture. README remains accurate for
ordinary builds; the production setup instructions have not changed.

## Exact composition

Selected source main: `4bb85e55d6fc83031bcdde709e1bc75c1a16b4ed`.
The current local composition is signed-off merge
`184adb4cccfd8e7a187cab77b9c3cb4ab8e68e76`, with ordered parents
`ae8cc6b56a1c355fe879ec685964d259cb4fe47d` (reviewed host implementation)
and `4bb85e55d6fc83031bcdde709e1bc75c1a16b4ed` (main).

That merge retains both cue-outcome evidence and current-session decision
diagnostics fields, defaults and resets, with the live-only dock reset. Main's
saved-citation echo navigation and microphone diagnostics are included. The
isolated host's admission, marker, worker custody, reserved finish and fixed seed
behavior are unchanged by this composition merge.

### Earlier composition stage (historical)

The earlier stage selected main
`e40bad605200af94ced582d12a94f64766917616` (including bounded-turn playback),
starting from existing PR635 `3f0557cd4ecd47a60981540f84a9c34d46277b46`.

| Source input                                     | Local signed-off composition merge         |
| ------------------------------------------------ | ------------------------------------------ |
| PR634 `f527de8f4069d16d8c0b2f4c697613283ef87418` | `0deb8dac1c7d84a9349e99348fea12769fed9572` |
| PR629 `baad1a36a6b68b229a73d7da6ff241d83999c477` | `6bc39861b72926633a8072c07737a495c92df806` |
| PR633 `0393919cf3ecf4ece5eaf5ef182ba08ff5b21ad0` | `aadeeb56a677610921077bd8de370151d88da456` |
| Earlier main `e40bad60`                          | `c34e5dfc93a398797db4f0c6733e32f3918cd62c` |

The PR629 and PR633 merges add ancestry with no tree change. The first merge
keeps main's registration-only workflow. The earlier main-stage merge combines
Store timing normalization with optional cue-outcome history and preserves both
test tails. Implementation contribution
`ae8cc6b56a1c355fe879ec685964d259cb4fe47d` follows that stage; merge `184adb4c`
then incorporates selected main `4bb85e55` as recorded above.

The constituent PR decisions and runtime holds are unchanged. New host source and
authored regressions have not been compiled or run. No source composition,
provenance correction or static formatting check is native acceptance or an
authorization to build, acquire an artifact, launch or generate media.

## Boundaries and isolation assertions

- `native-acceptance-host` is a macOS/debug-only Cargo feature. Release use fails
  at build-script and Rust compile guards. Other development transports/features
  are refused. Build configuration must exactly match
  [the private configuration](../src-tauri/tauri.acceptance.conf.json).
- `run()` chooses the dedicated host exclusively for that feature. Failure does
  not fall through to ordinary setup. The ordinary command handlers still compile
  but their normal setup is never entered. No normal plugins, updater, menu,
  login item, camera/device enumeration, calendar watchers, keys, cloud factories
  or owner-store lookup are installed.
- The private bundle identifier/name differ from the normal app. Its entitlement
  file enables App Sandbox and grants no network, capture, calendar, contacts,
  automation or keychain access groups. **Actual signing/entitlement enforcement
  is unverified until the future artifact inspection below.** The host refuses
  unbundled execution. Webviews are incognito; remote navigation/new windows are
  refused, and CSP permits only local assets/IPC, no external network origin.
- A new random receipt identifies a newly created owner-only temp directory. No
  arbitrary input path is accepted. Restart accepts only a 32-hex receipt ID in
  the same temp namespace. Root and receipt symlinks are refused before content
  reads; an exclusive nonblocking file lease prevents simultaneous reuse. Every eligible
  application-command dispatch audits the tree for symlinks/escaped paths and
  bounds it to 512 entries/64 MiB. Atomic-rename `NotFound` races are skipped;
  they are not interpreted as successful writes.
- Only explicit temp `settings::Store::open` and history `Store::open` are used.
  A legacy false dock value is written only on fresh fixture creation. Applying
  it uses real settings application. Recovery offer initialization and launch
  recording cleanup operate on that same synthetic Store and existing policy.
- Existing companion placement still uses NSWorkspace/CGWindowList to obtain
  frontmost application/window geometry. No title/body is deliberately retained,
  but a same-owner ordinary desktop is not a proven isolated observation scope.
  Future execution requires a dedicated synthetic OS account/VM/test desktop
  without personal applications; do not use the owner's meeting desktop.
- Runtime assertions refuse any microphone, system tap, cloud runner/budget,
  live source, Granola connection/sign-in or fatal fault state. The microphone
  controller is a default empty controller for real Stop/publish interfaces;
  it never starts or enumerates a device.
- Production Start and Resume commands remain the IPC entry points. Their shared
  `start_live_session_with` construction boundary is replaced only under this
  feature by a fixed fictional engine/worker and the same Runtime ticket install
  core. This does **not** validate normal provider/capture acquisition. No paid
  processor is selected and no automatic grant is manufactured. Normal processing
  review/approve/revoke commands exercise the fictional worker's real grant gates.
- Stop/capture-stop, end-prompt Keep, linked update, recovery answers, history,
  publication and companion refresh use their existing production handlers.
  The real frontend is loaded; a separately injected fixture control panel drives
  IPC and is not a replacement warning/player implementation. `live_status` is deliberately denied: its production implementation checks
  keychain presence, even without reading a key. Unsupported normal
  setup queries fail closed, without owner-data fallback. Whether those refusals
  prevent part of the normal UI from rendering remains a future runtime check.

[The separate command manifest](../src-tauri/native_acceptance_manifest.rs) and
inline capabilities allow 28 commands. Four are fixture-only: a closed fixed PCM/text or known-turn seed
step, one-shot fault arm, fixed unavailable diagnostic fixture, and observation.
The remaining commands are explicitly listed production snapshot, processing,
Start/Resume/Stop, notes, settings and saved-meeting controls. The central guard
also checks the command/window pair and limits note text to fixed fictional
strings. The companion gets only snapshot, Hide/Pause and end-prompt actions;
it cannot invoke fixture controls or browse saved content. Release capability
files and release command list are unchanged. Generated host permissions must
not be carried into a normal release artifact.

## Irreversible receipt mode and saved known-turn seed

A fresh receipt permits either the existing live journey or the new saved-only
seed, never both. The first admitted mutation chooses live mode even if its
handler later fails or does nothing. This includes settings, saved edits,
processing, fault/diagnostic routes and `inspect` (which appends evidence).
Fresh automatic processing/list maintenance is refused without choosing a mode;
pure snapshot/status/content reads do not choose one. Rust admission is
independent of the panel's busy flag. Start/Resume checks live mode again at the
real Runtime boundary before constructing an engine or recorder.

For the saved-only journey, choose `seedKnownTurn` **first** on a fresh receipt.
The only accepted step selector is `tick` or `seedKnownTurn` (omission means tick).
The fixed seed creates a permanent `seed-only.v1` marker before the recording
directory or encoder. It uses the existing encoder on one owned worker, one
track at a time: 512,000 mono 16 kHz input frames per track, in 1,024-frame chunks,
32 seconds declared duration, at most 500 writes per lane and a combined 2 MiB
track-file check between calls. One SDK call can overshoot a checked budget;
these are source bounds, not an OS quota or measured encoder performance.

The two synthetic tones are distinct (220/330 Hz), with a broad 25–27 second
amplitude marker. They are not spoken content or evidence of PCM origin,
acoustic echo removal or sample-accurate transport. The saved Both meeting has
two same-speaker lines at 10–20 and 20–28 seconds, with reported local ends,
fixed fictional notes, no gap and zero part offset. The driver reopens the
returned meeting ID in the same receipt, rather than guessing the first listing.
The marker and partial outputs are retained on error. Attachment calls
`Store.attach_audio` directly; no lifecycle discard/rollback wrapper is used.

A successful encoder open reserves exactly one consuming finish on that same
worker. This cleanup obligation survives a returned write error, cancellation
or timeout, but allows no new write/open/lane/manifest/Store work. Failed open,
uncertain finish or panic is Failed; no retry, second lane or Ready. Internal
cleanup hidden by an encoder error is unknown, not a retained recoverable SDK
handle. The 30-second deadline bounds admission/publication, not a blocking SDK
call. The host retains the worker/handle while it is active; late success cannot
turn Failed into Ready. Normal exit is refused for Preparing/Failed receipts;
exact-process termination and uncertain native cleanup remain separate gates.

Preparing and retained failure refuse every incoming handler before filesystem
scan. The timer keeps polling the owned worker without treating Preparing as a
fatal clock error; no live tick occurs in fresh or seed mode. Audits and worker
joins occur outside Runtime/mode locks. When both locks are needed, the order is
Runtime then mode. Ready permits saved/audio reads, cached maintenance and
bounded evidence append only: no Start, Resume, settings/saved edits, grant,
fault, tick or repeated seed. Settled failure permits inspection only, not audio.
All seed receipts, including Ready, refuse `--resume-fixture` before opening the
Store or invoking launch cleanup. Existing live receipts retain their original
restart/recovery policy and always restart in live mode.

The manifest's 32-second input duration is **not** proof of decoded extent. Future
native acceptance must establish both actual HTML media extents exceed 29 seconds
before claiming literal 10–28 playback. Use the real notebook timestamp, source,
Pause and replay controls: verify the grouped turn continues beyond the old
20-second cutoff and stops at 28, distinct from early lead EOF. Top Play remains
explicit. This is the existing HTML path, not the unwired shared-clock/descriptor
renderer. Actual Wry IPC/rendering, audibility, focus and VoiceOver remain unrun.

## One-shot failures and truthful evidence

Recording fault targets are derived from the current session's synthetic
recording directory. Initial manifest writes are never faulted. A worker-side
hook arms exactly the requested checkpoint or final write. It creates a directory
at that recording's `audio.tmp`, executes the actual write/open, and removes the
obstruction **before returning the real error to the existing failure callback**.
The normal five-second checkpoint interval is preserved. Stop/Keep is refused
while a checkpoint fault is still waiting, rather than silently testing a final
write. There is no disk-filling simulation or capture-callback disk I/O.

A primary-open fault targets one valid saved fixture ID and its actual prepared
meeting temporary file. It removes its obstruction before the existing command
returns the real primary write failure. It changes neither atomic commit ordering
nor stored format. Cleanup failure or an unexpectedly successful refused write
marks the host fatal and unwinds the fixture operation; the command firewall then
refuses further operations, including Stop/attachment. Never reinterpret this as
a successful run. Existing attachment-error deletion/retention policy is held,
not fixed or tested by leaving an obstruction in place.

`native_fixture_issue` supplies a fixed typed optional-unavailable recovery
fixture through the real Store write/status ownership. It is not proof that a
native corruption event occurred. Recovery checkpoint and unavailable fixtures
respect Off; ordinary Off/end/delete behavior stays in the existing handlers.

Observation uses real native cue-window visibility/focus queries after releasing
Runtime. It records build identity, composition, ticket counts, fault phase and
bounded synthetic file hashes/timing manifests into `observations.ndjson` inside
the receipt root. It includes no PCM/response bodies or owner paths. Live hashes
can race encoder writes; compare stable post-finalization attachment hashes,
not pre/post-close lengths. JSON/window flags do not prove VoiceOver announcement,
physical capture release, audio audibility or a useful cue.

## Proposed build, resources and artifact review — not executed

The review-only commands for this step are in the [proposed native-host build and artifact inspection](native-acceptance-build-plan.md).

1. Coordinator reviews the exact source/isolation diff and pins its clean commit,
   the four input revisions above, Cargo.lock, private config and entitlement hashes.
   Local compilation/launch stays blocked until review. Current source-only
   metadata checks introduce no new Cargo package or target cache; serde_json is
   additionally used by the build script for exact configuration validation.
2. Use an explicitly reviewed **opt-in macOS hosted build plan**, not the normal
   release job and not another event solely to trigger checks. Source publication
   handoff uses the approved synthetic-only branch and draft PR. The current
   [manual workflow](../.github/workflows/native-acceptance.yml) is registration-only
   and deliberately fails without checkout or artifact creation. A separately
   reviewed builder and explicit execution grant are still required.
3. Proposed job: existing pinned Node/Rust setup and lockfile; run the source/config
   isolation checks; build only the debug host app with feature
   `native-acceptance-host`, explicit `TAURI_CONFIG` equal to the reviewed JSON,
   and the same private `--config` file. Tauri's CLI must use debug app bundling,
   never `build:release`. If its serialized override differs from the build guard,
   fail and review the mismatch; do not relax isolation or fall back to normal Start.
4. Planning estimate: a hosted warm-cache debug bundle roughly 5–15 minutes and
   up to 4–8 GiB additional working disk; a cold cache may take 15–30 minutes and
   more disk. These are estimates, not measured host builds. Require at least
   15 GiB free on that runner, retain at least 5 GiB and one build job.
   **No local cold build is proposed**. Reassess cache/disk before approval.
5. Retain build stdout/exit status and hashes of source/config/lock/ad-hoc signed debug
   app archive. Inspect the unlaunched bundle's CFBundleIdentifier, executable,
   signature and effective entitlements. Existing hosted product builds report
   linker-only ad-hoc signing, which does not establish that this host's sandbox
   entitlement was applied. The reviewed host job must explicitly ad-hoc sign the
   private debug app with this entitlement file (no identity/keychain credential),
   then verify it before any launch. Required effective entitlements: App Sandbox true; no network client or
   server, audio-input, calendar, contacts, automation, file-access exception or
   owner keychain groups. Confirm embedded local assets, explicit IPC ACL,
   private identity, debug build/feature markers and no updater registration.
   Build success alone does not prove this isolation. An unbundled binary is not
   an acceptable artifact. A missing/invalid entitlement is a blocker.
6. Only after source, bundle and resource review may the coordinator schedule a
   separately authorized native observation in a dedicated synthetic OS account/VM/test desktop. No install, OS permission request, provider keys,
   owner recordings, personal account or real meeting is needed. The reviewer must
   approve the artifact/launch environment; none is launched by this assignment.

## Acceptance script after authorization

Use a fresh live receipt for each independent fault case. Do not seed that receipt. The injected panel never
starts a fixture automatically. `inspect` retains the content-free/file-hash
report; native visual/VoiceOver/playback observations need separate explicit
pass/fail records, not merely the panel's assertions.

| Case                           | Panel/real command sequence                                                                                                                                                                                         | Required evidence / stop condition                                                                                                                                                                                                                                                                                                  |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Saved bounded turn (643)       | New receipt; `seedKnownTurn` first, `reopen`; use real Meetings timestamp/Play/Pause/source controls                                                                                                                | Checked seed result and exact meeting ID; both actual HTML extents >29 seconds, grouped 10–28 playback includes final marker and stops at28; pause/replay and narrow layout; separate visible/VoiceOver/audible observations. No seed repeat/resume or live controls. Source-only until authorized artifact and isolated GUI exist. |
| Isolation                      | Launch reviewed bundle with no inherited TalkQTE env; `denyExternal`, `inspect`                                                                                                                                     | All credential/device/camera/network/export commands refused; synthetic paths only; actual private bundle/entitlements verified beforehand. Abort on any ordinary setup, unreviewed path or real resource.                                                                                                                          |
| Startup/current controls (633) | `baseline`, `inspect`, `hidePause`; change After-session setting through the real notebook, `inspect`                                                                                                               | Legacy false applied enabled at launch/new live; actual native bar shown without focus theft; current Hide/Pause survives ticks and unrelated settings write. Fully idle visibility is not an always-visible empty dock promise.                                                                                                    |
| Grant boundary (633)           | `approveFictional`, feed a fresh line, `withdraw`, feed again, `inspect`                                                                                                                                            | Real processing IPC grants/revokes only the fake worker. Show/unpause does not restore permission or dispatch further work. Later new/Resume starts unpaused/visible but with no inherited grant. No real provider request proves anything here.                                                                                    |
| Checkpoint failure (629)       | `baseline`, `feed`; after inspect shows a real nonempty successful manifest, `checkpointFault`; keep feeding until the production warning and fault-completed phase arrive; `inspect`                               | Exactly requested real worker failure, no leftover obstruction; warning visible/announced in native window; later fictional transcript/notes retained, no session stop. Waiting longer than the reviewed bound is failure, not a reason to change checkpoint timing.                                                                |
| Stop/save/playback (629)       | Stop feeder, `endAndSave` (actual stop_capture with save=true), `reopen`; use real Meetings player and seek controls                                                                                                | Production finish/Keep/attach completes after obstruction removal; stable attached bytes/hash and last valid metadata retained; exact text/notes; native WebKit playback/seek observed. No physical device existed, so no hardware-release claim.                                                                                   |
| Final-only failure (629)       | New receipt; baseline and known good checkpoint; stop feeder, `finalFault`, `endAndSave`, `inspect`, `reopen`                                                                                                       | Error after encoder close reaches existing production callback and remains visible in ended view through merged warning UI; no false full-duration/saved-audio claim; text/notes saved, no attachment fault. Actual announcement requires a tester.                                                                                 |
| Repeated sessions (634/633)    | New receipt; baseline, optional grant/feed, `hidePause` while running, `stopAsk`, `keepFromPrompt`; `resume` → feed → Stop/Keep; repeat for C; `reopen`                                                             | Actual Resume IPC resolves kept copy; Runtime admission/Stop ownership respected; A/B/C distinct evidence, once-shifted offsets, text/notes edits retained. Use actual notebook editing with fixed fictional text. Native source acquisition remains synthetic.                                                                     |
| Diagnostic outcome (634)       | After a current ended meeting is kept, `diagnosticFailure`, `inspect`                                                                                                                                               | Fixed Limit fixture reaches real main-only status; actual prepared-open refusal makes linked-update IPC fail without changing prior status; next complete linked update clears it; obstruction absent. This does not simulate OS-wide ENOSPC/power loss.                                                                            |
| Restart recovery (634)         | New receipt; baseline/feed/inspect without Stop/Keep; record receipt ID and terminate only the known synthetic host process; restart reviewed same bundle with `--resume-fixture` ID; use real Unsaved meeting Keep | Real offer reads only that receipt Store; in-progress becomes incomplete without invented outcomes; referenced synthetic audio retained by existing launch cleanup; real recovery command saves; reopen text/notes/known evidence. Preserve failure artifacts. No owner app or unrelated process may be terminated.                 |

Do not add automatic retries, generic arbitrary filesystem IPC, normal capture
startup, provider tokens or retention-policy changes to make a case pass. If the
real frontend cannot render with the deliberately denied setup commands, report
that concrete integration gap and review only necessary safe projections. No
native interaction, provider behavior, Windows desktop interaction or product
readiness gate is established by source checks or this unbuilt host alone.
