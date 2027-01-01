# Platform plan

Planning baseline, 8 November 2026. These are delivery priorities and validation tasks, not current support claims. The prototype currently runs from source on macOS. Unsigned Windows and Ubuntu test builds are made in CI ([below](#unsigned-ci-builds-for-windows-and-ubuntu)); they are not releases.

| Platform           | Direction                                                 | Next evidence                                                                                                                |
| ------------------ | --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| macOS              | First live companion and release target                   | Both sides of a synthetic call, useful cues, native companion behavior, and a clean signed installation                      |
| Windows            | Next planned desktop platform                             | Build and launch in Parallels, then validate capture, focus, and distribution on the claimed configurations                  |
| Ubuntu/Linux       | Exploratory; general support undecided                    | Build and run an Ubuntu ARM64 guest, record audio/window limitations, and assess maintenance effort                          |
| iPhone and Android | Future companion goal, including Google Meet on the phone | Establish a supported live-context source and usable cue surface independently; prove same-phone capture before promising it |

## Unsigned CI builds for Windows and Ubuntu

The [Windows and Ubuntu builds workflow](../.github/workflows/platform-builds.yml) runs on merges to `main` that change the app or packaging, on pull requests that touch that workflow or its launch scripts, and on manual dispatch. It builds the release app (no development features) and uploads, per platform, the installers, `SHA256SUMS.txt`, the third-party notices for that build's Rust target and a `README-UNSIGNED.txt` naming the commit and run. Nothing is signed or notarised, nothing is published as a release, and no update feed exists. Artifacts are kept for 14 days. To download one, open **Actions → Windows and Ubuntu builds (unsigned)**, select a run, then open the **Artifacts** list at the bottom of the run summary, or use `gh run download <run-id> -n <artifact-name>`.

| Artifact | Contents | Built on | What CI checks |
| --- | --- | --- | --- |
| `talkqte-windows-x64-unsigned-<sha>` | NSIS `*-setup.exe` and MSI | `windows-2025` | Rust tests and Clippy; silent per-user NSIS install, the app's `TalkQTE` window appears with a WebView2 child process, silent uninstall removes it |
| `talkqte-windows-arm64-unsigned-<sha>` | NSIS `*-setup.exe` (WiX, which Tauri uses for MSI, has no Arm64 target) | `windows-11-arm` | The same install, launch and uninstall; tests and Clippy run in the [checks workflow](../.github/workflows/checks.yml) |
| `talkqte-ubuntu-x64-unsigned-<sha>` | `.deb` and `.AppImage` | `ubuntu-24.04` | Rust tests and Clippy; the built app opens its `TalkQTE` window under Xvfb; the `.deb` installs with its dependencies in an `ubuntu:26.04` container and the installed app opens its window there |
| `talkqte-ubuntu-arm64-unsigned-<sha>` | `.deb` and `.AppImage` | `ubuntu-24.04-arm` | The same as x64 |

The Ubuntu packages are built on 24.04 so their library requirements are met on 24.04 and on the current LTS, 26.04, where the installed package is launched. The AppImage is built but not launched in CI (it was launched by hand in the [Arm64 VM](#ci-appimage-in-the-signed-in-session-7-december-2026)); it also carries Ubuntu 24.04 system libraries (WebKitGTK, GTK and others) under their own licences, which the artifact's notices do not list. The installed `.deb` is launched as an ordinary user.

A launch check proves that the app starts and creates its window on that runner. It does not show that anything in the window works, and it involves no microphone, display a person sees, meeting app, keyring prompt or network provider. Windows SmartScreen and an unsigned-publisher warning will appear on a real machine; Ubuntu installs the `.deb` without any signature check. The installed apps do not yet carry their own copy of the third-party notices; it is beside the installer in the artifact.

### What each build does, by capability

As of this branch. "CI" is the hosted-runner evidence above; "VM" is the owner's Parallels records below; anything else is unverified.

| Capability | Windows (x64, Arm64) | Ubuntu (x64, Arm64) | Where macOS-only code lives |
| --- | --- | --- | --- |
| Install, launch, window | CI: installs, launches, uninstalls | CI: launches under Xvfb on 24.04 and, installed, on 26.04; the ARM64 AppImage of `2fdd123` opened its window in the VM's Wayland session ([7 December](#ci-appimage-in-the-signed-in-session-7-december-2026)) | — |
| Notebook, onboarding, settings, export | Built; in the Arm64 VM the installed CI build of `a96fd11` opened onboarding, the notebook and Settings for a signed-in user ([6 December](#signed-in-launch-in-the-vm-6-december-2026)); the fictional demo ran on an older commit and is no longer in the app. Onboarding and the session start name Windows and say what this build does not do (browser tests against a Windows stand-in) | The same for Linux; in the Arm64 VM the CI AppImage of `2fdd123` showed onboarding, the notebook and Settings under Wayland, read through AT-SPI with the screen locked ([7 December](#ci-appimage-in-the-signed-in-session-7-december-2026)) | `src-tauri/src/platform.rs` reports the platform; `src/lib/platform.ts` words it |
| Provider keys | Credential Manager; CI round-trips a fictional key in the runner's real store | Desktop keyring through the Secret Service; CI round-trips a fictional key in a throwaway GNOME Keyring; with no keyring service, keys cannot be saved and Settings says so | `src-tauri/src/provider_keys.rs` (Keychain); `provider_keys/windows.rs`, `provider_keys/secret_service.rs` |
| Microphone check and microphone-only live session | Built on cpal's WASAPI host (shared mode, default input). No access prompt. In the Arm64 VM, with "Let desktop apps access your microphone" turned off on the Settings page, the check stopped with an error naming that setting ([recheck, 7 December](#focus-recheck-after-705-7-december-2026)); writing only the switch's registry value earlier had not stopped it. **Not run with real audio** | Built on cpal's ALSA host (default input, which desktop Ubuntu routes to PipeWire or PulseAudio). In the Arm64 VM the microphone check opened the default input through PipeWire and released it on Stop; no live session, and no physical device | `src-tauri/src/microphone/native.rs` (AVFoundation permission is macOS only) |
| Another application's audio | Built on WASAPI process loopback (Windows 10 version 2004, build 19041, and later); see [Windows application and call audio](#windows-application-and-call-audio). A live session hears the microphone and, as a second stream, every app except TalkQTE, as on macOS; the application-audio host for one chosen application is built, but the notebook has no control for it. Compiled and clippy-checked by the CI Windows job and its logic tested with fakes on macOS. In the Arm64 VM, with the microphone switched off, a session ran on call audio alone, heard `Them` and left TalkQTE's own process tree out ([7 December](#call-audio-only-run-in-the-vm-7-december-2026)); the microphone and call audio together, and one chosen application, have not run, and nothing has run on a PC | Not built; the notebook says so | `src-tauri/src/application_audio*`, `native_source.rs` (ScreenCaptureKit), `system_audio_tap.rs` (Core Audio tap); Windows: `application_audio/windows_loopback*` |
| Companion window | Always on top and not focusable through Tauri; placement in steps. In the Arm64 VM ([7 December](#companion-keyboard-and-scaling-in-the-vm-7-december-2026)) it stayed above maximized and full-screen Edge and inside the work area at 200%, 150% and 100%, and, since [#705](https://github.com/connorburgess/talkqte/pull/705), appears without taking the foreground ([recheck](#focus-recheck-after-705-7-december-2026)); before #705 it took the foreground each time it appeared. Screen sharing and real meeting apps unverified | The same; GNOME Wayland neither lets an app keep a window on top nor report its position. In the Arm64 VM it appeared during the microphone check and closed after; its place on screen was not seen | `src-tauri/src/companion_macos.rs` |
| Call-starting offer | Not built; Settings says it is not available on Windows yet | The same for Linux | `src-tauri/src/call_prompt.rs` (Core Audio, NSWorkspace) |
| Menu bar item and Open at login | Not built; Settings says it is not available on Windows yet, and closing the notebook quits | The same for Linux | `src-tauri/src/menu_bar.rs`, `login_item.rs` (status item, SMAppService) |
| Saved settings file | Built: the same file in Tauri's app data folder (`%APPDATA%\com.talkqte.desktop`, the roaming profile folder, so a domain profile may copy it to other PCs), relying on the profile's permissions; not run on a device | Built: `~/.local/share/com.talkqte.desktop`, mode 0600; not run on a device | `src-tauri/src/settings.rs` is cross-platform |
| Saved meetings folder | Built: `meetings` in the same app data folder (`%APPDATA%\com.talkqte.desktop\meetings`), relying on the profile's permissions; Settings → Meetings shows that folder and names no backup tool (browser tests against a Windows stand-in); not run on a device | Built: `~/.local/share/com.talkqte.desktop/meetings`, folders 0700 and files 0600; Settings shows it the same way; not run on a device | `src-tauri/src/meeting_history.rs` is cross-platform; `platform::shown_folder` words the path |

### Designs for what is not built yet

These are designs, not code. Each needs its own adapter module beside the macOS one, fakes for its tests, and a real-machine check before the notebook offers it.

- **Another application's audio on Linux.** PipeWire exposes each application's output as a node (`media.class = Stream/Output/Audio`); a capture stream linked to that node hears it alone. Inside a sandbox (Flatpak, Snap) this goes through the screencast or camera portals instead. PulseAudio-only systems would need a monitor of a per-application null sink, which moves the person's audio and is not proposed. It would feed the existing application-audio contract (`application_audio.rs`), keeping its review, attachment and Stop rules. (Windows is built; see [Windows application and call audio](#windows-application-and-call-audio).)
- **Call-starting offer.** Windows records each app currently using the microphone under `HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone` (`LastUsedTimeStop` of 0 while in use), readable without a permission, and `GetForegroundWindow` names the frontmost app. Linux can see capture streams in the PipeWire graph, but Wayland gives no portable way to learn the frontmost application, so only the microphone signal would be available there.
- **Companion window.** Windows: keep Tauri's always-on-top, non-activating window and check it over full-screen and screen-shared meetings (D2); reduced motion from `SPI_GETCLIENTAREAANIMATION`. Linux on X11 honours always-on-top (`_NET_WM_STATE_ABOVE`); GNOME on Wayland lets no ordinary window stay on top or choose its position, so a Linux companion there may only be a normal window or need a GNOME extension.
- **Menu bar item and login item** (macOS only, on main since #429). Windows: a notification-area icon (Tauri's tray, `Shell_NotifyIcon`) and `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Linux: an AppIndicator/StatusNotifierItem tray icon (needs `libayatana-appindicator3`; GNOME shows it only with the AppIndicator extension) and an XDG autostart entry in `~/.config/autostart/`. The saved settings file (#426) already uses Tauri's cross-platform app data folder; see the table.

### Windows application and call audio

Built on 7 December 2026 from the design that stood here. Call audio was first captured on Windows in the Arm64 VM on 7 December 2026, with the microphone unavailable ([call-audio-only run](#call-audio-only-run-in-the-vm-7-december-2026)); nothing has run on a PC. A live session needs provider keys (see [Call audio first check in the VM](#call-audio-first-check-in-the-vm-7-december-2026), which also records the launch failure this change caused and its fix). The CI Windows job compiles it and runs clippy; the logic it shares with macOS, and its own listing, format conversion and Stop transitions, are tested with fake clients on macOS.

- **Call audio in every live session.** As on macOS, a session hears the microphone (`You`) and, as a second stream (`Them`), every app except TalkQTE: WASAPI process loopback on `VAD\Process_Loopback` with `PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE` on TalkQTE's own process, so its WebView2 and anything it plays are never heard. It runs through the same handle, chunker, clock and cloud stream as the macOS tap (`system_audio_tap.rs`). Windows asks no permission, so the session's processing review, which names "Windows system audio (all apps except TalkQTE)", and the notebook's notices before Start are the only consent step. On Windows older than build 19041, or if activation fails for any reason, the session carries on with the microphone and says why in Windows' words. The other way round, when the microphone cannot open (for example with **Let desktop apps access your microphone** off) and call audio has started, the session carries on with the call audio alone and says **Call audio only · microphone unavailable**, with where to turn the microphone setting on.
- **One chosen application.** The application-audio host (`application_audio_host.rs`) now builds on Windows. Listing reads the audio sessions on every active output device, drops system sounds and expired sessions, and folds each session's process up its parents to the topmost one below Explorer or a system launcher, because capture includes that process's whole tree (a browser's renderers become the browser, Teams' WebView2 becomes Teams); TalkQTE's own tree is never offered. Start uses `PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE` on that process, after checking that its number and creation time still match the listing. The review, attachment and Stop rules are the existing contract's; the notebook does not offer a picker on any platform yet.
- **Capture.** Activation is `ActivateAudioInterfaceAsync` with a completion handler, waited on for at most 5 seconds. Stop does not wait for a start still in progress. The start checks for Stop when activation completes and again just before it starts the client; if Stop came first, it releases what it opened without starting or reading it. If Stop lands after the last check, call audio is stopped and released, and a chosen application is released. For call audio, activation already under way is waited out (within the 5 seconds) on its own thread, which Stop does not wait for. Tests with fake clients cover the check before starting; no device run has timed a Stop during activation. The client asks for 16-bit stereo at 44.1 kHz with Windows' own conversion (`AUTOCONVERTPCM`, as in Microsoft's sample) and an event it signals, but the owning thread polls it every 10 ms; there is no real-time callback. Audio is downmixed and resampled to 16 kHz mono by the existing `audio_tap` ring. Stop stops the client and releases every Windows object on the thread that opened it; a refused Stop still releases. An exited application ends its capture as "quit or can no longer be heard".
- **Echo cancellation** is off by default on Windows as on macOS since 7 December 2026 (replayed through Deepgram on six saved macOS meetings, it left more echo copies past the text guard, 42 to 137; see [cloud transcription](cloud-transcription.md)). Residual suppression after it is opt-in on both platforms with `TALKQTE_ECHO_SUPPRESS=on` as well. With `TALKQTE_ECHO_CANCEL=on` it runs on Windows as on macOS: in a session with the microphone and the call feed, the microphone feed cancels the call's echo against the reference the call feed writes, before the audio is sent. Nothing about it differs per platform: both feeds reach the canceller as 16 kHz mono chunks on the session clock through the same tap conversion, live runner and call-side drain (which reports a silent device, as since PR #709), so the loopback's 44.1 kHz 16-bit stereo and a 48 kHz cpal microphone are converted before it sees them (a test feeds those formats through the conversion and the canceller). `TALKQTE_ECHO_CANCEL=off`, or no value, leaves it off. Not known until it runs on a PC: the echo delay on Windows speakers (the canceller looks up to 800 ms), and whether the loopback's 10 ms polling dates the call late enough to matter.
- **Dependencies.** The COM interfaces come from the `windows` and `windows-core` 0.62.2 crates that cpal already builds into the Windows app (`windows-sys` has no COM methods and cannot implement the activation handler); process, snapshot and registry calls use `windows-sys` 0.61.2. No new crate.

**Before local audio recording is enabled on Windows.** Recording is macOS only: `audio_recording::encoder` returns none elsewhere. Windows moves no folder that holds an open file, so another program holding an audio file, such as a virus scanner, can make it refuse the move into the saved meeting. A refused move no longer deletes the recording: it [waits and is tried again](meeting-history.md#audio-that-waits), whether the meeting was saved at Stop, by **Keep meeting**, by an update after Resume or from a recovery. A Windows-only test (`src-tauri/src/refused_move_tests.rs`) holds the audio files open during the move, then releases them, with a stand-in encoder. That is a test in temporary folders, not recording on Windows, which still needs an encoder and a check on a real PC.

To check on a real machine: a fictional call played in a browser and a meeting app is heard as `Them` while TalkQTE's own sounds are not; Stop ends capture; the microphone-only fallback and its wording on a pre-2004 Windows or with activation refused; and, through the development launch setting, one chosen application, its exit, and Stop.

### What a person must check on a real machine

CI cannot show any of these. On a real Windows 11 PC (x64 first, then Arm64) and a real Ubuntu 26.04 LTS desktop (GNOME, Wayland and X11 sessions), using fictional conversations only:

1. Install the artifact; record the SmartScreen or package warning, the install location, and that the Start menu or applications entry opens TalkQTE.
2. Go through onboarding: the platform name, the "test build" card and step 3's cards read as on this page.
3. Save, test, replace and remove a fictional-shaped key; find it in Credential Manager or Passwords and Keys; quit and reopen and see it still set. On Ubuntu, lock the keyring first and note the unlock prompt; in a session without GNOME Keyring, see "Keys cannot be saved on this system yet".
4. Start the microphone check: the input name, activity while speaking, Stop releasing the device (the Windows microphone indicator or PipeWire's stream list clears). Turn off Windows' "Let desktop apps access your microphone" and see the device error naming it.
5. With real keys and a fictional recording played into the microphone: a live session's review, transcript lines, a cue, Stop.
6. Companion: placement, staying on top of another app, not taking focus, over a full-screen browser call, during screen sharing, at 150% scaling.
7. Export a notes file with the save dialog (on Ubuntu it now comes from xdg-desktop-portal; see [Save dialog through the desktop portal](#save-dialog-through-the-desktop-portal-30-november-2026)); uninstall and confirm what remains (keys stay in the store until removed).

## Windows validation

Use Parallels for an initial development and smoke-test environment. On Apple silicon, the ordinary guest path is Windows on Arm. Record whether TalkQTE itself runs natively or under emulation. A successful Arm guest run does not prove x64 or physical-PC compatibility. Check the installed Parallels version against its [supported guest systems](https://kb.parallels.com/en/124223).

1. Record guest OS, architecture, VM resources, WebView2, and build prerequisites. Build the frontend and native app, run Rust tests, and launch the fictional demo.
2. Check companion placement, keyboard focus, display scaling, accessibility, full-screen meeting windows, and screen sharing. Preserve the user's control of the meeting app.
3. Implement and validate the Windows capture adapter using synthetic calls. Check both speakers, headphones, microphone/output changes, denial, and Stop/recovery. Virtual audio results apply only to that setup.
4. Add Windows build and Rust checks once the target builds reproducibly. Browser tests on Linux runners do not establish native Windows behavior.
5. Before advertising support, test installation, signing, updates, uninstall, sustained performance, and audio behavior on the hardware and architectures the release names. Track physical-device evidence separately from VM evidence.

The first acceptance gate is a reproducible Windows build and fictional demo in the VM, with the remaining native gaps recorded. This work can proceed alongside macOS reliability work without delaying its first live milestone.

### First VM result, 8 November 2026

Configuration: Windows 11 Arm (build 26300) with 4 virtual CPUs and 12 GiB memory, Parallels 27.1.0 host with 27.0.3 guest tools, WebView2 157.0.4341.42. Built from app commit `b05b4dc` with Visual Studio 2022 Build Tools (MSVC 14.44, ARM64 C++ tools, Windows 11 SDK 26100), Rust 1.97.1 (`aarch64-pc-windows-msvc`), and Node.js 22.23.4. Commands: `npm ci`, `npm run build`, `cargo test --locked`, and `npm run tauri -- build --debug --no-bundle`.

| Check                         | Result                                                                                                                                                         |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Frontend build and Rust tests | Passed; 30 Rust tests, the same count as macOS.                                                                                                                |
| Native build                  | A native ARM64 executable (PE machine `0xAA64`), not emulated.                                                                                                 |
| Launch                        | The main window opened and stayed responsive with a WebView2 child process; it closed cleanly.                                                                 |
| Fictional demo                | Through Windows UI Automation, **Try demo** started playback, “Who will take the first draft?” appeared, and **End demo** worked.                              |
| Missing Windows icon          | The build stopped until `src-tauri/icons/icon.ico` existed. Added from the existing PNG.                                                                       |
| Compiler warnings             | macOS-only microphone code produced dead-code warnings, which would fail `clippy -D warnings` there (CI lints Rust only on macOS). Now allowed off macOS only. |

Not checked or not available: microphone monitoring (reports unsupported off macOS), companion placement, focus, display scaling, accessibility, full-screen meetings, and screen sharing. Also not covered: installer, signing, release builds (the debug build opens a console window), x64, and physical PCs. This result covers one Arm VM configuration only.

### Companion check, 9 November 2026

In the same Windows 11 Arm VM, commit `81aa840` built successfully with `npm ci`, the frontend build, 93 Rust tests, and a Tauri debug build. In the logged-in desktop session, UI Automation started the fictional demo and found its question. The notebook's **Why?** button accepted keyboard focus, and Enter opened its context. The app and companion windows reported 192 DPI through `GetDpiForWindow`; a separate 150% scaling check was not performed.

The Notepad foreground comparison was inconclusive: the automation did not establish that its test Notepad was foreground before the question arrived. The initial automation cleanup forced the app process to exit. A separate idle-app check closed the notebook through its UI Automation window control and observed the app process exit within five seconds; exit after a running demo remains unverified. These results do not establish cross-app focus behavior, general keyboard accessibility, or support on other Windows configurations.

### Current build and installer packaging, 11 November 2026

App commit `17e100d`, with the Windows configuration added in this change, produced an unsigned debug NSIS installer in the Windows 11 Pro ARM64 VM (10.0.26300.9711, four virtual CPUs, 12 GiB memory). Parallels remains 27.1.0 with 27.0.3 guest tools; WebView2 is now 157.0.4341.46. The check reused Node.js 22.23.4, npm 10.9.9, Rust 1.97.1 (`aarch64-pc-windows-msvc`), Visual Studio 2022 Build Tools with MSVC 14.44.35207 / SDK 10.0.26100.0, and Clang 22.1.8. No VM configuration, guest-tool or system toolchain change was needed.

Run from an ARM64 MSVC developer command prompt with Node, Rust and Clang on its process `PATH`. The first attempt failed while building `ring` because Clang was missing from that process's `PATH`; adding the already-installed compiler fixed it. After locked dependency preparation, the frontend build, **297 Rust tests** and Clippy with warnings denied passed on `17e100d`:

```bat
npm ci --no-audit --no-fund
cargo fetch --manifest-path src-tauri/Cargo.toml --locked
set CARGO_BUILD_JOBS=1
set CARGO_PROFILE_DEV_DEBUG=0
set CARGO_PROFILE_TEST_DEBUG=0
set CARGO_NET_OFFLINE=true
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --locked
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
npm run tauri -- build --debug --ci
```

Initial packaging failed with NSIS child-process error `0x2` from the system account's tool cache. The Windows-only [configuration](../src-tauri/tauri.windows.conf.json) selects NSIS and caches bundler tools under the project's target directory. With that override, the final command above rebuilt the app and successfully packaged it without a command-line bundle override. Tauri documents [platform-specific configuration and local tool caching](https://v2.tauri.app/reference/config/#uselocaltoolsdir). The Windows CI job now exercises this default packaging command.

| Output | Observed result |
| --- | --- |
| Application | 17,204,736 bytes; native ARM64 PE (`0xAA64`); Authenticode `NotSigned`. |
| NSIS installer | 3,402,263 bytes (3.24 MiB); x86 PE wrapper (`0x014C`) containing the ARM64 app; Authenticode `NotSigned`. |
| Development footprint | About 3.29 GiB for the isolated checkout, dependency caches and build output. |

These are one debug build's measurements, not release delivery or runtime resource budgets. The NSIS wrapper architecture matches Tauri's [Windows Arm packaging design](https://v2.tauri.app/distribute/windows-installer/). The default WebView2 download-bootstrapper behavior remains; this is not a self-contained offline installer. Cargo's offline setting does not stop the bundler fetching its tools. No model feature, account access or meeting capture was exercised.

**UI/UX checkpoint:** packaging completed, but the installer and app were not opened because native UI access was unavailable. Earlier demo observations do not validate this executable. Next acceptance is installation in an available ordinary-user desktop, launch, start/end of the fictional demo, keyboard disclosure/dismissal, companion focus and placement, then clean exit and uninstall. Signing, upgrades, missing-WebView2 recovery, capture, screen sharing, x64 and physical-PC checks remain separate. The build/install/launch roadmap item stays open.

### CI Arm64 installer in the VM, 6 December 2026

Main was at `b52f0a5`. The newest Windows Arm64 artifact, from [run 47601796426](https://github.com/connorburgess/talkqte/actions/runs/47601796426), was built from `e4dea71`; the commits between them change only documentation and one browser test, so the installer holds the same app. No toolchain was used in the VM: the [hosted `windows-11-arm` runner](#unsigned-ci-builds-for-windows-and-ubuntu) built the release app and packaged it.

Configuration: Windows 11 Pro 26H2 ARM64 (10.0.26300.9974), four virtual CPUs and 12 GiB memory, Parallels 27.1.0 (58756) with 27.1.0 guest tools, WebView2 Runtime 158.0.4370.61. No Windows user was signed in (no Explorer process, automatic sign-in off), so every command ran through `prlctl exec` as the system account in session 0.

| Check | Result |
| --- | --- |
| Installer | `TalkQTE_0.1.0_arm64-setup.exe`, 5,154,425 bytes; SHA-256 `a4561c46…f3675`, matching the artifact's `SHA256SUMS.txt` after copying into the VM. |
| Silent per-user install (`/S`) | Finished in about 5 s and registered TalkQTE 0.1.0 for uninstall. Because the NSIS wrapper is x86 and ran as the system account, Windows redirected the install to `C:\Windows\SysWOW64\config\systemprofile\AppData\Local\TalkQTE`; an ordinary user's install goes to their own `%LOCALAPPDATA%\TalkQTE`, as in CI. |
| Installed app | `talkqte.exe`, 20,982,272 bytes, native ARM64 PE (`0xAA64`), Authenticode `NotSigned`, product version 0.1.0. |
| Launch | Not achieved. The process started and Tauri set up its runtime, then stopped with exit code 101: `failed to create webview: WebView2 error … HRESULT(0x80080005) "Server execution failed"`. WebView2 does not start for the system account in the non-interactive session, so this says nothing about a signed-in user's launch. |
| Uninstall (`/S`) | Removed the executable and the uninstall entry. |

The installer copy and launch-check script were removed from the VM afterwards; the VM was already running and was left running.

**UI/UX checkpoint:** the interface was not opened. The next step needs someone to sign in to the VM's Windows desktop once; with a session present, the same installer can be installed per user and launched in it, then the fictional demo, keyboard disclosure and dismissal, and companion placement and focus checked as in the [11 November](#current-build-and-installer-packaging-11-november-2026) next-acceptance list. Not validated here: anything in the window, audio capture, provider keys, real meetings, x64 and physical PCs. The build/install/launch roadmap item stays open.

### Signed-in launch in the VM, 6 December 2026

With the owner signed in to the VM's Windows desktop, the CI Arm64 installer for current main was installed for that user, launched in their session, used through UI Automation, closed and uninstalled. Main was at `a96fd11`; the artifact came from the [Windows and Ubuntu builds run 47658152206](https://github.com/connorburgess/talkqte/actions/runs/47658152206) on that commit (its Windows Arm64 job passed; the Ubuntu x64 job in the same run failed, which does not affect this installer). The hosted `windows-11-arm` runner built and packaged the release app, as before; the last build inside the VM is the [11 November](#current-build-and-installer-packaging-11-november-2026) one, whose toolchain is recorded there.

Configuration: Windows 11 Pro 26H2 ARM64 (build 26300.9974; the registry still names it "Windows 10 Pro"), four virtual CPUs and 12 GiB memory, Parallels 27.1.0 (58756) with 27.1.0 guest tools, WebView2 Runtime 158.0.4370.61, primary display 1578 × 990 logical pixels at 200% scaling. Windows in the VM is not activated. Commands ran as the signed-in standard user in session 1 through a short-lived scheduled task (`prlctl exec` runs as the system account); nothing was clicked by hand.

| Check | Result |
| --- | --- |
| Installer | `TalkQTE_0.1.0_arm64-setup.exe`, 5,199,341 bytes; SHA-256 `5b261dfb…19b6bbc`, matching the artifact's `SHA256SUMS.txt` inside the VM. |
| Silent per-user install (`/S`) | Exit code 0 in about 8 s, into `%LOCALAPPDATA%\TalkQTE`, with a TalkQTE 0.1.0 uninstall entry for that user. No administrator prompt. |
| Installed app | `talkqte.exe`, 21,181,440 bytes, Authenticode `NotSigned`. |
| Launch | The `TalkQTE` window appeared about 6 s after start, with WebView2 child processes, and stayed responsive. With no earlier app data, onboarding showed **Step 1 of 4** with the **Alpha · Windows** tag, "The Windows test build · Unsigned · not checked on hardware" with the microphone-only and companion caveats worded for Windows, the fictional example cue, and Free (alpha) and Pro (planned). The sidebar footer read `0.1.0 · a96fd11`. |
| Notebook after **Skip setup** | "No session yet" with the Anthropic-key prompt, the Windows microphone-only note, Notes / Transcript / Ask, and Cues **Unavailable**. **Configure keys** and dictation were shown; no key was entered. |
| Settings | Opened from the sidebar on **Providers & keys**: transcription Deepgram / English, cue provider Anthropic with `claude-haiku-5-5`, every provider key **Not set**, and key storage named as Windows Credential Manager. No key was saved or tested. |
| Close and uninstall | Closing the window through UI Automation ended the app within 1 s and left no WebView2 process. Silent uninstall exited 0 and removed the install folder and uninstall entry. No TalkQTE credential was created. |

Found: Settings shows the **Permissions** panel on Windows with macOS-only wording ("macOS asks before TalkQTE can use your saved keys and your microphone… choose Always Allow"); it is shown on every desktop platform (`src/components/PermissionCheck.tsx`). The **Providers & keys** summary also says keys are "stored in your system keychain", while the section below it correctly names Windows Credential Manager. Both are copy fixes for a later change, not launch failures.

The fictional demo named in the [11 November](#current-build-and-installer-packaging-11-november-2026) next-acceptance list is no longer in the app, so it was not run. Screenshots were taken through the guest and kept out of the repository. App data written by the run was deleted; an earlier development build's WebView2 cache in the user's profile was moved aside for a clean first run and put back. The scratch folder was removed, no TalkQTE process or scheduled task was left, and the VM was left running and signed in.

**UI/UX checkpoint:** install, launch, first-run onboarding, the notebook, Settings, close and uninstall work for a signed-in user on Windows 11 Arm in Parallels. Not validated: the companion window (its placement, stacking and focus), keyboard-only use and screen readers, any live session or cue, audio capture, provider keys, real meetings, display-scaling changes, signing and updates, x64 and physical PCs. Those belong to D2–D4.

### Companion, keyboard and scaling in the VM, 7 December 2026

This was a first pass at D2 in the same Arm64 VM, done the same way as the [6 December launch](#signed-in-launch-in-the-vm-6-december-2026):

- The CI installer was installed for the signed-in user and launched in their session.
- Steps ran through short-lived scheduled tasks as that user, and were observed with UI Automation and Win32 window queries (`GetForegroundWindow`, z-order, `WindowFromPoint`, `GetDpiForWindow`).
- Keys were sent with `SendKeys`. Nothing was clicked by hand.

The build was main at `39a4bcf`, from the [Windows and Ubuntu builds run 47686514896](https://github.com/connorburgess/talkqte/actions/runs/47686514896) (its Windows Arm64 job passed):

- Installer: 5,221,600 bytes, SHA-256 `70e7c1ec…dc10a43f`, matching the artifact.
- `talkqte.exe`: 21,303,808 bytes.

The VM configuration is unchanged from 6 December. The display is 3156 × 1980 physical pixels at 200% scaling; Windows recommends 250%.

A live session needs provider keys, so none could run. To make the companion appear, the **microphone check** in Settings → Capture & prompts was used instead. It shows the companion's compact "Mic only" bar, not a cue.

| Check | Result |
| --- | --- |
| Onboarding by keyboard | Tab goes to the step heading, **Skip setup**, **Next: Your keys**, then the sidebar. Escape opens "Skip setup for now?" with focus on **Keep setting up**. Tab and Shift+Tab stay inside the dialog. Enter on **Skip setup** goes to the notebook with focus on "No session yet". |
| Notebook by keyboard | With no keys, Tab cycles through 11 stops and wraps without a trap. The main area comes first (**Configure keys**, the Notes tab, the notes field, the Notes/Transcript divider, **This meeting**, **Prior context**), then the sidebar (TalkQTE, Notebook, Meetings, Settings, the sidebar divider). |
| Settings by keyboard | Enter on **Settings** opens it, and focus stays on that sidebar button. Tab then reaches the six section links, every control on Providers & keys, and the sidebar. Enter on a section link opens that section. Escape does nothing in Settings, as expected with no dialog open. |
| Companion window | It exists from launch as a hidden window with `WS_EX_TOPMOST` and `WS_EX_NOACTIVATE`. Starting the check showed it in about 0.3 s at the bottom right: 666 × 167 px at (2476, 1692), inside the 3156 × 1884 work area, 14 px from the right edge and 25 px above the taskbar. It showed "Mic only", **Stop microphone** and **Hide companion**. Stopping the check hid it. |
| Focus | **The companion took the foreground every time it appeared.** This happened with the notebook in front (check started by keyboard), with a maximized Edge window in front, with Edge in F11 full-screen (check started through UI Automation), and at 150%. Keyboard focus left the window in front. Cause: tao shows an existing window with `SW_SHOW`, which activates it despite `WS_EX_NOACTIVATE`. The fix, showing it with `SW_SHOWNOACTIVATE`, is in review as [#705](https://github.com/connorburgess/talkqte/pull/705). With Edge in front, the notebook also rose above Edge. That may come from UI Automation invoking the notebook's button rather than from the companion. |
| Staying on top | Edge was then brought back to the front, maximized and in F11 full-screen. The companion stayed above it: it is first in the z-order, and a hit test at its centre returns it. |
| Scaling without signing out | The scale was changed for the user while the companion was showing, then set back to 200%. At 150% it rescaled to 502 × 127 px at (2646, 1764), inside the 3156 × 1908 work area. It took the same frame when shown again at 150%. At 100% it was 336 × 85 px at (2816, 1836), inside a 3156 × 1932 work area. The notebook followed each change. |
| Microphone privacy switch | The per-user value for "Let desktop apps access your microphone" was set to off in the registry, not through the Settings page. The check then started and showed **On · Quiet input**, not the device error the code expects, and Windows logged no microphone use by TalkQTE. The value was put back afterwards. |

The VM's microphone input is the host's, passed through by Parallels. For the later companion runs, that endpoint was disabled through Plug and Play. Windows reported the disable as pending (status `Error`), and the check still ran with Windows' microphone-in-use icon showing. So for about three minutes in total the check may have had the host microphone open. It only meters: nothing was recorded, transcribed or sent, and it read "Quiet input" throughout. The endpoint was re-enabled afterwards and reads OK.

Notes on method:

- Parallels' "Activate Windows now" prompt (the VM is not activated) appeared once over the app and took the keys meant for it. It was closed through UI Automation and that step was repeated.
- While the display was at 100%, new PowerShell processes in the user's session hung before running anything. The scale was set back with a small compiled program, after which PowerShell started normally. This affected the test harness, not TalkQTE.
- Edge ran with a scratch profile that was deleted afterwards.

Clean-up:

- Closing the notebook ended the app within 1 s, with no TalkQTE WebView2 process left.
- The silent uninstall exited 0 and removed the install folder and uninstall entry.
- The test's app data and settings file were deleted, and the earlier development build's cache was put back. No TalkQTE credential exists.
- The privacy value, the microphone endpoint and the 200% scale were restored.
- The scratch folder and scheduled tasks were removed. The VM was left running and signed in.

**UI/UX checkpoint:** on Windows 11 Arm in Parallels, onboarding, the notebook and Settings can be used by keyboard alone, and the companion stays on top of maximized and full-screen windows and inside the work area across scaling changes. It must not take focus, and in this build it does. That is fixed in #705, which needs the same check on its build.

Still needs a person or a real PC:

- Screen sharing.
- A real meeting app (Teams, Meet in a browser) in full-screen.
- A real cue, which uses a larger frame than the compact bar.
- Reaching the companion's own buttons by keyboard. It is not focusable, so Tab never gets there.
- Screen readers.
- Multiple displays.
- Real audio devices.
- x64 and physical PCs.

### Focus recheck after #705, 7 December 2026

The same checks were repeated with the CI Arm64 installer for main at `57a36b8`, which contains [#705](https://github.com/connorburgess/talkqte/pull/705), from the [Windows and Ubuntu builds run 47703375837](https://github.com/connorburgess/talkqte/actions/runs/47703375837) (all four jobs passed). The installer was 5,238,105 bytes, SHA-256 `bf769801…3f54947f`, matching the artifact.

First, "Let desktop apps access your microphone" was turned off on the Settings page, through UI Automation, so the microphone check could not open the input. The page wrote the same per-user value (`ConsentStore\microphone\NonPackaged` = `Deny`) that was set directly in the first pass. A host-side screenshot during the check showed no microphone-in-use icon.

| Check | Result |
| --- | --- |
| Privacy switch off | The check stopped with "Microphone monitoring stopped. Check your input device, and that Settings › Privacy & security › Microphone lets desktop apps use it, then try again." The companion bar read "Mic only · Unavailable". This differs from the first pass, where the same registry value was written without the Settings page and the check ran. |
| Notebook in front | Focus was on **Start microphone** and Enter started the check. The companion appeared in about 0.4 s, and the foreground stayed on the notebook. Keyboard focus stayed in the notebook, moving from the button to the page after the error. |
| Maximized Edge in front | The check was started through UI Automation, and the companion appeared in about 0.3 s. The foreground went to the notebook, never to the companion. A control showed the cause: with Edge in front, invoking a notebook link that does not show the companion also brought the notebook to the front. So in the first pass, the notebook rising above Edge came from the test's UI Automation invoke, not from the companion. |
| Full-screen Edge in front | The same: the foreground went to the notebook through the invoke, and never to the companion. With Edge back in front, the companion stayed first in the z-order and on top at its centre. |

UI Automation into the notebook timed out once while full-screen Edge covered it. A leftover window menu, opened by the harness's Alt key, also swallowed keys. Restarting the app cleared both, and the checks above ran on the fresh instance. Clean-up was as in the first pass: the switch was turned back on through the Settings page, Edge's scratch profile was closed, TalkQTE was uninstalled and its data removed, earlier data was put back, and the scratch folder and tasks were deleted.

**UI/UX checkpoint:** since #705, the companion no longer takes the foreground on Windows. Still open: a cue arriving while another app has been in front for a while with no UI Automation involved (here the check had to be started from the notebook), screen sharing, real meeting apps, keyboard access to the companion's own buttons, screen readers, multiple displays, real devices, x64 and physical PCs.

### Call audio first check in the VM, 7 December 2026

This was the first check of [#710](https://github.com/connorburgess/talkqte/pull/710) (Windows call audio through WASAPI process loopback) in the same Arm64 VM, done as in the [7 December D2 pass](#companion-keyboard-and-scaling-in-the-vm-7-december-2026), with no provider keys.

**Main did not start on Windows.** The Windows Arm64 installer job for main at `01f8b1c3` ([run 47711955229](https://github.com/connorburgess/talkqte/actions/runs/47711955229)) failed its launch check with "TalkQTE exited right after its window appeared", so no installer was uploaded. Since #710 the application-audio host is installed on Windows too, and at startup it adds the `allow-application-audio` permission. `build.rs` generated that permission for macOS only, so startup failed about a second after the window appeared. The Windows Arm Rust check did not catch it, because the test that drives the command through the generated manifest was in the macOS-only host tests. [#715](https://github.com/connorburgess/talkqte/pull/715) registers the command on Windows and moves that test into a module Windows builds too.

The check below therefore used the Arm64 installer of #715's head `a4894c8` (main `01f8b1c3` plus the fix), from the [Windows and Ubuntu builds run 47714100931](https://github.com/connorburgess/talkqte/actions/runs/47714100931), whose four jobs passed:

- Installer: 5,659,296 bytes, SHA-256 `feffbedb…2da07d2f`, matching the artifact.
- `talkqte.exe`: 23,301,120 bytes, `NotSigned`.

The window appeared within a second of launch and the app stayed up. "Let desktop apps access your microphone" was turned off for the run (`NonPackaged` = `Deny`) and back on afterwards; nothing opened the microphone, and no app was using it before or after.

| Check | Result |
| --- | --- |
| (1) Onboarding | Step 1's Windows card says live sessions "hear your microphone and system audio: every app except TalkQTE, including the one your call is in (Windows 10 version 2004 or later; older versions hear the microphone only)". Step 3 has a **System audio** card ("Used from session start"), worded as #710 says: no Windows prompt, starting a session is the only consent step, Stop releases it, and Windows 10 version 2004 or later is needed. Step 4 says Stop "releases the microphone and system audio capture". Its **Start live session** was disabled with no keys. |
| (1) Notebook hint | "On Windows, live sessions hear your microphone and, as a second stream, system audio: every app except TalkQTE, including the one your call is in. Windows does not ask…", under "Nothing is captured. Add your Anthropic API key in Settings to start a live session." No **Start live session** button was shown, only **Configure keys**. |
| (1) Settings | The live-transcription line names "macOS 14.2+ and Windows 10 version 2004+" for system audio. The **Permissions** panel names Windows Credential Manager and says Windows asks with no prompt; it does not mention system audio, which needs no permission on Windows. |
| (2) Processing review | Not reached. The review sentence that names "Windows system audio (all apps except TalkQTE)" is built only from a usable transcription source, and a live session refuses to start before capture or review when no provider key is set (`live_unavailable` in `start_live_session_with`). |
| (3) Process loopback | Not reached, for the same reason: without keys no session starts, so loopback never attaches. The notebook offers no application picker, and the application-audio host's start also needs a transcription source, so neither path can capture without keys. Not checked: `Them` with a fictional tone playing, TalkQTE's own playback being excluded, Stop releasing the capture, and the microphone-only fallback's Windows wording. |
| Close and uninstall | Closing the window ended the app with no WebView2 process left. The silent uninstall exited 0 and removed the install folder and uninstall entry. No TalkQTE credential was created. |

Screenshots were taken through the guest and kept out of the repository. Clean-up was as in the D2 pass: app data written by the run was deleted, the earlier development build's WebView2 cache was put back, the microphone switch was restored to Allow, and the scratch folder and scheduled task were removed. The VM was left running and signed in.

**Still needs keys or a person:** (2) and (3) above need a provider key in the VM, so a key-holding run must be approved first. It should play only a fictional, generated tone or recording, with the desktop-app microphone switch off. The real-machine items under [Windows application and call audio](#windows-application-and-call-audio) still stand.

### Call audio check with provider keys, 7 December 2026

The owner approved putting provider keys into the VM for this check, on these conditions: fictional audio only, "Let desktop apps access your microphone" off for the whole run, the keys and the app removed afterwards, and spend within the lab budget. The check used the Windows Arm64 installer of main at `a9bd4ab` ([Windows and Ubuntu builds run 47718004386](https://github.com/connorburgess/talkqte/actions/runs/47718004386); its Windows Arm64 job passed, and its Ubuntu arm64 job failed). Main's later commits up to `a2fdbebf` changed only documentation. The installer was 5,660,807 bytes, SHA-256 `1e6749d0…abc28b6c`, matching the artifact, and the app showed `0.1.0 · a9bd4ab`. Echo cancellation on Windows ([#716](https://github.com/connorburgess/talkqte/pull/716)) merged after this check and is not in this build.

The microphone switch was turned off on the Settings page. Writing only its registry value had again left the page showing it on. A Deepgram key and an Anthropic key were saved through Settings into Windows Credential Manager. A live session also needs a cue-provider key, and a placeholder key would be rejected by the key check. Each key reached the guest through a short-lived file readable only by the signed-in user and SYSTEM, and the automation deleted it before filling the field. The fictional audio was a generated 440 Hz warbling tone, played in the guest.

| Check | Result |
| --- | --- |
| Before Start | The notebook says "Ready for a meeting", with the Windows system-audio wording from the first check. **Start live session** is enabled, with "Start sends session audio to Deepgram; recent lines to Anthropic." Its **Processing details** say capture and processing begin at Start. |
| (1) Processing review sentence | Not seen. The sentence that names "Windows system audio (all apps except TalkQTE)" is built when the session starts, and the app crashed before it was shown. |
| **Start live session** | **TalkQTE crashed every time**, 3.8 to 6 seconds after Start (three runs, see below). The companion window appeared first. No microphone use was recorded, and TalkQTE never had an established HTTPS connection in any sample, so no audio reached a provider. |
| (2) `Them` attaches; (3) own playback excluded; (4) Stop releases capture | Not reached, because of the crash. |
| (5) Microphone-only fallback wording | Not triggered. That fallback covers system audio failing while the microphone works. With the switch off, call audio cannot start, because the session starts call audio only after the microphone stream opens (`start_live_session_with` in `lib.rs`). With the switch on, the guest's audio input is the Mac's default microphone (`sound0 mixer='Default'`). |
| Settings microphone check, switch off | Stopped cleanly with no crash: "Microphone monitoring stopped. Check your input device, and that Settings › Privacy & security › Microphone lets desktop apps use it, then try again." |

**The crash.** Windows Error Reporting recorded the same fault each time: `talkqte.exe` 0.1.0.0 (time stamp `0x6b15f4f6`), faulting module `ntdll.dll` 10.0.26100.9974, exception `0xc0000409`, fault offset `0x104c0c`, exception data `0x23`. A Rust panic would have used fast-fail code 7 and printed to stderr. Here stderr, redirected to a file, stayed empty. So this looks like a native fail-fast, not a Rust panic; code `0x23` appears to be a heap-related fast-fail. Timings were 3.8 s and 4.0 s with nothing playing and the VM's sound device disconnected, and about 6 s in the run where the automation was busy. That fits the microphone controller's 3-second no-input timeout (`INPUT_TIMEOUT`) followed by the session's teardown. Even with the switch off, the cpal stream opens and then delivers nothing, so the start counts as successful and WASAPI process loopback is started beside it. No process dump was taken, because one would contain the keys. **Cause, found afterwards:** the `PROPVARIANT` used for loopback activation. windows 0.62.2 does give it a destructor (in the crate's `extensions` module, not the generated bindings), which calls `PropVariantClear`. For `VT_BLOB` that passes the blob pointer to `CoTaskMemFree`, and the blob pointed at the activation parameters on the stack. Fast-fail code `0x23` is `FAST_FAIL_UNEXPECTED_HEAP_EXCEPTION`. A Windows-only test that starts and stops call audio reproduced the crash on the CI runners: Arm64 exited with `0xc0000409` and x64 with `STATUS_HEAP_CORRUPTION`, as soon as the loopback client had started. Fixed by never dropping that variant. Why the VM run died 3.8 to 6 s after Start, rather than at once, was not traced.

Spend: a lab ledger row (`windows-d3-vm-keys`, $0.50 ceiling) was reserved before the keys were saved and settled at $0, since no provider request was made. The keys were not checked from Settings.

Clean-up: both TalkQTE credentials were deleted from Credential Manager (none left). TalkQTE was uninstalled (exit 0; no install folder or uninstall entry left). The run's app data was removed, and the earlier development build's data was put back. The microphone switch was turned back on through the Settings page, and the scratch folder and scheduled task were deleted. The tone played through the Mac's speakers, which the owner heard. After that the VM's sound device was disconnected on the host. It was reconnected at the end, as the owner had it, with no player left running. Future runs should disconnect or mute the VM's sound output before any fictional audio plays.

**Still open for D3:** (1) to (5) on a build with the crash fix. A silent capture check needs a host-side setup that keeps VM audio off the Mac's speakers while process loopback still receives audio; this has not been tried.

### Call audio rerun on the crash-fixed build, 7 December 2026

The same check was run again on the Windows Arm64 installer of main at `fe59f6cd`, which carries the crash fix ([#727](https://github.com/connorburgess/talkqte/pull/727)), from [Windows and Ubuntu builds run 47754550467](https://github.com/connorburgess/talkqte/actions/runs/47754550467). Its Windows Arm64 job passed. The installer was 5,661,422 bytes, SHA-256 `9bb56a3e…63a6ff76`, matching the artifact's `SHA256SUMS.txt` on the Mac and again in the guest, and the app showed `0.1.0 · fe59f6c`. The owner's conditions were unchanged, and the microphone switch was again turned off on the Settings page. A Deepgram key and an Anthropic key were saved through Settings into Credential Manager. Each key reached the guest the same way as before, through a short-lived file readable only by the signed-in user and SYSTEM, deleted before the fields were filled; no clipboard was used.

**Silent audio route.** Before any audio played, the VM's sound output was switched on the host from `Default` to Parallels' **Mute** device (`prlctl set "Windows 11" --device-set sound0 --output Mute`; `prlsrvctl info` lists it as `Null_out`), which sends nothing to the Mac. The guest kept its **Speakers (High Definition Audio Device)** endpoint. A generated tone played in the guest moved that endpoint's peak meter (`IAudioMeterInformation`) to 0.275, with 0 before and after, so applications still render inside the guest with the Mac silent. Whether process loopback captures through this route was not shown, because no session got as far as capture (below). The output was set back to `Default` at the end.

| Check | Result |
| --- | --- |
| Before Start | As in the earlier check: "Ready for a meeting", the Windows system-audio wording, and **Start live session** enabled. |
| **Start live session** | No crash, in two runs. The session ended within 0.8 seconds: the notebook went back to "Ready for a meeting" and said "Live session ended.", and the companion showed "Mic only · Unavailable". TalkQTE made no HTTPS connection at any sample, so nothing reached a provider. No reason was found in the notebook's UI Automation text. The Windows activation dialog covered part of the window in the screenshots. |
| Why it ended | With "Let desktop apps access your microphone" off, the microphone fails to start. In `start_live_session_with` (`lib.rs`), a microphone start error ends the session with nothing in it, and call audio (`start_system_audio_tap`) is started only after the microphone has started. In the earlier check, on `a9bd4ab`, the microphone opened and then stalled, and the app crashed about 4 seconds later. This build ends the session at once. Why the microphone behaves differently was not traced. |
| (1) Processing review sentence | Not shown: the session ended before it. |
| (2) `Them` attaches; (3) own playback excluded; (4) Stop releases capture | Not reached. Call audio does not start while the microphone switch is off. The run had prepared generated speech (Windows text to speech of invented sentences) played by an ordinary process. For (3), the run also had the same player started as a child of `talkqte.exe`, which the loopback's `EXCLUDE_TARGET_PROCESS_TREE` should leave out. Both rendered in the guest, but no session was listening. |
| (5) Microphone-only fallback wording | Not triggered, for the reason recorded in the earlier check. |

Spend: a new lab ledger row (`windows-d3-vm-keys-fixed-build`, $0.50 ceiling) was reserved before the keys were saved, and settled at $0. Clean-up: both credentials were deleted from Credential Manager (none left). TalkQTE was uninstalled (no install folder or uninstall entry left), its run data removed and the earlier development build's data put back. The microphone switch was turned back on through the Settings page, the scratch folder and scheduled task were deleted, and no player was left running. The VM's sound output is back to `Default`. Nothing was heard on the Mac.

**Still open for D3:** (1) to (5). Under the owner's condition that the microphone switch stays off for the whole run, a live session on this build cannot reach call audio, because call audio starts only after the microphone starts. Two ways forward, each needing a decision: let the switch be on for a run, with the guest's input carrying no real sound (Parallels lists no silent input device, so the VM's input would have to be disconnected or pointed elsewhere, which has not been tried); or change the app so a session can start with call audio alone when the microphone cannot open.

### Call-audio-only run in the VM, 7 December 2026

Run on the Windows Arm64 installer of main at `318b2bb5`, which keeps a session running on call audio when the microphone cannot open ([#733](https://github.com/connorburgess/talkqte/pull/733)). It came from [Windows and Ubuntu builds run 47760814809](https://github.com/connorburgess/talkqte/actions/runs/47760814809), where all four jobs passed. The installer was 5,647,504 bytes, SHA-256 `320809f3…506f95a7`, matching `SHA256SUMS.txt` on the Mac and in the guest. The app showed `0.1.0 · 318b2bb`. The conditions were unchanged:

- "Let desktop apps access your microphone" was off for the whole run, set through the Settings page.
- The VM's sound output was on Parallels' **Mute** device.
- The Deepgram and Anthropic keys went in through short-lived, user-only files deleted before the fields were filled, with no clipboard.
- A $0.50 ledger row was reserved first.

Audio was generated speech: Windows text to speech of invented sentences, saved as WAV and played in the guest by a hidden player.

| Check | Result |
| --- | --- |
| Start with the microphone switch off | The session kept running. The notebook and the companion said "Call audio only · microphone unavailable", and the notebook added "The microphone did not start, so your own voice is not transcribed. Only call audio is heard. To fix it, turn on Let desktop apps access your microphone in Windows Settings…". One HTTPS connection was open while the session ran. |
| (1) Processing review sentence names Windows system audio | **Not seen.** With the person's own keys, cues are approved at Start, so the **Review processing** form that shows the sentence is not offered. **Approved sources for this session** lists the cue model only. After **Turn off cues**, the notebook offers only to turn the model connection back on. The call-audio-only wording ("…Windows system audio (all apps except TalkQTE), not your microphone,…") is covered by a unit test in `transcription/cloud.rs`, but it was not seen on screen. |
| (2) `Them` attaches, and loopback captures through Mute | **Yes.** The saved meeting (130 s, source `application`, transcribed by Deepgram) holds three transcriptions of the sentence, one for each time the ordinary player played it, for example "The garden budget is $400, and Priya will send a draft on Thursday." The Mac stayed silent. The guest speakers' peak meter read about 0.95 during each play. |
| (3) TalkQTE's own playback excluded | **Yes, for TalkQTE's process tree.** A different invented sentence was played twice, between the first two plays above, by a player started as a child of `talkqte.exe` (parent process set on creation). None of its words appear in the transcript, although the guest meter read about 0.83 to 0.91 while it played. TalkQTE's own WebView2 played nothing, so this stands in for the app's own sound. |
| (4) Stop releases the capture | **Yes.** **Stop live session** (an expand button), then **End meeting**: the Deepgram connection closed within 3 seconds, the meeting was saved, and the notebook returned to "Ready for a meeting". TalkQTE's thread count fell from 31 while live to 25 or 26, against 23 before Start. Two short sessions later started and stopped the same way. Windows does not list process loopback as microphone use, so there is no system indicator to check. |
| (5) Microphone-only fallback wording | Not triggered. It needs call audio to fail while the microphone works, and the microphone was off. |

Two findings for later. While call audio alone runs, **Cue processing** still says "Pause and Turn off cues leave the microphone and transcript on until Stop. Use Stop live session above to release the microphone." In this session there is no microphone. Also, the run's first attempt to press **Stop live session** through UI Automation's Invoke pattern failed, because that button exposes only ExpandCollapse. The session ran on for about a minute until it was stopped through Expand.

Spend: the ledger row `windows-d3-vm-keys-call-audio-only` was reserved at $0.50 and settled at an estimated $0.05. That covers about 152 seconds of one Deepgram stream (130 s, then about 10 s and 12 s for the two short sessions) and at most a few cue requests (no cue was shown). The figure is an estimate, not a provider statement.

Clean-up:

- Both credentials were deleted, and TalkQTE was uninstalled (no install folder or uninstall entry left).
- The run's local and roaming app data, including the fictional saved meeting, was removed, and the earlier development build's data was put back.
- The microphone switch is back on through the Settings page.
- The scratch folder and scheduled task were deleted, and no player is left running.
- The VM's sound output is back to `Default`.

**Still open for D3:** (1) is not visible in an own-key session, so D3 is not ticked. Real meetings, real devices, x64 and physical PCs are untested.

### Where criterion (1) is shown with the person's own keys

With the person's own keys, cues are approved at Start, so the processing review that carries the sentence naming "Windows system audio (all apps except TalkQTE)" is never offered. Criterion (1) is now carried by three places that use the review's own wording (`SessionSources::application_described` and `heard` in `engine/sources.rs`, which the review sentence in `transcription/cloud.rs` is built from):

- **Before Start:** "Start sends your microphone and Windows system audio (all apps except TalkQTE) to Deepgram; recent lines to Anthropic." On macOS it says "macOS system audio". This comes from `audioSources` in the live status. Where this system has no call audio (a Windows older than version 2004, or a macOS without the Core Audio process tap), it names the microphone alone: "Start sends your microphone to Deepgram; …".
- **Approved sources for this session**, under Cue processing: a **Transcription** line names the transcription service and what its stream hears, for example "Transcription · Deepgram: Windows system audio (all apps except TalkQTE)" once the session runs on call audio alone.
- **The session's status line** while it runs, for example "Your microphone and Windows system audio (all apps except TalkQTE) · audio not recorded". A session on call audio alone keeps "Call audio only · microphone unavailable".

In a call-audio-only session, Cue processing now says to use Stop to release the call audio, not the microphone. **Stop live session** is a plain button with no `aria-expanded`, so UI Automation should offer Invoke for it; **End meeting** (or **End and save**) in the question it opens is a plain button too. A browser test checks these words and roles. The VM recheck below confirmed these words and roles on main `2b7744d1`.

### Review wording and Stop recheck in the VM, 7 December 2026

This was a short recheck on the Windows Arm64 installer of main at `2b7744d1`, which includes [#735](https://github.com/connorburgess/talkqte/pull/735). It came from [Windows and Ubuntu builds run 47774270859](https://github.com/connorburgess/talkqte/actions/runs/47774270859), where all four jobs passed. The installer was 5,688,101 bytes, SHA-256 `8f16a704…2981f8d0fe`, matching `SHA256SUMS.txt` on the Mac and in the guest, and the app showed `0.1.0 · 2b7744d`. The conditions were those of the [call-audio-only run](#call-audio-only-run-in-the-vm-7-december-2026):

- "Let desktop apps access your microphone" was off, set through the Settings page.
- The VM's output was on Parallels' **Mute** device.
- The keys went in through short-lived, user-only files with no clipboard.
- Generated speech of invented sentences was played in the guest.
- A $0.50 ledger row was reserved first.

The session ran for 32 seconds, and every button was pressed through UI Automation's Invoke pattern only.

| Check | Result |
| --- | --- |
| (1) Review wording names Windows system audio | **Yes.** Before Start, the notebook said "Start sends your microphone and Windows system audio (all apps except TalkQTE) to Deepgram; recent lines to Anthropic." While the session ran, **Approved sources for this session** said "Transcription · Deepgram: Windows system audio (all apps except TalkQTE)", and the status line said "Call audio only · microphone unavailable". |
| (2) `Them` attaches | **Yes.** The saved meeting (31.9 s, source `application`) holds "Hello team." and "The garden budget is $400. And Priya will send a draft on Thursday.", played by an ordinary player. |
| (3) TalkQTE's process tree excluded | **Yes.** A different sentence, played by a player started as a child of `talkqte.exe` (guest peak meter about 0.93), does not appear. |
| (4) Stop releases the capture | **Yes.** **Stop live session** and then **End meeting** both offered Invoke (patterns Invoke and ScrollItem) and both worked. Within 3 seconds the Deepgram connection was closed and TalkQTE's threads went from 30 to 27, then 26 (21 before Start). The meeting was saved and the notebook said "Live session ended". |
| Call-audio-only Stop copy | Cue processing said "Pause and Turn off cues leave the call audio and transcript on until Stop. Use Stop live session above to release the call audio." |
| (5) Microphone-only fallback wording | Not triggered: it needs call audio to fail while the microphone works. |

The VM key-run checks (1) to (4) are all met. These were the bar for this run, not D3's acceptance, so **D3 stays open**. Still open:

- the microphone side (`You`) with real input; the microphone was off by the owner's condition;
- device changes and recovery;
- the microphone-only fallback;
- physical PCs and x64.

Also not covered: TalkQTE's own WebView2 sound, as distinct from a child process, and real meetings.

Spend: the ledger row `windows-d3-vm-keys-review-recheck` was reserved at $0.50 and settled at an estimated $0.015: one 32-second Deepgram stream and at most a few cue requests, with no cue shown. The figure is an estimate, not a provider statement.

Clean-up:

- Both credentials were deleted, and TalkQTE was uninstalled (no install folder or uninstall entry left).
- The run's app data was removed, and the earlier data was put back.
- The microphone switch is back on through the Settings page.
- The scratch folder and scheduled task were deleted, and no player is left.
- The VM's sound output is back to `Default`.

## Ubuntu exploration

Parallels supports Ubuntu guests and documents installation from an ARM image on Apple silicon. Start with a supported Ubuntu LTS guest; record its exact version, architecture, desktop environment, display session, and audio configuration. [Ubuntu installation guide](https://kb.parallels.com/en/128445)

Build and launch the desktop prototype, then investigate cue focus/placement, accessibility, screen sharing, and both-side synthetic audio. Test the selected Wayland or X11 session explicitly. Record unsupported behavior and the cost of maintaining the native dependencies and packages. VM success is evidence for that configuration only.

The output is a feasibility record and a decision about a bounded Linux support target. It is not a commitment to every distribution, desktop environment, or CPU architecture.

### First VM result, 8 November 2026

Configuration: Ubuntu 26.04 LTS ARM64 (kernel 7.0) in Parallels 27.1.0 with matching guest tools, 2 virtual CPUs and 4 GiB memory. GNOME Shell 50 provides only a Wayland session. Built from app commit `b05b4dc` as an ordinary user with Rust 1.97.1 and Node.js 22.23.4, after installing `build-essential`, `pkg-config`, `libwebkit2gtk-4.1-dev` (WebKitGTK 2.52.6), `libayatana-appindicator3-dev`, `librsvg2-dev`, `libasound2-dev`, `libssl-dev`, and `libxdo-dev`.

| Check                         | Result                                                                                                                                                                                                                                                                    |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Frontend build and Rust tests | Passed; 30 Rust tests.                                                                                                                                                                                                                                                    |
| Native build                  | A native aarch64 ELF executable.                                                                                                                                                                                                                                          |
| Compiler warnings             | The same macOS-only dead-code warnings as Windows; the same fix is expected to apply but was not re-run here.                                                                                                                                                             |
| Launch and fictional demo     | In the logged-in GNOME Wayland session, the app stayed running and exposed its `TalkQTE` window to the accessibility interface (AT-SPI). Through AT-SPI, **Try demo** showed “Who will take the first draft?” and **End demo** worked; the app exited cleanly on SIGTERM. |

Wayland reports window positions as 0,0 to the accessibility interface, so this check could not confirm where the companion appears or whether it stays on top. Next: check companion placement, focus and stacking under Wayland, keyboard access and the screen reader, and both-side synthetic audio. General Linux support remains undecided.

### Companion accessibility check, 9 November 2026

In the same Ubuntu ARM64 GNOME Wayland VM, the fictional demo on commit `b05b4dc` exposed both the notebook and companion as AT-SPI frames (1024 × 736 and 320 × 76). Both reported position `(0, 0)`, so these coordinates do not establish actual placement or stacking. The fictional question appeared; the **Why?** and **Dismiss** buttons reported focusable and accepted AT-SPI focus. A synthesized Return key did not open context, so keyboard activation remains unverified; this check cannot distinguish an application issue from Wayland input synthesis restrictions. The demo ended and the test process exited on SIGTERM. No screen-reader, physical keyboard, cross-app focus, or stacking result is claimed.

### Current headless build, 11 November 2026

App commit `ab8d369` builds in an isolated checkout in the Ubuntu 26.04 LTS ARM64 guest. The current configuration is Linux 7.0.0-42, GNOME Shell 50.1, two virtual CPUs and 4 GiB assigned memory, with Parallels 27.1.0 and matching guest tools. WebKitGTK is 2.52.6 and GTK is 3.24.52. The check reused the existing Node.js 22.23.4, npm 10.9.9 and Rust 1.97.1 binaries; no system package, guest-tool or VM configuration change was needed.

The dependency preparation and validation commands passed:

```sh
npm ci --no-audit --no-fund
cargo fetch --manifest-path src-tauri/Cargo.toml --locked
npm run build
CARGO_NET_OFFLINE=true cargo test --manifest-path src-tauri/Cargo.toml --locked
CARGO_NET_OFFLINE=true npm run tauri -- build --debug --no-bundle --ci
```

The native test run passed all **297 tests**, with no failures or ignored tests. The desktop build produced an aarch64 ELF executable. Both used the default features, one Cargo build job, and `CARGO_PROFILE_DEV_DEBUG=0` / `CARGO_PROFILE_TEST_DEBUG=0` to reduce debug-information memory and disk use. Cargo's offline setting applies after dependency retrieval; it is not a claim that dependency setup or every test has no network access. The tests use fictional inputs and local test servers, with no real account, meeting capture or model trial. The isolated source, dependency caches and build output occupied about 2.9 GiB after completion; this is one development setup's footprint, not an application delivery budget.

**UI/UX checkpoint:** no application window was opened. The guest had only a Wayland login-screen session, so the earlier demo and companion observations above do not validate this current executable. Launch, keyboard activation, focus, placement/stacking and screen-reader checks still need a signed-in desktop. Audio, screen sharing, packaging, updates and physical-device support are not established by this build. The Ubuntu roadmap item stays open and general Linux support remains undecided.

Next acceptance: launch this build in an available signed-in session, start and end the fictional demo, verify notebook disclosure/dismissal by keyboard and observe companion placement and cross-app focus. Preserve existing applications and stop before any capture or meeting access that has not been explicitly authorized.

### Save dialog through the desktop portal, 30 November 2026

On Linux the notes export save dialog now goes through xdg-desktop-portal instead of a GTK 3 dialog, so the desktop needs a running portal service. The Tauri 2.13 update required this: the dialog plugin's GTK 3 backend cannot be built alongside the GTK bindings Tauri 2.13 uses. macOS and Windows dialogs are unchanged. The save dialog has not been opened on a real Linux desktop since the change: the hosted Ubuntu job installs and launches the package but opens no dialog.

### CI AppImage in the signed-in session, 7 December 2026

Main was at `2fdd123` when the check ran. Its ARM64 AppImage came from the [Windows and Ubuntu builds run 47684656717](https://github.com/connorburgess/talkqte/actions/runs/47684656717) on that commit (all four jobs passed). Nothing was built or installed in the VM; the AppImage ran from a scratch folder.

Configuration: Ubuntu 26.04 LTS ARM64, Linux 7.0.0-44, two virtual CPUs and 4 GiB memory, Parallels 27.1.0 (58756) with 27.1.0 guest tools. GNOME Shell 50.1, **Wayland** session (`XDG_SESSION_TYPE=wayland`, Xwayland present), PipeWire with WirePlumber, GNOME Keyring running. The guest's own WebKitGTK is 2.52.6 (`2.52.6-0ubuntu0.26.04.1`) and GTK 3.24.52, but the AppImage carries its own: WebKitGTK `2.52.6-0ubuntu0.24.04.2` from the Ubuntu 24.04 runner that built it. The guest has no `libfuse2`; the AppImage's static runtime mounted itself through FUSE 3 anyway, with no extraction flag.

The owner's desktop session was signed in but its screen was locked and blank, and it was not unlocked. Nothing could be seen or captured from the screen, so every result below comes from the accessibility interface (AT-SPI): reading the app's window tree and pressing its buttons through AT-SPI actions, as on [8 November](#first-vm-result-8-november-2026). The app ran as the signed-in user, with its data, settings and caches redirected to the scratch folder, so this was a first run.

| Check | Result |
| --- | --- |
| AppImage | `TalkQTE_0.1.0_aarch64.AppImage`, 85,625,352 bytes; SHA-256 `1f7c1d6c…7566698`, matching the artifact's `SHA256SUMS.txt` inside the VM. |
| Main window | Opened: one `TalkQTE` frame, 1024 × 736, with version `0.1.0 · 2fdd123` in the sidebar. The app stayed running until stopped. Its only console output was a Fontconfig warning and "GStreamer element appsink not found"; neither affected anything checked here. |
| First-run onboarding | Shown on first launch. Step 1, "One quiet cue beside your live call", is marked **Alpha · Linux** and says live sessions on Linux hear the microphone only. Step 2 lists the five provider keys, all **Not set**. Step 3, "What TalkQTE will use later", says Linux asks for no microphone permission and that hearing another application is not available on Linux yet. Step 4 explains starting and stopping a live session. **Go to the notebook** finished setup. |
| Notebook with no keys | "No session yet. Nothing is captured. Add your Anthropic API key in Settings to start a live session", the Linux microphone-only note, and **Configure keys**. Dictation asks for a Deepgram key; the cue panel reads "Live cues are unavailable". |
| Settings, key store | Providers & keys says keys are "stored in your desktop keyring" and "kept in your desktop keyring"; the Permissions block offers **Check permissions** against "your desktop keyring". That check was not pressed and no key was entered. |
| Microphone check | **Start microphone** turned the check On with "Quiet input" and "Input: Default Audio Device". PipeWire showed a `talkqte` capture stream on the guest's only source (Parallels "Built-in Audio Analog Stereo"). **Stop microphone** returned it to Off and the stream left PipeWire's list. The check was on for about four seconds; nothing was recorded or sent. |
| Companion | Appeared only during the microphone check: a `TalkQTE companion` frame, 320 × 200, showing "Mic only", On, **Stop microphone**, **Hide companion** and a position control. It closed when the check stopped. Wayland reports every window at `(0, 0)` to AT-SPI, so where it appeared and whether it stays on top are unknown. |
| Other Settings wording | Camera check, call-start offers, calendar prompts and agenda, and the menu bar and login item each say "Not available on Linux yet". One slip: the audio recording setting says the recording is kept "only on this Mac" on Linux too. |

Afterwards the app was stopped, the scratch folder (AppImage, scripts and app data) removed, and no TalkQTE process or mount was left. The session was left signed in and locked, as found.

Not validated: anything visual (layout, rendering, the companion's place on screen, stacking over other apps, focus), keyboard and screen-reader use, saving or reading a key in the keyring (and its unlock prompt), a live session, providers, the save dialog, X11, real meetings and physical machines. The `.deb` was not installed in the VM. The roadmap item stays open: companion placement and audio behaviour beyond the microphone check still need an unlocked session or a real machine.

### Visual and keyboard check in the unlocked session, 7 December 2026

The same VM, now unlocked, ran the CI ARM64 AppImage of `01f8b1c` from the [Windows and Ubuntu builds run 47711955229](https://github.com/connorburgess/talkqte/actions/runs/47711955229). That was the newest ARM64 AppImage of main: on the next code commit, `a9bd4ab` (PR #715), the Ubuntu ARM64 job failed on a flaky Deepgram unit test, which PR #718 has since fixed. That commit's diff changes only how Windows builds register a command, so the Linux app is the same. The AppImage's SHA-256, `a65d22ca…b20b3`, matched the artifact's `SHA256SUMS.txt` inside the VM. The configuration is as [above](#ci-appimage-in-the-signed-in-session-7-december-2026), with a 1024 × 768 screen. The app ran as the signed-in user from a scratch folder, with its data, settings and caches redirected there, so each launch was a first run.

How it was checked: by eye, from private screenshots of the VM's screen taken with `prlctl capture` (there was no screen recording). Keys were sent to the guest with `prlctl send-key-event`, and the keyboard was the only input until key events stopped reaching the guest (see the last row); the remaining steps then used AT-SPI actions. Before the microphone check, the VM's sound input was switched to Parallels' **Mute** device and the guest's default source was muted, so nothing from the Mac's microphone reached the guest. Both were restored afterwards.

| Check | Result |
| --- | --- |
| Main window | Fills the screen below the top bar (1024 × 736), with a title bar and a close button drawn by GNOME. The layout is intact at this size: the sidebar (Notebook, Meetings, Settings, version `0.1.0 · 01f8b1c`), the notebook's Notes / Transcript / Ask tabs, the Cues panel, **This meeting** and **Prior context**. Text, fonts and the amber focus rings render cleanly. In Settings, the six section links wrap to a second row ("Privacy & setup"). Started without desktop integration, the app shows a generic icon in the dock. |
| Onboarding | Steps 1 to 4 read as intended and were completed by keyboard alone: Tab, Shift+Tab and Enter, with focus moving to each step's heading. The "this computer" wording from PR #708 appears in step 1 ("audio and text go from this computer to those providers") and in step 4 ("starts capture on this computer"). Two copy faults: step 1 says the companion "stays on top of other windows", which is not true here (see Companion stacking), and step 3 says hearing one application is "macOS-only for now", although Windows has it since PR #710. Onboarding opens again at each launch while no key is set, which is the intended behaviour. |
| Notebook with no keys | As on the locked check: "No session yet", the Linux microphone-only note, **Configure keys**, "Live cues are unavailable", and the footer about local saving. |
| Settings | Reached by Shift+Tab to **Settings** and Enter. The subtitle reads "… and privacy on this computer". The section links are moved through with Tab, not the arrow keys, and Enter jumps to a section. Under Meetings & storage, **Where meetings are stored** (opened with Enter) reads "Stored unencrypted in `~/.local/share/com.talkqte.desktop/meetings`, readable only by your account" (PR #712), and the saving note says audio is kept "only on this computer". Keys are "stored in your desktop keyring". |
| Microphone check and Stop | **Start microphone**, pressed with Enter, turned the check On with "Quiet input", and PipeWire showed a `talkqte` capture stream on the muted source. GNOME's microphone indicator appeared in the top bar. **Stop microphone**, pressed with Space once the notebook had focus back, returned the check to Off, and the stream and the indicator went away. The check was repeated once through AT-SPI with the same result. Nothing was recorded or sent. |
| Companion placement | Both times it opened in the **middle of the screen**, over the Settings page, not at the edge its placement code asks for: under Wayland the desktop places windows and ignores an app's requested position. The first time it was 320 × 200, a dark panel with the "Mic only" bar in its middle. The second time it was 320 × 76, the bar alone. |
| Companion focus | Both times the companion became the **active window** when it appeared (AT-SPI reported `TalkQTE companion` as active), and the main window's title turned grey. Keys then no longer reached the notebook: Space on the focused **Stop microphone** did nothing. Alt+Tab activated the companion again rather than the notebook. Alt+` (switch between an app's windows) gave the notebook its focus back. tao already creates the companion with `accept_focus` off, but GNOME's Wayland session activates it anyway. |
| Companion stacking | Once the notebook was active again, the companion went **behind** it and stayed hidden until the check stopped. `alwaysOnTop` has no effect in a GNOME Wayland session, because Wayland lets the compositor, not the app, decide which window is on top. Over a call app the companion would fall behind as soon as the call window is clicked. |
| Keyboard caveats | WebKitGTK's own link menu (Open Link, Open Link in New Window, Download Linked File, Copy Link Location) opened once on a Settings section link, from a key event meant to scroll the page. Twice the main window lost focus to nothing while no TalkQTE window was being shown. After the app was restarted, key events from Parallels stopped reaching the guest at all, even the Super key. The coordinator reported that the owner closed a process in the VM by mistake at about this time, thinking it was the Mac app, and was likely using the VM's window. So these focus losses are not counted against the app. |

The companion focus and stacking results are limits of the GNOME Wayland session that the app's window settings cannot overcome there. The onboarding copy that promises otherwise is corrected in a separate draft pull request. Placing the companion and keeping it in front under Wayland would need another approach, such as a GNOME Shell extension or the layer-shell protocol (which GNOME does not offer). That is a question for **D6**, not a fix in this build.

Afterwards the app was stopped, the scratch folder removed, the microphone mute undone and the Parallels input set back to Default. No TalkQTE process was left.

Not validated: a live session, providers and any capture beyond the microphone check (they need a key), the companion over a real call app or a full-screen window, the screen reader, saving or reading a key in the keyring, the save dialog, X11, real meetings and physical machines. The roadmap item stays open for audio beyond the microphone check.

## Mobile validation

Follow the [mobile plan](mobile.md). Start with a readable touch interface and a foreground companion connected to an explicitly selected, authorized live session. A paired desktop must actually receive the meeting; pairing cannot obtain audio from a separate call on the phone by itself.

The longer-term goal remains joining Google Meet on the phone and receiving cues during that call. Same-phone audio access, simultaneous microphone use, background execution, and cue presentation each require platform-specific evidence. Keep the first paired experience and the phone-only goal distinct in releases.

## Evidence and release claims

Use fictional conversations and synthetic signals. Record app commit, OS, architecture, meeting app, audio route, and whether the result came from a VM or physical device. Keep private machine details and raw diagnostics outside the public repository.

A build is the first gate. Capture, listening/participation value, focus, accessibility, resource use, privacy, installation, and updates remain separate checks. Publish only the capabilities verified for the named release configuration.
