# Proposed native-host build and artifact inspection

**Review-only commands. No build, signing, dispatch, upload or launch was run.**
Read [composition, isolation and acceptance sequence](native-acceptance-host.md)
first. The coordinator must pin the clean host commit and approve the source
handoff, runner/resource slot and artifact plan. The current default-branch
[manual workflow](../.github/workflows/native-acceptance.yml) is **registration
only**: it refuses dispatch without source checkout or artifact creation. No
builder workflow is introduced by this source composition. Commands below are a
separately gated proposal, not a working dispatch route or execution authority.
Ordinary source CI may compile the default product, but does not establish that
the host feature compiles, bundles, signs or renders. All new seed tests are
authored and unrun; no artifact is acquired or launched here.

## Runner and cost envelope

Use one macOS Arm runner with the existing pinned Rust 1.97.1, Node and cached
lockfile dependencies. The manual job requires an already installed/cached exact
Rust1.97.1 Arm toolchain (including rustfmt), an exact npm cache hit and offline
Cargo dependencies. Earlier product CI downloaded five Rust toolchain components;
therefore the compiler may be a concrete cache miss on a fresh runner. A missing
compiler/package stops with a specific error; no download/install fallback or
cache bootstrap is authorized by this workflow. No local native build is proposed: a possible 4–8 GiB target needs separate
resource scheduling while retaining the required 5 GiB floor.
Hosted warm-cache estimate 5–15 minutes/4–8 GiB extra disk; a cold cache may take
15–30 minutes and more disk. These are planning estimates, not measurements.
Require at least 15 GiB free initially, keep at least 5 GiB free, one compiler job,
and a 30-minute host-job bound. Stop on insufficient resources/cache or build
errors; no cache deletion, provider calls, retry loop or normal-build fallback.
The artifact is expected to be tens of MiB compressed (not measured); cap archive
at 150 MiB and preserve compiler/signature/ACL inspection logs separately. Do not
upload the multi-GiB target. No paid API/billing action is part of this plan.

Host compilation is not a substitute for ordinary default/development composition
validation. The private ACL intentionally differs from the normal app's; do not
weaken existing production-ACL tests to make a host-feature test matrix pass.

## Explicit proposed commands

These snippets assume the coordinator already selected an isolated hosted checkout
at the exact clean host commit. Default to cached/offline dependencies; a cache
miss is a planning blocker, not permission to broaden network use. No owner
credential or provider environment is used.

```sh
node scripts/native-acceptance-isolation.mjs
node --test scripts/native-acceptance-isolation.test.mjs
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
npm ci --offline
```

The host build script checks that `TAURI_CONFIG` is semantically equal to the
private JSON, rejects release/other OS/development transports, and uses only its
separate command manifest. Proposed build invocation (not run):

```python
from pathlib import Path
import os, subprocess
native_host_env = {
    k: v for k, v in os.environ.items()
    if not k.startswith(("TALKQTE_", "APPLE_", "TAURI_SIGNING_"))
}
native_host_env["TAURI_CONFIG"] = Path("src-tauri/tauri.acceptance.conf.json").read_text()
native_host_env["CARGO_BUILD_JOBS"] = "1"
native_host_env["CARGO_NET_OFFLINE"] = "true"
subprocess.run([
    "npm", "run", "tauri", "--", "build", "--debug", "--ci",
    "--features", "native-acceptance-host",
    "--config", "src-tauri/tauri.acceptance.conf.json",
    "--bundles", "app", "--", "--locked", "--offline",
], env=native_host_env, check=True)
```

Do not use `build:release`, `cargo run`, a dev HTTP server, normal Start, or the
installed app. If the CLI's override serialization conflicts with the exact-config
check, stop and review the actual mismatch. No relaxing that assertion or ordinary
setup fallback is authorized by this plan.

## Signing and inspecting the unlaunched exact artifact

Existing hosted product logs report linker-only ad-hoc signing. That does not
prove application of the private App Sandbox entitlement. Before any host launch,
the proposed dedicated job must explicitly apply **ad-hoc** signing (identity `-`,
no developer identity/keychain credential or Apple timestamp) and inspect the
result. No distribution signature or notarization is proposed.

```sh
native_host_app='src-tauri/target/debug/bundle/macos/TalkQTE Synthetic Acceptance.app'
codesign --force --sign - --timestamp=none --options runtime \
  --entitlements src-tauri/native-acceptance.entitlements.plist "$native_host_app"
codesign --verify --deep --strict --verbose=2 "$native_host_app"
plutil -extract CFBundleIdentifier raw "$native_host_app/Contents/Info.plist"
codesign -d --entitlements :- "$native_host_app" > effective-host-entitlements.plist
codesign -d --verbose=4 "$native_host_app"
```

Required exact results: CFBundleIdentifier `com.talkqte.native-acceptance`, private
bundle/executable/embedded local assets, debug source identity, effective
`com.apple.security.app-sandbox=true` and **no other entitlement key**, especially
no network client/server, audio input, calendar/contacts, automation, keychain
access groups or file-access exceptions. Inspect generated ACL manifests and
embedded config against the 28-command reviewed list; no credentials, capture,
provider status, export, updater or arbitrary path command. `live_status` must be
absent because its ordinary implementation probes keychain presence. Preserve
config/entitlement/ACL, Cargo.lock, source and signed archive hashes. A normal
release must never include the host feature or fixture capability.

Both feature selection and entry routing need source/compile confirmation:
`run()` has mutually exclusive cfg branches; the host initializes fresh stores
and cannot call ordinary `run_application` on failure. The normal Start/Resume
construction branch is cfg-excluded; the host branch installs only its fictional
engine via the existing Runtime admission core. The four fixture functions and
module are cfg-absent from ordinary/release builds. Rust compilation and effective
artifact checks remain unperformed; source/config tests alone are not this proof.

If effective signing/sandbox enforcement cannot be demonstrated, or macOS rejects
the ad-hoc sandboxed host, record the concrete entitlement/provisioning blocker.
Do not launch an unsigned/unbundled/unsandboxed substitute. The correct next action
is coordinator review of an isolated test environment/artifact route, not owner
credentials or normal Start.

## Separate native execution clearance

After the coordinator reviews source, bundle/config/ACL/signature evidence and
resource scheduling, separately authorize a bounded launch on a dedicated
synthetic OS account/VM/test desktop. Existing placement code reads frontmost
app/window geometry through NSWorkspace/CGWindowList; the owner's normal meeting
desktop is outside this scope. A private identifier/path shape by itself does not
prove isolation. No install, OS permission prompt, personal keys, real recording,
provider service, owner-store migration or owner-app termination is needed.

Retain the signed artifact hash, PID/build identity, synthetic receipt and
`observations.ndjson`; record native window, warning/VoiceOver and playback results
separately. Restart only the known test process with its own receipt ID. No launch
command is executed or approved by this document. Cleanup may remove only that
receipt's verified fixture after evidence is retained and cleanup is authorized;
no owner or shared cache deletion. Independent lab work remains outside this artifact workflow.

## Prepared workflow behavior and dispatch review

The manual job checks out the GitHub-supplied dispatch SHA, never an input-selected
revision. A literal inline gate checks the full expected source against both HEAD
and GITHUB_SHA before any repository helper executes. Always-cleanup/upload also
require that gate's successful output. Platform `cache-mode: read` constrains the
cache token independently of contents permission or action save flags. It records
workflow/source/config/lock hashes, and requires macOS Arm,
15 GiB initial free, one compiler job and 30 minutes. A one-second resource sampler
runs across dependency-cache steps. The foreground checks resource/watcher health
throughout each owned child command, including immediately after spawn. WNOWAIT
observes completion without reaping the leader; its PID remains reserved through
the final guard and group cleanup even if a live descendant outlasts it. A breach
at 6 GiB or load above20 terminates only that command's new process group with
bounded TERM → KILL escalation and reaps its child; no cross-process PID-publication
race is used. The 1 GiB early-stop
headroom precedes the required 5 GiB floor. A breach during an action cache restore
fails the following gate; it cannot be accepted as a passing resource result.
Sampling is evidence of observed bounds, not an instantaneous filesystem quota.
The sampler is bounded/stopped by the job and uses no lab/watch process.

Cargo runs locked/offline. REMOVE_UNUSED_COMMANDS points to the reviewed config
root so the compiler emits an allowed-command receipt. Verification requires a
fresh exact-source/debug build-script output and exactly host28 plus core event
listen/unlisten, not merely a source manifest or the unrelated list of all
capability files. App identity/name, effective signed entitlements, ad-hoc
signature and all app-file/archive hashes are asserted. Any verification/resource
failure withholds/removes only this job's own archive; logs remain. Total uploaded
evidence/archive is capped at150 MiB and no target directory is uploaded. A success
means build/signature/composition inspection only, with nativeAcceptance=false.

After the coordinator reviews the final branch/workflow SHA, the proposed one-off
command is `gh workflow run native-acceptance.yml --ref cb/native-acceptance-host
-f expected_source_sha=<full-reviewed-head>`. It is not executed here. GitHub may
require a new manual workflow to be registered on the default branch before it
can accept a branch-ref dispatch. If read-only workflow lookup reports404, that
is a registration blocker for coordinator review, not permission to merge the
composed capability, modify release.yml, trigger another workflow or dispatch an
alternative. A separately reviewed fail-closed registration-only file on main can
register the same path without host code. Protected-tag enforcement needs its own
review: a normal lightweight tag is mutable and must not be called immutable.

## Saved-turn fixture acceptance boundary

The fixed seed is source-only. After a separately reviewed build and exact
artifact/isolation approval, one fresh receipt can manually generate the fixed
32-second two-track fixture through the existing encoder. This is not a packaged
media download or an arbitrary fixture input. Its irreversible marker refuses
restart before Store cleanup; failed material is retained. Do not use a seeded
receipt for live/fault/recovery cases. Keep the worker after timeout and report
unknown native cleanup rather than killing an SDK call or retrying generation.

A future measured resource/launch packet must account for encoding, the 2 MiB
between-call track cap, existing 64 MiB/512-entry root cap, dedicated synthetic
desktop and the retained worker's possible unbounded SDK latency. The 30-second
publication deadline is not a native-call timeout. No current claim is made that
the real webview decodes past 29 seconds, plays the 10–28 grouped turn or announces
controls. These are the 643 HTML acceptance checks; D2/output-host activation is
not required for that journey and is not authorized by this host source.
