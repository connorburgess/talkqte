# macOS release path

Status: 24 November 2026. **No signed, notarized or installable release exists.** Nothing here has been run with a Developer ID certificate, sent to Apple's notary service, or installed on a clean Mac. Everything that needs no credentials is scripted: once the owner's Apple credentials are in the environment, [`npm run release`](#24-sign-notarize-staple-package-verify-npm-run-release) builds, signs, notarizes, staples, packages and verifies the download in one command, and CI does the same from repository secrets. On 10 December 2026 the owner deferred Developer ID signing and notarization until the app is ready for other people; nobody else uses it yet, so the **Owner** steps below are deferred by decision, not waiting on the owner. This page records what the repository already settles, what a script can check today, and the exact steps left for the owner. It supports the open roadmap item "Prove a signed, notarized installation and a recoverable upgrade on a clean supported Mac"; that item stays open until every step below marked **Owner** has recorded evidence.

Each step has one of three states:

- **In place:** configured in the repository and checked by the pre-flight or by CI.
- **Scriptable now:** a command exists and needs no credentials, but its release-level result needs an artifact only the owner can produce.
- **Owner:** needs the Apple Developer account, the signing certificate, a clean Mac, or a decision.

## Current state

Historical snapshot. For current [meeting storage and recovery](meeting-history.md#keeping-a-meeting), use the upgrade checks below.

Read from `main` at `83e5223`, from one release build made with `npm run release -- --adhoc`, and (for the bundle contents) from an earlier debug build.

| Subject               | State                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Bundle identifier     | `com.talkqte.desktop` in `src-tauri/tauri.conf.json`. It names the data folder and the microphone permission record, so it must not change between releases.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Version               | `0.1.0`, stated separately in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`. The bundle takes its version from `tauri.conf.json`. Nothing kept them equal before the pre-flight.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Entitlements          | `src-tauri/Entitlements.plist` requests `com.apple.security.device.audio-input` (hardened-runtime microphone access) and `com.apple.security.personal-information.calendars` (hardened-runtime EventKit Calendar access for the opt-in agenda and pre-call prompts). Nothing else is needed outside the App Sandbox, which TalkQTE does not use: ScreenCaptureKit application audio needs no entitlement (macOS asks for Screen & System Audio Recording instead, and has no usage-description key for it); the provider keys are generic passwords in the login keychain, which need no keychain entitlement; network access is restricted only inside the sandbox. A menu bar item and a login item registered with `SMAppService.mainApp` need none either. Embedded by `npm run release`.                                  |
| Hardened runtime      | `npm run release` signs with `--options runtime` itself; Tauri's own signing is switched off for the build. Observed on the ad-hoc copy (`flags=0x10002(adhoc,runtime)`), which started and ran with it. Not yet observed under a Developer ID signature.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Permission text       | `src-tauri/Info.plist` supplies `NSMicrophoneUsageDescription`: the microphone is used only after you start it, to show whether there is input and, during a live session you start, to transcribe speech; TalkQTE does not save audio unless the local audio recording is turned on in Settings, which keeps it only on this Mac; it sends audio to Deepgram, with your own key, only after you approve that for the session. The last part is out of date: an ordinary build sends audio as soon as the person starts a session, to Deepgram or ElevenLabs, whichever they chose. It also supplies `NSAudioCaptureUsageDescription` for the System Audio Recording Only prompt at the first live session. No ordinary build asks for Screen & System Audio Recording. Neither prompt has been seen on a clean Mac.                                                                                                                                |
| Minimum macOS         | `14.0` in the configuration, matching the [agreed first supported setup](budgets.md#proposed-first-supported-setup). The builds inspected on this page were made while it was `13.0`; no bundle built with `14.0` has been inspected here, and no macOS 14 system has run the app.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Bundle targets        | `app` only in `tauri.conf.json`. `npm run release` makes the disk image and the zip itself, from the signed and stapled app, with `SHA256SUMS` and a manifest.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Live transcription    | With the person's own Deepgram and Anthropic keys, a release transcribes through Deepgram and asks the Anthropic API for cues once the session review is approved ([cloud transcription](cloud-transcription.md), [cue decisions](own-key-cues.md)). Without them it refuses a live start and names the missing key. The development `cloud-transcription` feature, which only points a launch at a token file, is refused by the pre-flight. On-device transcription (`local-whisper`) was removed on 16 November 2026.                                                                                                                                                                                                                                                                                                       |
| Updater               | `tauri-plugin-updater` and `tauri-plugin-process` are wired to `https://github.com/connorburgess/talkqte/releases/latest/download/latest.json` with `updates.rs` deferral enforced in Rust and **Settings → Updates** in the notebook. No minisign signing key is committed in the repository (`pubkey: ""`), so unkeyed builds report `"Automatic updates are not set up for this copy of TalkQTE yet."` cleanly without network calls; signed releases inject the public key and generate `.app.tar.gz`, `.sig`, and `latest.json`. See [updates](#updates).                                                                                                                                                                                                                                                                 |
| Third-party notices   | `src-tauri/THIRD-PARTY-NOTICES.txt`, generated by `npm run notices` and placed in the bundle at `Contents/Resources/`; see [third-party notices](#third-party-notices).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Data on disk          | The settings file, `~/Library/Application Support/com.talkqte.desktop/settings.json` (format version 1, preferences only, mode 600), and an export you save. Session notes, live transcripts and the Granola connection live in memory only ([privacy](../PRIVACY.md)). If the person connects Fireflies and scans, its meetings, including transcripts, are stored in `integrations/fireflies/` there until **Delete local Fireflies archive** or removal of the folder ([Fireflies app sync](fireflies-app-sync.md#deleting-the-local-archive)). A speech model downloaded by an earlier development build stays at `~/Library/Application Support/com.talkqte.desktop/models/ggml-tiny.en.bin`; the app no longer reads or deletes it, and the person can delete the `models` folder ([model delivery](model-delivery.md)). |
| Keychain              | Provider keys the person adds are generic passwords under the service `app.talkqte.provider-key` (accounts `deepgram`, `anthropic`) in the login keychain. They outlive the app; see [uninstall](#10-uninstall).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| CI                    | `.github/workflows/release.yml` builds the download on a tag, on manual dispatch and on pull requests that touch the release path, and uploads it as a workflow artifact; signing and notarization run only when their [secrets](#ci) exist.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Other per-app folders | The system web view and macOS create `~/Library/WebKit/com.talkqte.desktop`, `~/Library/Caches/com.talkqte.desktop` and `~/Library/Preferences/com.talkqte.desktop.plist`. Their presence was seen on the development Mac; the app's own code writes nothing there.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Earlier measurements  | A release bundle with the former `local-whisper` feature (removed 16 November 2026), ad-hoc signed, arm64: 15.3 MiB, 4.7 MB zipped ([operating estimates](operating-estimates.md#measured)). Disk image, universal and notarized builds were not measured. [Platforms](platforms.md) records Windows and Ubuntu builds only; it has no macOS installation evidence.                                                                                                                                                                                                                                                                                                                                                                                                                                                            |

### What the debug bundle contains

`npm run tauri -- build --debug --bundles app` on an Apple M5 Pro (macOS 26.4, arm64), without the former `local-whisper` feature:

| Item                | Observation                                                                                                                                                                                          |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Files               | `Contents/Info.plist` (1,208 bytes), `Contents/MacOS/talkqte` (48,221,528 bytes), `Contents/Resources/icon.icns` (48,211 bytes). Nothing else.                                                       |
| Size                | 48,270,947 bytes (46.0 MiB). This is a debug build; it is not a download size.                                                                                                                       |
| `Info.plist`        | Identifier, version `0.1.0`, minimum macOS (`13.0` at that commit) and the microphone text all matched the configuration.                                                                            |
| Executable          | arm64 only; `LC_BUILD_VERSION` minimum macOS 13.0 at that commit.                                                                                                                                    |
| Signature           | Ad-hoc and applied by the linker to the executable only: no sealed resources, no bound `Info.plist`, no team, no hardened runtime, no entitlements. `codesign --verify --deep --strict` fails on it. |
| Build-machine paths | The executable contains paths under the building user's home folder (from compiler panic locations and debug information). See step 1.                                                               |
| Frontend            | Embedded in the executable; no loose web files, source maps or model weights are in the bundle.                                                                                                      |

A second debug build after the notices were added also carries `Contents/Resources/THIRD-PARTY-NOTICES.txt` (515,708 bytes), identical to the repository's copy.

A copy signed ad-hoc with `--options runtime` and the entitlements file carried exactly the one requested entitlement. That confirms the entitlements file is well formed. It is not Developer ID signing.

## Pre-flight script

`scripts/release-preflight.mjs` signs nothing, uploads nothing and never launches the app. The configuration, bundle and `--expect signed` checks work offline. `--expect notarized` runs `xcrun stapler validate`, which asks Apple's ticket service about the artifact, and `spctl`, which may also go online.

```sh
npm run check:release                                             # configuration only
node scripts/release-preflight.mjs path/to/TalkQTE.app            # plus a built bundle
node scripts/release-preflight.mjs --expect signed path/to/TalkQTE.app
node scripts/release-preflight.mjs --expect notarized path/to/TalkQTE.app
```

It exits 0 when every check passes, 1 when any fails (each failure names the check and the reason), and 2 for a usage error.

| Check                      | Fails when                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Version                    | The five version files (six places, counting both entries in `package-lock.json`) disagree, or the version is not `MAJOR.MINOR.PATCH`; with a bundle, when its `Info.plist` differs.                                                                                                                                                                                                                                                                                                                                                    |
| Bundle identifier          | It is not a reverse-domain name or ends in `.app`; with a bundle, when its `Info.plist` differs.                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Signing configuration      | A signing identity is committed in `tauri.conf.json`, the hardened runtime is turned off, or a `tauri.macos.conf.json` appears (Tauri would merge it and this check does not read it).                                                                                                                                                                                                                                                                                                                                                  |
| Development features       | The crate's default features or `build.features` in `tauri.conf.json` switch on a development feature (`native-audio-spike`, `timing-log`, `claude-cli`, `lab-evaluator` or `cloud-transcription`), directly or through another feature; with a bundle, when its executable carries the development-feature marker. ScreenCaptureKit is no longer a marker: every macOS build links it, although only the development launch settings reach it. A release build with `native-audio-spike` does not compile (`compile_error!` in `src-tauri/src/lib.rs`). |
| Entitlements               | The file requests anything beyond the reviewed list (audio input, camera, and calendars), or an entitlement lacks its usage description (`NSMicrophoneUsageDescription` / `NSCameraUsageDescription` / `NSCalendarsFullAccessUsageDescription`).                                                                                                                                                                                                                                                                                        |
| Usage descriptions         | The bundle's permission texts are missing, empty, extra, or differ from `src-tauri/Info.plist`.                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Updater                    | One is configured without an https endpoint and a public key. With none configured it prints a note.                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Third-party notices        | The notices file is missing, was generated from other lockfiles, or is not placed in the bundle; with a bundle, when its copy is missing or differs from the repository's.                                                                                                                                                                                                                                                                                                                                                              |
| Development-only files     | The bundle holds source maps, source files, environment files, keys, certificates or profiles, logs, debug symbols, databases, speech model weights (a guard kept from the removed on-device transcription), or a link that is absolute or leads outside the bundle.                                                                                                                                                                                                                                                                    |
| Size                       | The bundle is over a tripwire: 80 MiB by default, 40 MiB for `--expect signed` or `notarized`. These catch a debug build or a bundled model; they are not budgets.                                                                                                                                                                                                                                                                                                                                                                      |
| Architectures              | The executable needs a newer macOS than the bundle declares.                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Signature (`signed`)       | It is not Developer ID Application, its certificate chain does not meet Apple's Developer ID requirement, it has no team, hardened runtime or secure timestamp, it fails `codesign --verify --deep --strict`, or its embedded entitlements differ from the file.                                                                                                                                                                                                                                                                        |
| Notarization (`notarized`) | `xcrun stapler validate` fails, or `spctl` does not answer `Notarized Developer ID`.                                                                                                                                                                                                                                                                                                                                                                                                                                                    |

A plain bundle check notes how many home folders of the build machine appear in the executable (the names are not printed). With `--strict-paths`, and always with `--expect signed` or `notarized`, any such path is a failure.

Limits: the signature and notarization checks read the output of `codesign`, `stapler` and `spctl` on the Mac that runs them. Their tests use fictional tool output, and the signature fields and the Developer ID requirement were compared once against an installed third-party application. No TalkQTE artifact has ever passed `--expect signed` or `--expect notarized`. A Mac with developer tools is not a clean Mac, so a pass here does not replace step 5. In a restricted sandbox `codesign` reports the signing authority as unavailable and `--expect signed` fails; run it in an ordinary terminal.

CI runs the script's tests in the frontend job. The macOS Checks job retains
default and development-feature debug Rust tests and all Clippy checks, then uses
`npm run build:release -- --bundles app` to package the existing optimized release
profile with build paths remapped and development-feature inputs rejected. It
preflights that unsigned bundle with `--strict-paths --max-size-mib 40`: all current
privacy, resource, marker, architecture and configuration checks still apply.
The job holds no signing secret, makes no Developer ID signature, and publishes
no release. Windows coverage is unchanged.

### CI packaging size policy (29 November 2026)

This deliberately retires the **80 MiB debug packaging tripwire in the macOS
Checks job**, rather than claiming debug size has improved. The constants in the
preflight tool remain 80 MiB for default bundle inspection and 40 MiB for signed
or notarized artifacts; manual/default inspection behavior is unchanged. CI now
explicitly enforces the existing 40 MiB ceiling even for its unsigned
release-profile artifact, preserving a hard production-growth and accidental
debug/model-inclusion check.

[Commit 60723ee](https://github.com/connorburgess/talkqte/commit/60723ee) introduced
the original tripwires using a 46.0 MiB debug and 15.3 MiB release measurement and
applied the 80 MiB default to debug CI. Fireflies activation later moved the debug
bundle from 79.00 to 80.28 MiB without changing resources, dependencies, frontend
assets or profile. The failing debug gate was real, not a mistaken expectation.
[Diagnostic run 46208879229](https://github.com/connorburgess/talkqte/actions/runs/46208879229)
measured an 83,552,056-byte executable, including 45,858,816 bytes in LINKEDIT;
that observation alone cannot attribute the entire growth to symbols because
historical section measurements are unavailable.

[Unsigned release run 46209764215](https://github.com/connorburgess/talkqte/actions/runs/46209764215)
passed packaging/preflight at **25.79 MiB**. Its PR merge commit
`c66d3478ae406a4a5785c9944076bcb8856b97f6` and source head
`e8a5a56f9035880fd17844c2ead98c817d93450c` have the identical tree
`c92ba2e11ed7f40a7ba15d42c03ffa67d15638e5`. Signing/notary setup and release
publication were skipped. This is hosted artifact evidence, not installed,
Developer ID, notarization, account or clean-machine acceptance.

The tradeoff is an additional optimized compilation after debug tests: that
release measurement took about 4 minutes 18 seconds of Cargo build time, with
runner/cache variation expected. No Cargo profile, stripping setting, signing
rule, publication guard or release ceiling changes. Debug bundle total growth is
no longer a blocking guarantee of this job; Rust debug tests remain, and the
actual release bundle has a stricter measured size gate.

## Steps

| #   | Step                          | State                      | What exists, and what is left                                                                                                                                                                                                                                                                                                                                        |
| --- | ----------------------------- | -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Build a release candidate     | In place                   | `npm run release` builds it through `npm run build:release`. One release build made on 24 November 2026 (above).                                                                                                                                                                                                                                                     |
| 2   | Sign with Developer ID        | Scriptable now, then Owner | `npm run release` signs with the hardened runtime, timestamp and entitlements and checks the team; exercised ad-hoc. Needs Apple Developer Program membership and a Developer ID Application certificate.                                                                                                                                                            |
| 3   | Notarize                      | Scriptable now, then Owner | Scripted with `notarytool submit --wait`, Apple's log saved on rejection; tested with fictional notarytool output. Needs notary credentials for the same team. No submission has been made.                                                                                                                                                                          |
| 4   | Staple, package and verify    | Scriptable now, then Owner | Stapling, the disk image, the zip, checks of both downloads, Gatekeeper and checksums are scripted; all but stapling and Gatekeeper were run ad-hoc.                                                                                                                                                                                                                 |
| 5   | Install on a clean Mac        | Owner                      | Needs a Mac that has never held developer tools or TalkQTE. [Checklist](#clean-mac-checklist).                                                                                                                                                                                                                                                                       |
| 6   | First launch and permissions  | Owner                      | The microphone text is in the bundle (checked). The prompts, refusal and recovery on a clean Mac have not been observed.                                                                                                                                                                                                                                             |
| 7   | Upgrade with data migration   | Owner                      | Needs two signed candidates. The [data snapshot](#data-snapshot) script gives the before-and-after comparison; every file in the data folder has a fixture in the shape earlier builds wrote, read by current `main` ([data written by earlier builds](#data-written-by-earlier-builds)), and newer-version refusal ([recoverable upgrades](#recoverable-upgrades)). |
| 8   | Update deferral during a call | Designed and tested, off   | The rule and its tests are in `src-tauri/src/updates.rs`; no updater uses it yet. See [updates](#updates).                                                                                                                                                                                                                                                           |
| 9   | Rollback                      | Owner                      | Reinstalling the previous candidate is the route; not tried.                                                                                                                                                                                                                                                                                                         |
| 10  | Uninstall                     | Owner                      | What is left behind and how to remove it is listed in the [checklist](#10-uninstall); not tried.                                                                                                                                                                                                                                                                     |

### 1. Build

```sh
npm ci
npm run notices && git diff --exit-code src-tauri/THIRD-PARTY-NOTICES.txt   # regenerate; commit any change first
npm run check:release
npm run release            # or: npm run build:release -- --bundles app, for the bundle alone
```

A release uses no optional Cargo features, so the third-party notices cover the default build. Such a build has live transcription only with the person's own keys. Never build a candidate with a development feature: `native-audio-spike`, `timing-log`, `claude-cli`, `lab-evaluator` or `cloud-transcription`. The build script and the pre-flight configuration check refuse all five. Two need extra explanation: `native-audio-spike` adds launch settings that capture one named application without a click in the notebook, and `timing-log` can write recognized transcript text to a file for [lab runs](real-app-lab.md#timing-log). `npm run build:release` refuses before building (exit 2) when anything asks for any of them: a `--features`/`-f` list, cargo arguments after `--` (including `--all-features`), an inline or file `--config`, `TAURI_CONFIG`, `RUSTFLAGS`, or the crate's default features and `tauri.conf.json`. The pre-flight fails a configuration that switches any of them on. The pre-flight also fails a bundle whose executable carries the development-feature marker that `native-audio-spike` compiles in, which covers a debug bundle built by hand with that feature; a release build with it fails to compile. Until 24 November 2026 it also treated ScreenCaptureKit as a marker; every macOS build now links it, so it no longer means anything. A bundle built by hand with `timing-log` carries no marker; only the build script and configuration checks catch that feature. An executable the check cannot read as Mach-O is noted for a plain bundle check and fails `--expect signed` or `notarized`.

The result is arm64 only when built on Apple silicon, which matches the [proposed supported setup](budgets.md#proposed-first-supported-setup); a universal build is a separate, unmeasured choice.

`npm run build:release` (`scripts/release-build.mjs`) passes its arguments to `tauri build` and adds three things. It stops if the third-party notices are out of date. It tells the Rust and C compilers to record neutral paths (`/build/home`, `/build/cargo`, `/build/talkqte`, `/build/target`) in place of the home folder, Cargo's folder, the checkout and the build folder, because a plain build embeds the dependency sources' full paths, which on a personal Mac publishes the account's home-folder name. It then runs the pre-flight on the finished bundle with build paths treated as a failure. It asks cargo for the build folder, refuses a bundle that this build did not write, and stops before building if the home, Cargo, checkout or build folder has a space in its path. It supplies no signing identity or credential.

Checked on 13 November 2026 with `npm run build:release -- --bundles app` (release profile, arm64, without the former `local-whisper` feature): the 15.6 MiB bundle's executable contained no path under a home folder, the checkout or the build folder, and 523 remapped `/build/cargo/` dependency paths; the earlier plain debug build contained 719 home-folder paths. Not checked: a checkout that itself lives under the home folder, which the same remap rules are expected to cover.

The script's own safeguards were then run end to end on 13 November 2026 with a debug build in a separate build folder (`npm run build:release -- --debug --bundles app`, arm64), which was deleted afterwards:

| Run                                               | Result                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| First build                                       | Built and bundled, then stopped at the pre-flight with exit 1: the executable still held 12 home-folder paths, all to the Rust toolchain's standard-library archives, and 753 references to the build folder. These are the linker's debugging records of object files, which path remapping does not change. The dependency sources were remapped (1,213 `/build/cargo/` and 259 `/build/talkqte/` paths, none under the checkout). |
| Same command again, nothing changed               | `tauri build` rebuilt the frontend and recompiled the app crate anyway. Both `Contents/Info.plist` and the executable in the bundle were new files written during the run, so the freshness check passed. The same pre-flight failure followed.                                                                                                                                                                                      |
| `--debug --no-bundle`, leaving the earlier bundle | Exit 1 before any pre-flight: the bundle "was not written by this build". Its `Info.plist` and executable still carried the previous run's times.                                                                                                                                                                                                                                                                                    |
| Build folder with a space in its path             | Exit 2 before compiling, naming the target folder; the folder was not created.                                                                                                                                                                                                                                                                                                                                                       |

So a debug build cannot pass the build-paths check, and the script says so when it fails one; release builds strip those records, as the release build above showed. Because both files are rewritten on every run, the script now requires each of them to be newer than the build's start, where it previously accepted either.

### 2–4. Sign, notarize, staple, package, verify: `npm run release`

`npm run release` (`scripts/release.mjs`) runs every step from the checkout to the two files a person downloads, in this order, and stops at the first failure with the step's name:

1. Builds the bundle with `npm run build:release -- --bundles app --no-sign`, with every variable that would make Tauri sign or notarize by itself removed from the build's environment, so the script alone decides what is signed.
2. Copies the bundle to a work folder and signs the copy: `codesign --force --options runtime --entitlements src-tauri/Entitlements.plist --timestamp --sign "$APPLE_SIGNING_IDENTITY"`. The hardened runtime and the secure timestamp are always set; there are no nested executables or frameworks to sign first.
3. Verifies it with `codesign --verify --deep --strict`, the pre-flight's `--expect signed`, and checks that the signature's team is `APPLE_TEAM_ID`, so a certificate belonging to another team on the same Mac is refused even if named by mistake.
4. Zips the app, submits it with `xcrun notarytool submit --wait`, reads the verdict from notarytool's JSON, and on any verdict but `Accepted` saves Apple's log to `notary-log-app.json` and stops. Then `xcrun stapler staple` and `stapler validate` on the app, so the copy a person drags out opens without a network.
5. Packages the stapled app twice: `TalkQTE_<version>_<arch>.zip` (`ditto -c -k --sequesterRsrc --keepParent`) and `TalkQTE_<version>_<arch>.dmg` (`hdiutil create -format UDZO` with the app and a link to Applications). The disk image is signed, notarized and stapled in its own right.
6. Verifies what a person receives: the app as unpacked from the zip and as found in the mounted disk image, each with `codesign --verify` and the pre-flight's `--expect notarized` (which runs `stapler validate` and `spctl`), then `spctl --assess --type open` on the disk image.
7. Writes `SHA256SUMS` and `TalkQTE_<version>_<arch>.manifest.json` (version, identifier, architecture, mode, commit, team, and each file's size and SHA-256).

The files go to `src-tauri/target/release-artifacts/` (or `--out DIR`). It refuses before building (exit 2) when the credentials for the chosen mode are missing or partial, when `APPLE_SIGNING_IDENTITY` is not a Developer ID Application identity of `APPLE_TEAM_ID` or is not in the keychain, and when the checkout has uncommitted changes.

| Command                                    | Result                                                                                                                                                                                                                                                                                                                                                                                       | Needs                                      |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| `npm run release -- --dry-run`             | Prints every command it would run, with credentials shown as placeholders; builds, signs and sends nothing. Exit 2 lists what is missing.                                                                                                                                                                                                                                                    | Nothing                                    |
| `npm run release`                          | The release: Developer ID, notarized, stapled.                                                                                                                                                                                                                                                                                                                                               | Signing identity, team, notary credentials |
| `npm run release -- --no-notarize`         | Developer ID signature only. Files are named `…_not-notarized`; Gatekeeper refuses them on another Mac.                                                                                                                                                                                                                                                                                      | Signing identity, team                     |
| `npm run release -- --adhoc`               | Ad-hoc signature with the hardened runtime and entitlements. Exercises the steps; files are named `…_adhoc-not-for-release`.                                                                                                                                                                                                                                                                 | Nothing                                    |
| `npm run release -- --local-identity SHA1` | Signed with a code-signing identity on this Mac (by SHA-1), the hardened runtime, entitlements and a fixed designated requirement `identifier "com.talkqte.desktop" and certificate leaf = H"<sha1>"`, verified with `codesign -R`. For the owner's own installs: the Keychain and macOS privacy settings keep recognising each new build. Files are named `…_local-signed-not-for-release`. | A local identity's SHA-1                   |
| `npm run release -- --unsigned`            | The linker-signed bundle as built, packaged. What CI uploads without secrets; files are named `…_unsigned-not-for-release`.                                                                                                                                                                                                                                                                  | Nothing                                    |

`--app PATH` packages an existing bundle instead of building; `--universal` builds `universal-apple-darwin` (needs `rustup target add x86_64-apple-darwin`, and the [third-party notices](#third-party-notices) cover arm64 only, so a universal release needs them extended first).

Only an `npm run release` without a mode flag is a release. Neither an ad-hoc signature nor the local self-signed "TalkQTE Development" certificate is a signed release: macOS refuses both on any other Mac. The difference for the owner's own Mac is identity across updates: an ad-hoc build's designated requirement is its own code hash, so every build is new code to the Keychain (one dialog per saved key) and to privacy settings; a `--local-identity` build keeps the same requirement, so after one last round of dialogs, later builds signed with the same certificate are not asked again.

#### Credentials, and where each is entered

Nothing is committed. The script reads them from the environment of the shell that runs it; CI reads them from repository secrets (see [CI](#ci)).

| Variable                                                  | What it is                                                                                                                                                                                                                                                                                                                               |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `APPLE_SIGNING_IDENTITY`                                  | The Developer ID Application certificate's name, `Developer ID Application: <Name> (<TEAMID>)`, or its SHA-1 from `security find-identity -v -p codesigning`. The certificate and its private key must be in the login keychain (or `APPLE_KEYCHAIN`). Created in the Apple Developer account under Certificates, by the Account Holder. |
| `APPLE_TEAM_ID`                                           | The ten-character team ID (Apple Developer account, Membership details). The signature must carry it.                                                                                                                                                                                                                                    |
| `APPLE_NOTARY_PROFILE`                                    | For a person's Mac: the name of a profile made once with `xcrun notarytool store-credentials talkqte-notary --apple-id <Apple ID> --team-id <TEAMID>`, which asks for an app-specific password (made at account.apple.com, Sign-In and Security) and stores it in the keychain.                                                          |
| `APPLE_API_KEY`, `APPLE_API_ISSUER`, `APPLE_API_KEY_PATH` | For CI, or instead of the profile: an App Store Connect API key with the Developer role (App Store Connect, Users and Access, Integrations): its key ID, the issuer ID, and the path of the downloaded `AuthKey_<id>.p8`.                                                                                                                |
| `APPLE_KEYCHAIN`                                          | Optional: a keychain other than the default search list that holds the identity (CI sets it).                                                                                                                                                                                                                                            |

`APPLE_ID` with `APPLE_PASSWORD` is refused, because notarytool would receive the password on its command line, where other processes can read it; store it in a profile instead.

#### Checked without credentials, 24 November 2026

`npm run release -- --adhoc` on an Apple M5 Pro (macOS 26.4) at `83e5223` with this change applied: one release build (`--bundles app --no-sign`), then every step except notarization, stapling and Gatekeeper, exit 0.

| Item                  | Observation                                                                                                                                                                                       |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Bundle                | 19.2 MiB, arm64 only, minimum macOS 14.0; build-path, development-feature and notices checks passed.                                                                                              |
| Signature on the copy | `flags=0x10002(adhoc,runtime)`: the hardened runtime is set; sealed resources; `Info.plist` bound; no team. `codesign --verify --deep --strict` passed.                                           |
| Entitlements embedded | Exactly `com.apple.security.device.audio-input`.                                                                                                                                                  |
| Downloads             | Disk image 7,617,024 bytes, zip 5,933,116 bytes; both checked after unpacking and mounting; `SHA256SUMS` and the manifest written.                                                                |
| Gatekeeper            | `spctl --assess --type execute` answers `rejected`, as it must for an ad-hoc signature.                                                                                                           |
| Launch                | The app unpacked from the zip, with the hardened runtime, started and kept running for 10 seconds with nothing on its output, then was stopped. The window and the microphone were not exercised. |

A real Developer ID signature, notarization, stapling and Gatekeeper's acceptance have not been run: they need the owner's credentials.

### CI

`.github/workflows/release.yml` runs `npm run release` on a `v*` tag, on manual dispatch, and on pull requests that change the release scripts, the workflow, the entitlements, `Info.plist` or `tauri.conf.json`. It uploads the disk image, zip, manifest and `SHA256SUMS` as a workflow artifact kept for 14 days. It never creates a tag or a GitHub Release and publishes nothing. A tag must equal the version in `tauri.conf.json`.

Its mode follows the secrets it can see. Pull requests never see secrets, so they always build `--unsigned`.

| Secret                               | Contents                                                                                                                                           | Used for     |
| ------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------- | ------------ |
| `APPLE_CERTIFICATE`                  | The Developer ID Application certificate and private key exported from Keychain Access as `.p12`, base64-encoded (`base64 -i cert.p12 \| pbcopy`). | Signing      |
| `APPLE_CERTIFICATE_PASSWORD`         | The password chosen for that `.p12` export.                                                                                                        | Signing      |
| `APPLE_SIGNING_IDENTITY`             | As above.                                                                                                                                          | Signing      |
| `APPLE_TEAM_ID`                      | As above.                                                                                                                                          | Signing      |
| `APPLE_API_KEY`                      | App Store Connect API key ID.                                                                                                                      | Notarization |
| `APPLE_API_ISSUER`                   | App Store Connect issuer ID.                                                                                                                       | Notarization |
| `APPLE_API_KEY_P8`                   | The text of `AuthKey_<id>.p8`.                                                                                                                     | Notarization |
| `TAURI_SIGNING_PRIVATE_KEY`          | Contents of the private minisign key generated by `npx tauri signer generate`.                                                                     | Updater      |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Password protecting the private minisign key (optional if generated without one).                                                                  | Updater      |
| `TALKQTE_UPDATER_PUBKEY`             | Public minisign key (contents of `.key.pub`) embedded at build time, unless set in `tauri.conf.json`.                                              | Updater      |

All four signing secrets give `--no-notarize`; those and the three notary secrets give a full release. When `TAURI_SIGNING_PRIVATE_KEY` is also present, `npm run release` builds `TalkQTE_<version>_<arch>.app.tar.gz` from the stapled app, signs it to `.app.tar.gz.sig`, and writes `latest.json`. On `v*` tag pushes, the `publish` job uploads all release assets to the GitHub Release. The certificate goes into a temporary keychain that is deleted at the end of the job, with the API key file. They are entered in the repository's Settings, Secrets and variables, Actions; a protected `release` environment that only the owner can approve would be stricter, and is an owner decision.

## Updates

Status: wired behind `tauri-plugin-updater` and `tauri-plugin-process`, targeting GitHub Releases (`latest.json`), and **unconfigured (`pubkey: ""`) in local and unsigned builds** until `TALKQTE_UPDATER_PUBKEY` and signing secrets are set on GitHub Actions.

### Generating and configuring the minisign keypair

1. Generate an update-signing keypair locally (never inside the repository):
   ```sh
   npx tauri signer generate -w ~/.tauri/talkqte.key
   ```
2. Add these GitHub Actions secrets in repository settings:
   - `TALKQTE_UPDATER_PUBKEY`: the generated public key string (embedded into `tauri.conf.json` during release builds).
   - `TAURI_SIGNING_PRIVATE_KEY`: the contents of `~/.tauri/talkqte.key`.
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: the key password (if protected).
3. Tag a release (`vX.Y.Z`). `.github/workflows/release.yml` embeds `TALKQTE_UPDATER_PUBKEY`, builds and notarizes the macOS app, packages and signs `.app.tar.gz` + `latest.json`, and uploads the release assets via `scripts/release.mjs`.

### Choice: the Tauri updater, reading a static feed

The updater uses [`tauri-plugin-updater`](https://v2.tauri.app/plugin/updater/) and [`tauri-plugin-process`](https://v2.tauri.app/plugin/process/):

- **Feed:** one static JSON file, `latest.json`: `version`, `notes`, `pub_date`, and per platform (`darwin-aarch64`, `darwin-x86_64`) a `url` and a `signature`. [`scripts/fixtures/update-feed.json`](../scripts/fixtures/update-feed.json) is a fictional example, and `src-tauri/src/updates.rs` validates the same format.
- **Artifact:** `TalkQTE_<version>_<arch>.app.tar.gz` and its `.sig` file, built by `scripts/release.mjs` from the notarized, stapled `.app` when `TAURI_SIGNING_PRIVATE_KEY` is present. The updater refuses any archive whose minisign signature does not match the compiled-in public key. That is in addition to, not instead of, Developer ID and notarization.
- **Hosting:** GitHub Releases (`https://github.com/connorburgess/talkqte/releases/latest/download/latest.json`), configured in `src-tauri/tauri.conf.json`. The pre-flight fails any non-HTTPS endpoint.

### Never during a call

The rule, in `src-tauri/src/updates.rs` and `src-tauri/src/update_commands.rs`, is that an update is never checked, offered, downloaded, installed, or restarted while anything is listening (`Runtime::update_hold`):

- a live session is starting, running, paused or still finishing (`live_session_open`, which the transcription-language setting already uses);
- the microphone is starting, on (including the microphone check without a session) or stopping, or its state cannot be read without waiting;
- an application's audio is being captured (`live_source`, `source_session`);
- voice dictation in Notes or Focus is starting, listening, or stopping (`dictation::Controller::is_active`).

Checks and installs are restricted to the `main` notebook window (`capabilities/main.json` and `main_only`), never the companion window. Lab runs never check for or install updates. An offer found then is held (`Deferral`), replaced only by a newer one, and shown once nothing holds it: after Stop, the next check gives it back. Nothing installs on its own; installation and the restart wait for the person's choice (**Download and restart**), and a restart is offered only when nothing holds. Checks happen at launch (when enabled) and when the person asks, never on a timer during a session. Tests cover each hold, the release after Stop, and a newer offer replacing a held one, against the fictional feed.

The restart starts the new copy while the old one is still closing, so the old copy first releases the Fireflies archive (`release_for_restart` in `src-tauri/src/fireflies_host/release.rs`). A page or setup in progress is cancelled and a confirmed deletion is allowed to finish. If that takes longer than 35 seconds, or something starts listening meanwhile, the app does not restart: the archive is reopened with scanning paused, and the person can try again. If a page or setup was cancelled, they have to connect Fireflies again. Tests cover this order without a real restart; it has not been observed with an installed update.

The menu bar does not change this. With **Keep running in the menu bar** on, TalkQTE can run for days with the notebook closed; the hold is read from the session, microphone and capture state, never from whether the notebook window is open, so a session or microphone left running behind a closed notebook still holds an offer. The menu bar item has no update action and its choices never start a check: "at launch" means a real launch, not reopening the notebook from the menu bar.

### Recoverable upgrades

- **Failed update:** the Tauri updater on macOS unpacks the new bundle to a temporary location and swaps it for the old one only after the archive's signature checks out; a failed download, a bad signature or an interrupted unpack leaves the old app in place and working. To be observed on the first two signed candidates (step 7), along with whether the swap needs the person's password when the app is in `/Applications` and they are not an administrator.
- **Settings file:** `~/Library/Application Support/com.talkqte.desktop/settings.json` carries `"version": 1`. A fixed version-1 file is read in a test (`a_version_1_file_reads_as_written` in `src-tauri/src/settings.rs`), so a later format must read or migrate it. A build that meets a newer version neither applies nor overwrites it, and Settings says so; only **Reset settings** removes it, so a rollback keeps the newer file intact. No signed release exists yet; files written by earlier development builds are covered below. The data snapshot comparison in step 7 covers that folder.
- **Kept meetings:** meetings the person chose to keep are files under `~/Library/Application Support/com.talkqte.desktop/meetings/` (`index.json` and one folder per meeting, [kept meetings](meeting-history.md)). Each file states format version 1; a version-1 fixture is read in a test, so a later format has to read or migrate it. A file from a newer format version is refused, not reset: the history is left intact, but the older app shows none of it and [saves no new meetings](meeting-history.md#keeping-a-meeting). Only Delete all meetings removes it. The format is still version 1, so today's older builds do read and rewrite these files, and [lose what they don't know](#going-back-to-an-older-build). The step 7 data snapshot covers that folder.
- **Keychain items:** provider keys are generic passwords under the service `app.talkqte.provider-key` (accounts `deepgram`, `elevenlabs`, `anthropic`, `openai` and `gemini`) in the login keychain. Access is granted to the app's designated requirement, which for a Developer ID signature is the bundle identifier and team, so it survives an update signed by the same team without a prompt. Changing the team, the bundle identifier, or moving between ad-hoc and Developer ID builds makes macOS ask the person to allow access again (the item itself is kept). To be observed in step 7.
- **Unsaved changes and recovery.** Updates wait for Stop. Quitting can lose unsaved changes. A live session may already have written an unencrypted recovery file even under **Ask each time**. Include recovery files and pending decisions in the step 7 comparison.
- **Permissions:** the microphone and System Audio Recording Only grants are tied to the bundle identifier and signature; expected to survive a same-team update, to be observed.

### Going back to an older build

What a person loses today, read from the source of the builds named here. No older build was run for this review; the text-free copy in the audio row was tried with `12a56d65` when #968 was made. TalkQTE gives no warning before any of it. Quit TalkQTE and copy the whole data folder first: that copy is the only way to get lost marks, pairs and commitments made from marked lines back, and putting it back drops whatever the older build saved since.

| What | Builds from before | What happens there | Before going back |
| --- | --- | --- | --- |
| **Marks** in saved meetings | #982 (`8b94ff65`) | They are not shown. All marks of a meeting are dropped when that build rewrites it: a rename, move or archive, an edit of its notes, speakers or commitments, or a resume. Marks in a recovery kept there are dropped too. | Nothing protects them except the copy. |
| **Pairs** in Since last time | #983 | They are not shown. All pairs, of every series, are dropped the first time that build writes the list, for example when it saves, renames, moves or deletes any meeting. The series stay. | Nothing protects them except the copy. |
| **Commitments made from marked lines** (`lineCommitments`) | #992 (`8cd16d1b`) | They are not shown. All of a meeting's are dropped when that build rewrites it: a rename, move or archive, an edit of its notes, speakers or commitments, removing a mark, an update or a resume. A meeting that build leaves alone keeps them, and they never point at other words: that build cannot change a transcript without rewriting the file. | Nothing protects them except the copy. |
| **Answers about a series suggested by the calendar** (`calendarSeries`) | #993 (`1b6a409f`) | Nothing is offered. All records are dropped the first time that build writes the list. Series already linked stay, in builds from #885. Back in a newer build, an event you said no to can be asked about once more, and later meetings of a linked event no longer join by themselves: after two more, TalkQTE offers to add them to that series only if one of them was put in it by hand, and otherwise offers a second series. | Nothing protects them except the copy. |
| **Choices for the next call** (`nextCall`) | #998 | They are ignored. The whole list is dropped the first time that build writes the list of meetings, for example when it saves, renames, moves or deletes any meeting, or changes a series. Back in a newer build the list is whole or empty, never wrong: that build cannot change notes, a commitment from notes or a series without writing the list, and a mark or a line it changed gives no row when [the choice is read again](meeting-history.md#choices-for-the-next-call). | Nothing to do. No page stores a choice yet, and when one does only the ticks are lost. |
| **Suggest a series for repeating meetings** and **Suggest speaker sides from attendees**, turned off | #993, and #662 for the attendee switch | `settings.json` is written from the settings that build knows, so the first settings change there drops the key. Back in a newer build the switch is on again. | Turn it off again after coming back. |
| **A long list:** `meetings/index.json` over 1 MiB | #981 (`7fe05bf3`) | Meetings looks empty and says that one could not be read, nothing new is saved, and recoveries are hidden. The files stay and open again in a newer build. **Delete all meetings** still deletes everything, so don't use it to clear the message. | Check the size of the file. Over 1 MiB, don't go back. |
| **A long deletion record:** `ids.json` over 1 MiB in `meetings.deletions` | #981 (`7fe05bf3`) | It counts as damaged. With no recovery waiting, the next launch sets it aside and starts an empty one, which no longer blocks late copies of meetings deleted before. | Check the size of the file. |
| **Audio that waits** for its saved meeting | #956 (`8c1a2680`) | The [text-free copy](meeting-history.md#audio-that-waits) that names it can be offered as an unsaved meeting. **Keep** replaces the saved transcript with nothing, and **Discard** deletes the audio. | Open each meeting that says its audio isn't in place yet, until `meetings/undecided` is gone. |
| **Unanswered recoveries** | #958 (`0f59ef67`) | One can be lost when another meeting is held. Before #956, a recovery with several recorded parts also plays at most the first. | Answer every **Unsaved meeting found**. |
| **A recovery whose saved meeting can't be read** | #972 (`06cf89be`) | It can be offered, and **Discard** there deletes that meeting's audio. | If `meetings/undecided` stays, it may hold [one TalkQTE can't offer yet](meeting-history.md#known-limits-after-a-crash). Don't go back. |
| **A first save that a crash interrupted** | #971 (`1eda35a7`) | The recovery is offered instead. After **Discard** there, a newer build [lists the meeting again](meeting-history.md#a-crash-during-the-first-save). | Open this build once, so that it finishes the save. |

Builds from before #885 also drop the series themselves, and those from before #886 drop confirmed commitments. Builds from #886 until #989 (`a38399b3`) write a resumed meeting's commitments into `recovery.json` again, and a recovery kept there as a separate meeting [repeats them](meeting-history.md#confirmed-commitments-rust-backend-and-notebook-ui). Nothing is lost by it. Builds from before #855 don't know the deletion record and can [offer deleted text again](../PRIVACY.md). Settings from a newer format are left alone, as above.

### Data written by earlier builds

Offline evidence for the data half of step 7. No signed release has shipped, but development builds since 24 November 2026 have written to the same data folder, and some were installed over one another. Each file below has a fictional fixture in the shapes those builds wrote, taken from the serializer at the named commits, and a Rust test that current `main` reads it without losing anything, applies today's defaults to what the build did not know, and does not panic. No test reads a real data folder.

| File (under `~/Library/Application Support/com.talkqte.desktop/`)            | Earlier shapes covered                                                                                                                                                                                                                                                                                                                                                     | Test                                                                                                                                                                                                |
| ---------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `settings.json`                                                              | 24 November, 25 November, 1 December and 9 December renders, including the retired `cueRunningList`, `mentionCues`, `keepRunningInMenuBar` and `callPrompt.enabled` keys                                                                                                                                                                                                   | `files_written_by_each_earlier_release_keep_their_choices` (`src-tauri/src/settings.rs`)                                                                                                            |
| `meetings/index.json` and `meetings/<id>/meeting.json`                       | One history holding meetings in the 24 November, 29 November (cue outcome counts whose last issue is the retired spend limit, edited and regenerated notes, named speakers), 1 December (resume gaps, focus, line ends, archive) and 6 December (cue outcome evidence before quiet reasons, speaker merges, live list) shapes, with a 26 November index without `hasNotes` | `meeting_history_upgrade_tests.rs`: all listed with none unreadable, each opened and exported with its content, and a rename, a folder move and a new meeting leave the others' files byte for byte |
| `meetings/recovery.json`                                                     | 1 December, before local recording added `recording`                                                                                                                                                                                                                                                                                                                       | `a_crash_recovery_file_from_before_local_recording_is_still_recovered`                                                                                                                              |
| `prepared-meetings.json`                                                     | 1 December, before session types                                                                                                                                                                                                                                                                                                                                           | `older_entries_without_session_mode_deserialize_as_meeting_default` (existing)                                                                                                                      |
| `integrations/direct-calendars/accounts.json`                                | 29 November, before `rateUntil`                                                                                                                                                                                                                                                                                                                                            | `accounts_saved_before_rate_limits_were_kept_still_load` (`direct_calendar/tests.rs`)                                                                                                               |
| `integrations/fireflies/<scope digest>/catalog.json`                         | 29 November, before `retryNotBeforeMs`                                                                                                                                                                                                                                                                                                                                     | `a_catalog_saved_before_retry_deadlines_opens_with_every_entry` (`integration_catalog/tests.rs`)                                                                                                    |
| `integrations/fireflies/connection.json`, `meetings/<id>/audio/*/audio.json` | Unchanged since they were introduced (29 November and 1 December); the current-shape tests cover them                                                                                                                                                                                                                                                                      | —                                                                                                                                                                                                   |

Findings:

- **Fixed:** in `prepared-meetings.json`, one entry this build could not read (for example a session type written by a newer build, after going back a version) made the whole file read as empty, and the next save replaced it, dropping every other meeting's prepared notes and Focus. Entries are now read one by one and only the unreadable one is skipped (`one_unreadable_entry_does_not_lose_the_other_meetings_preparation`).
- **Fixed (10 December):** the call-starting offer turned on by default on 25 November (`2a41bf4f`) without a new settings key, so a settings file last saved by a build from before then held `"enabled": false` written by default, which read as a choice to keep the offer off. The offer is now saved as `callPrompt.offerOn` and the old `callPrompt.enabled` key is ignored, so those files read as on; a person who had turned it off sees it on once and can turn it off again in Settings (`a_call_offer_turned_off_stays_off_and_an_old_saved_off_reads_as_on`). Starting a session automatically (`callPrompt.autoStart`) and **Not for _App_** (`callPrompt.notFor`) keep their saved values.
- **By design:** a retired settings key takes today's default (the four keys above), and kept meetings, `recovery.json` and the catalog refuse a newer format version rather than reset it.

Still open for **P1**: the same comparison across two signed candidates on a clean Mac with the [data snapshot](#data-snapshot) (step 7), Developer ID signing, notarization, rollback (step 9), and the updater on a clean Mac (below). Signing and notarization are deferred until the app is ready (owner, 10 December 2026). Fixtures written by hand from source show what the code reads; they do not prove what an installed build wrote on a real Mac.

### Remaining updater verification

1. Owner: generate the minisign keypair (`npx tauri signer generate`) and add `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and `TALKQTE_UPDATER_PUBKEY` to repository secrets.
2. Push a release tag (`v*`) so `.github/workflows/release.yml` creates a signed GitHub Release with `.app.tar.gz`, `.sig`, and `latest.json`.
3. Run step 7 with the updater on a clean Mac, including a deliberately corrupted archive. With a fictional Fireflies archive present, confirm it opens in the new copy after the restart.

## Clean-Mac checklist

For the owner, with candidate A (and later B) built by `npm run release`. A clean Mac is a supported Apple silicon Mac on macOS 14 or later, or a fresh macOS virtual machine on one, that has never had Xcode, the Command Line Tools, Rust, Node.js or TalkQTE. A virtual machine shows Gatekeeper and installation behavior; its microphone and audio capture are not evidence for real hardware. Record the Mac model, macOS version, the candidate's SHA-256 from `SHA256SUMS`, and each result.

### 5. Install

1. Download the disk image with a browser so macOS marks it as downloaded; confirm with `xattr -p com.apple.quarantine <dmg>`. Compare `shasum -a 256 <dmg>` with `SHA256SUMS`.
2. Turn networking off. Open the image. Pass: it mounts with no warning. Drag TalkQTE to Applications and eject the image.
3. Open TalkQTE from Applications. Pass: only the ordinary "downloaded from the Internet" confirmation; no "unidentified developer", "damaged" or "cannot be checked for malicious software" warning. This launch, offline, shows the stapled ticket working.
4. Turn networking on, quit and open again. Pass: no further confirmation.
5. Repeat 1–3 with the zip on a second account or after an uninstall (step 10). Pass: the same.

### 6. First launch, onboarding and permissions

1. Pass: onboarding appears without a permission prompt.
2. Add a Deepgram and an Anthropic key in Settings. Pass: no Keychain prompt on adding or on next use.
3. **Start microphone**. Pass: the prompt shows the text from `src-tauri/Info.plist`. Refuse once and confirm the app explains how to allow it; allow it in System Settings, Privacy and Security, Microphone, and confirm it works after reopening.
4. Start a live session. Pass: the System Audio Recording Only prompt appears only then, with the `NSAudioCaptureUsageDescription` text from `src-tauri/Info.plist`; no prompt to record the screen appears at this or any other step.

### Session and quit

1. Start a live session with a fictional test recording. Add a note, wait for a cue and choose Stop. Verify that transcript and cues appeared and that the microphone and capture indicators turn off.
2. Record the save setting, Stop choice and any recovery prompt. Quit with ⌘Q and reopen. Check for a clean exit, verify saved meetings and pending recovery decisions against [meeting history](meeting-history.md#keeping-a-meeting), and check that transient edits have not silently changed a saved copy.

### Native deletion and recovery (open)

Use only fictional content and an isolated history folder. On the candidate
build, check native Quit and relaunch after deleting one meeting and after
Delete all. Verify no deleted title, transcript, notes or Focus returns.
Repeat with a forced app crash between Stop and save and during deletion.
On relaunch, check that an unrelated undecided recording survives with its
audio. Confirm Stay preserves unsaved new lines and an explicit Keep saves
only the chosen copy once. Record the build, platform and observed result.

### 7. Upgrade

Needs candidate B with a higher version (all five version files changed together; the pre-flight enforces this).

1. With A installed and quit, record what it keeps: `node release-data-snapshot.mjs record --identifier com.talkqte.desktop --out before.json` (see [data snapshot](#data-snapshot)).
2. Replace the app in Applications with B from its disk image (and, once updates exist, through the updater instead; also start a session first and confirm no update is offered until Stop).
3. Open it. Pass: no new Gatekeeper warning; no new microphone or System Audio Recording Only prompt; the stored keys are read without a Keychain prompt; settings are as A left them.
4. Quit, record `--out after-upgrade.json`, and `node release-data-snapshot.mjs compare before.json after-upgrade.json`. Pass: exit 0 and "Kept: nothing in the data folder was removed or changed" (or, for a release that migrates the settings file, `--allow-changes` and the migration's expected change).

### 9. Rollback

1. Go through [what A loses](#going-back-to-an-older-build): answer or clear what waits, check the size of `index.json`, then quit and copy the data folder. Replace B with A.
2. Pass: it opens, **Start microphone** works, and a settings file written by B is either read or refused with a message, never silently reset. A from this change opens with its defaults for a newer file, says so under Settings → Saved settings, and leaves the file byte for byte as it was.
3. Record `--out after-rollback.json` and compare with `before.json`, as in step 7.

### 10. Uninstall

Moving TalkQTE to the Trash removes the app only. What is left, and how to remove it:

| Left behind                                           | Remove with                                                                                                                                                                                                                                                                                                  |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Provider keys in the login keychain | `security delete-generic-password -s app.talkqte.provider-key -a deepgram`, and the same with `-a elevenlabs`, `-a anthropic`, `-a openai` and `-a gemini` for each key added, or remove them in the app's Settings before uninstalling. |
| Fireflies API key in the login keychain               | `security delete-generic-password -s app.talkqte.fireflies -a api-key`, or **Disconnect** Fireflies in Settings → Integrations before uninstalling. It is not revoked at Fireflies.                                                                                                                          |
| Calendar sign-in tokens in the login keychain | Disconnect each calendar account in Settings before uninstalling, or delete the items under the service `app.talkqte.direct-calendar` in Keychain Access. |
| Settings file and data folder                         | `rm -rf ~/Library/Application\ Support/com.talkqte.desktop` (also holds kept meetings, in `meetings/`, stored Fireflies meetings, in `integrations/fireflies/`, and a speech model left by an early development build). **Delete local Fireflies archive** in Settings removes the Fireflies meetings alone. |
| Web view storage, caches, preferences, window state   | `rm -rf ~/Library/WebKit/com.talkqte.desktop ~/Library/Caches/com.talkqte.desktop ~/Library/HTTPStorages/com.talkqte.desktop ~/Library/Saved\ Application\ State/com.talkqte.desktop.savedState ~/Library/Preferences/com.talkqte.desktop.plist`                                                             |
| Microphone, System Audio Recording Only, Camera, Calendar and Accessibility grants, and Screen & System Audio Recording from a lab build | `tccutil reset All com.talkqte.desktop` (not tried on TalkQTE yet), or remove TalkQTE from each list in System Settings → Privacy & Security. |
| A login item, if Open at login was on                 | Turn **Open at login** off in Settings before deleting the app, or check System Settings, General, Login Items afterwards and remove TalkQTE there if it is still listed.                                                                                                                                    |

Pass: a data snapshot recorded after these commands lists nothing for TalkQTE, and reinstalling starts at onboarding with no keys.

### Data snapshot

`scripts/release-data-snapshot.mjs` records the names, sizes and SHA-256 digests of the files TalkQTE and macOS keep for it, and compares two records. It reads only, sends nothing, and stores paths relative to the home folder so a record does not name the account. A record does list the data folder's file names, so keep it outside the checkout.

- **Locations:** `~/Library/Application Support/com.talkqte.desktop` must be kept; any file there that is removed, changed or unreadable makes `compare` exit 1. The preferences file, caches, web-view storage, HTTP storage and saved window state are reported but may change at any launch. Added files are reported, not failed.
- **Migrations:** when a release is meant to change stored data, `compare --allow-changes` reports the differences without failing; what changed still has to be checked against that release's migration test.
- **On the clean Mac:** the script is one file with no dependencies beyond Node.js, and `--identifier` lets it run without a checkout. A clean Mac has no Node.js, so either install Node.js there only after steps 5–6 are recorded, or run the script from another Mac against the test Mac's home folder with `--home` (for example a virtual machine's shared folder). It notes the installed app's version from `/Applications/TalkQTE.app`, or from `--app`.
- **Uninstall (step 10):** record before moving the app to the Trash and again afterwards; the comparison lists exactly what remains.

Checked with fictional home folders in its tests, and once read-only on the development Mac, where it found the speech model then in use in the data folder and files in three of the other five locations and two consecutive records compared as kept. It has not been used across a real upgrade, because no two signed candidates exist.

## Third-party notices

`npm run notices` (`scripts/third-party-notices.mjs`) writes `src-tauri/THIRD-PARTY-NOTICES.txt` from the dependencies a macOS release contains, and the bundle carries it at `Contents/Resources/THIRD-PARTY-NOTICES.txt`. It is regenerated for every release and whenever a lockfile changes. The app does not read or display it, and nothing is fetched at run time.

- **Rust:** the crates linked into the executable for `aarch64-apple-darwin` with the default features, since a release has no optional features: the set `cargo tree --edges normal,no-proc-macro` reports with the locked versions, with licence fields and package locations from `cargo metadata`. Build scripts, test-only crates, procedural macros and other platforms' crates are left out because they are not linked. Development builds link more and are not covered. An Intel or universal build is not covered.
- **JavaScript:** the packages whose modules Vite puts in the frontend bundle, found by a non-writing build.
- **Texts:** each package's own licence and notice files, copied from the package and stored once when identical.
- **Freshness:** the file records the SHA-256 of `src-tauri/Cargo.lock` and `package-lock.json`. The pre-flight fails when either has changed since, and when a bundle's copy differs from the repository's. CI regenerates the file in the macOS job (`npm run check:notices`) and fails on any difference.

Generated on 13 November 2026 with the former `local-whisper` feature, it listed 170 Rust crates; regenerated on 16 November 2026 for the default build, it lists 168. The figures below are from the 13 November file, less the two `whisper-rs` crates. It also lists the Rust standard library and 5 JavaScript packages (`@tauri-apps/api`, `lucide-react`, `react`, `react-dom`, `scheduler`). Declared licences:

- MIT, Apache-2.0, or a choice between them (some also offering Zlib or the Unlicense): 139 crates, the standard library and four JavaScript packages.
- Unicode-3.0: the 15 ICU4X crates.
- MPL-2.0: `option-ext`.
- BSD-3-Clause, alone or with MIT: `alloc-no-stdlib`, `alloc-stdlib`, `subtle`, `brotli`, `brotli-decompressor`. BSD-2-Clause OR MIT OR Apache-2.0: `mach2`.
- ISC: `rustls-webpki`, `untrusted`, `lucide-react`. Apache-2.0 AND ISC: `ring`. Apache-2.0 OR ISC OR MIT: `rustls`.
- 0BSD OR MIT OR Apache-2.0: `adler2`. CC0-1.0 OR MIT-0 OR Apache-2.0: `dunce`.
- CDLA-Permissive-2.0: `webpki-roots` (certificate data).

No package declares a GPL, LGPL or AGPL licence. This is a list of what the packages declare, not a legal review; whether the MPL-2.0 and other terms are met by shipping this file is for the owner to confirm.

Gaps: 16 crates (`objc2` and its framework crates, `block2`, `dispatch2`, `dasp_sample`, `alloc-stdlib`) ship no licence file in their package, and the standard library's notices are not copied; for these the file gives the declared licence and the source repository only. Notices kept below a package's top level are included only where listed in the script (`ring`, `regex-syntax`); generation fails when a linked crate carries one that is neither listed nor deliberately ignored, but a notice under a file name the script does not recognise, or inside a source file, would be missed. Windows and Linux bundles do not carry a notices file. The system web view and macOS frameworks are not listed.

## Open decisions for the owner

1. **Apple Developer Program membership and team.** Every **Owner** step waits on it. The account (individual or organisation) decides the name Gatekeeper shows, "Developer ID Application: <Name> (<TEAMID>)", and the team every later release must keep, because the Keychain items, permission grants and updates are tied to it. Then: where the Developer ID certificate's private key and the notary credentials are kept, and who may use them.
2. **Bundle identifier.** `com.talkqte.desktop` today. It names the data folder, the Keychain access and the permission records, so it should be settled before the first signed build and never changed after it. Keep it unless the owner prefers one under a domain the owner controls (the Keychain service already uses `app.talkqte`).
3. **arm64 only or universal.** arm64 only today, matching the [proposed supported setup](budgets.md#proposed-first-supported-setup). `--universal` builds both, but needs the third-party notices extended to the Intel build and roughly doubles the executable; no Intel Mac has run the app.
4. **Download hosting.** GitHub Releases on this repository, or the website. Either serves the disk image, the zip and `SHA256SUMS`; the update feed lives in the same place.
5. **Update channel and keys.** Whether to turn on the updater at all for the alpha, one stable channel or a separate beta feed, and custody of the update-signing key ([updates](#updates)).
6. **Disk image or zip** as the advertised download. Both are made; the disk image is the usual Mac download, the zip is what an updater archive and some browsers handle best.
7. **Minimum macOS:** settled as 14.0. Remaining: run the clean-Mac checklist on a macOS 14 system as well as a current one.
8. **Where the candidate is built:** `npm run build:release` remaps build paths; the 24 November build from a checkout under the home folder carried no home-folder path. CI builds on GitHub's runners.

## Remaining steps, in order

1. Make decisions 1–6. Join the Apple Developer Program, create the Developer ID Application certificate, and make notary credentials (a `notarytool` profile on the Mac, an App Store Connect API key for CI). Enter them as described in [credentials](#credentials-and-where-each-is-entered) and [CI](#ci).
2. For candidate A: regenerate the third-party notices (`npm run notices`) and commit any change, then `npm run release -- --dry-run` (exit 0 means every credential is in place) and `npm run release`. Keep its output, `SHA256SUMS` and the manifest. Or push a `v0.1.0` tag and take the workflow artifact.
3. Run the [clean-Mac checklist](#clean-mac-checklist) steps 5–6 and the session.
4. Raise the version, make candidate B the same way, and run steps 7, 9 and 10 on the same Mac, keeping the data snapshot comparisons.
5. Record the evidence here, measure the signed bundle and disk image for the [operating estimates](operating-estimates.md#follow-up), and only then review the roadmap item. End-to-end updater verification stays open until the minisign keypair and notarized candidates exist ([generating and configuring the minisign keypair](#generating-and-configuring-the-minisign-keypair)).

## Build identity in development bundles

The package version remains `0.1.0`; a new source build is not a new stable
release. `build_info` reports the native crate's package version, full source
commit (or `unknown`), dirty flag (or unknown), build profile and target. It is
main-window-only and performs no runtime filesystem, credential or network
inspection. The notebook's `BuildVersion` component renders a quiet,
non-interactive single-line footer (`0.1.0 · <short-commit>`), or explicitly
says **Browser preview** in non-native previews and **Build identity
unavailable** in an old native bundle without the command rather than inventing a
version. When a signed update is ready and not deferred by capture, the footer
adds an unmistakable clickable `Update` indicator that opens Settings → Updates;
no click affordance appears at rest. Full read-only **Build details** (`Source
commit`, `Source changes`, `Build profile`, `Target`, and optional `Source date`)
live under **Settings → Privacy & setup → Updates**.

`src-tauri/build_metadata.rs`, called by `build.rs`, collects these fields using
Rust's standard library and Git; standalone Cargo needs no new Node prerequisite.
The native version comes from `CARGO_PKG_VERSION`. Existing release preflight
still checks agreement with the npm, lockfile and Tauri version entries; this
change does not automatically rewrite those manifests. Git HEAD is preferred;
an archive without Git can supply a validated full `TALKQTE_COMMIT`, otherwise
source is unknown. Without Git the dirty flag is unknown. Paths, usernames,
environment dumps and diff contents are never public build fields. Git metadata
and tracked source files trigger Cargo rebuild checks, including worktree refs.

A source date appears only when the builder explicitly supplies a valid
`SOURCE_DATE_EPOCH`; no current wall clock is embedded automatically. This date
is an input, not an installation timestamp. Commit/dirty/profile/target identifies
the declared source configuration, not a unique executable or cryptographic
attestation. In particular, two different dirty builds can share these fields.
Keep executable SHA256 and an exact source/build receipt with any staged
artifact; verify that hash again after installation before claiming what runs.
No machine-specific receipt belongs in the public repository.

A future release should use a coordinated SemVer prerelease such as
`0.1.1-alpha.1` only after checking updater comparison, macOS bundle version
mapping and Windows packaging. There is already a concrete compatibility gap:
release preflight accepts a prerelease suffix, while `updates.rs::version`
currently parses only numeric `MAJOR.MINOR.PATCH` and rejects that suffix. Do not offer `0.1.0-alpha.N` as an upgrade to an
existing `0.1.0`: [SemVer](https://semver.org/#spec-item-11) orders that prerelease below the installed version.
Commit/build metadata distinguishes source builds but does not create updater
precedence. No version bump or update offer is introduced here.

Next acceptance: integrate the component with all loading/preview/error/known/
unknown/modified states in the shared specimen, run native unit/ACL checks on the
reviewed head, then separately authorize a clean current-source bundle. Compare
its disclosed identity and staged executable hash with the installed artifact,
and capture the current UI. Existing screenshots or the old `0.1 alpha` footer
cannot establish current-source installation. No restart, installation, signing
or release acceptance follows from this metadata change alone.
