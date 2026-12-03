# Isolated native acceptance host — review candidate

This is an isolated integration test branch, **not a product capability or an
authorization to build or launch**. No native execution is recorded here. The
normal app and installed app are not the fixture. README remains accurate for
ordinary builds; the production setup instructions have not changed.

## Exact composition

Base main: `ba66d412cdf68b771cbc990a364156f1f1dde7f2`.

| Tested input | Signed-off composition merge |
| --- | --- |
| PR629 `8c0f607b0c3a44e160e46e0282b59bb286e2f734` | `89d24d584bed905a14db854cf205dd03a7019e46` |
| PR633 `550a34dc734651568a9b1cda736536a8873a487e` | `f1b8e0e7c45695076bd677f06cb830f88a12f161` |
| PR634 `9d29f8b2ed35a24da2d529083b99db09ad12f640` | `8f329b1c108c40f67256349c649f119f7d93fa26` |

All three ordinary merges completed without conflicts. The source branches and
PR heads were not changed. Review the host diff against the last composition
merge, separately from the constituent product changes.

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
  reads; an exclusive nonblocking file lease prevents simultaneous reuse. Every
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
inline capabilities allow 28 commands. Four are fixture-only: fixed PCM/text
step, one-shot fault arm, fixed unavailable diagnostic fixture, and observation.
The remaining commands are explicitly listed production snapshot, processing,
Start/Resume/Stop, notes, settings and kept-meeting controls. The central guard
also checks the command/window pair and limits note text to fixed fictional
strings. The companion gets only snapshot, Hide/Pause and end-prompt actions;
it cannot invoke fixture controls or browse saved content. Release capability
files and release command list are unchanged. Generated host permissions must
not be carried into a normal release artifact.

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

1. Coordinator reviews the exact source/isolation diff and pins its clean commit,
   the three inputs above, Cargo.lock, private config and entitlement hashes.
   Local compilation/launch stays blocked until review. Current source-only
   metadata checks introduce no new Cargo package or target cache; serde_json is
   additionally used by the build script for exact configuration validation.
2. Use an explicitly reviewed **opt-in macOS hosted build plan**, not the normal
   release job and not another event solely to trigger checks. Source publication
   handoff uses the approved synthetic-only branch and draft PR. The dedicated
   [manual artifact workflow](../.github/workflows/native-acceptance.yml) is prepared;
   it has not been dispatched and does not run on push/PR events.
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

Use a fresh receipt for each independent fault case. The injected panel never
starts a fixture automatically. `inspect` retains the content-free/file-hash
report; native visual/VoiceOver/playback observations need separate explicit
pass/fail records, not merely the panel's assertions.

| Case | Panel/real command sequence | Required evidence / stop condition |
| --- | --- | --- |
| Isolation | Launch reviewed bundle with no inherited TalkQTE env; `denyExternal`, `inspect` | All credential/device/camera/network/export commands refused; synthetic paths only; actual private bundle/entitlements verified beforehand. Abort on any ordinary setup, unreviewed path or real resource. |
| Startup/current controls (633) | `baseline`, `inspect`, `hidePause`; change After-session setting through the real notebook, `inspect` | Legacy false applied enabled at launch/new live; actual native bar shown without focus theft; current Hide/Pause survives ticks and unrelated settings write. Fully idle visibility is not an always-visible empty dock promise. |
| Grant boundary (633) | `approveFictional`, feed a fresh line, `withdraw`, feed again, `inspect` | Real processing IPC grants/revokes only the fake worker. Show/unpause does not restore permission or dispatch further work. Later new/Resume starts unpaused/visible but with no inherited grant. No real provider request proves anything here. |
| Checkpoint failure (629) | `baseline`, `feed`; after inspect shows a real nonempty successful manifest, `checkpointFault`; keep feeding until the production warning and fault-completed phase arrive; `inspect` | Exactly requested real worker failure, no leftover obstruction; warning visible/announced in native window; later fictional transcript/notes retained, no session stop. Waiting longer than the reviewed bound is failure, not a reason to change checkpoint timing. |
| Stop/save/playback (629) | Stop feeder, `endAndSave` (actual stop_capture with save=true), `reopen`; use real Meetings player and seek controls | Production finish/Keep/attach completes after obstruction removal; stable attached bytes/hash and last valid metadata retained; exact text/notes; native WebKit playback/seek observed. No physical device existed, so no hardware-release claim. |
| Final-only failure (629) | New receipt; baseline and known good checkpoint; stop feeder, `finalFault`, `endAndSave`, `inspect`, `reopen` | Error after encoder close reaches existing production callback and remains visible in ended view through merged warning UI; no false full-duration/saved-audio claim; text/notes saved, no attachment fault. Actual announcement requires a tester. |
| Repeated sessions (634/633) | New receipt; baseline, optional grant/feed, `hidePause` while running, `stopAsk`, `keepFromPrompt`; `resume` → feed → Stop/Keep; repeat for C; `reopen` | Actual Resume IPC resolves kept copy; Runtime admission/Stop ownership respected; A/B/C distinct evidence, once-shifted offsets, text/notes edits retained. Use actual notebook editing with fixed fictional text. Native source acquisition remains synthetic. |
| Diagnostic outcome (634) | After a current ended meeting is kept, `diagnosticFailure`, `inspect` | Fixed Limit fixture reaches real main-only status; actual prepared-open refusal makes linked-update IPC fail without changing prior status; next complete linked update clears it; obstruction absent. This does not simulate OS-wide ENOSPC/power loss. |
| Restart recovery (634) | New receipt; baseline/feed/inspect without Stop/Keep; record receipt ID and terminate only the known synthetic host process; restart reviewed same bundle with `--resume-fixture` ID; use real Unsaved meeting Keep | Real offer reads only that receipt Store; in-progress becomes incomplete without invented outcomes; referenced synthetic audio retained by existing launch cleanup; real recovery command saves; reopen text/notes/known evidence. Preserve failure artifacts. No owner app or unrelated process may be terminated. |

Do not add automatic retries, generic arbitrary filesystem IPC, normal capture
startup, provider tokens or retention-policy changes to make a case pass. If the
real frontend cannot render with the deliberately denied setup commands, report
that concrete integration gap and review only necessary safe projections. No
native interaction, provider behavior, Windows desktop interaction or product
readiness gate is established by source checks or this unbuilt host alone.
