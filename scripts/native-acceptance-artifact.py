#!/usr/bin/env python3
"""Manual CI artifact preparation only. Never executes the built application."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import signal
import subprocess
import sys
import time

GIB = 1024 ** 3
IDENTIFIER = "com.talkqte.native-acceptance"
APP = Path("src-tauri/target/debug/bundle/macos/TalkQTE Synthetic Acceptance.app")
CONFIG = Path("src-tauri/tauri.acceptance.conf.json")
ENTITLEMENTS = Path("src-tauri/native-acceptance.entitlements.plist")
MANIFEST = Path("src-tauri/native_acceptance_manifest.rs")


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def sha(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(65536), b""):
            digest.update(block)
    return digest.hexdigest()


def validate_entitlements(value):
    require(value == {"com.apple.security.app-sandbox": True}
            and type(value.get("com.apple.security.app-sandbox")) is bool,
            "effective entitlements must be ONLY app-sandbox=true")


def validate_allowed(value, commands):
    expected = set(commands) | {"plugin:event|listen", "plugin:event|unlisten"}
    require(value.get("has_app_acl") is True, "compiled application ACL missing")
    require(len(value.get("commands", [])) == len(expected) and set(value.get("commands", [])) == expected,
            "compiled allowed-commands differs from host28 + event listen/unlisten")


def resource_error(free, load):
    # One GiB early-stop headroom above the mandatory five-GiB floor.
    if free < 6 * GIB:
        return "resource guard: less than 6GiB free (5GiB floor/headroom)"
    if load > 20:
        return "resource guard: load above20"
    return None


def sample(out):
    free = shutil.disk_usage(Path.cwd()).free
    load = os.getloadavg()[0]
    row = {"at": time.time(), "freeBytes": free, "load1": load}
    with (out / "resources.ndjson").open("a") as stream:
        stream.write(json.dumps(row) + "\n")
    return row


def guard(out):
    if (out / "BREACH").exists():
        raise RuntimeError((out / "BREACH").read_text())
    if (out / "watch.pid").exists() and not (out / "STOP").exists():
        heartbeat = out / "watch.heartbeat"
        require(heartbeat.exists() and time.time() - float(heartbeat.read_text()) < 5,
                "resource watcher heartbeat missing/stale; no build")
    row = sample(out)
    problem = resource_error(row["freeBytes"], row["load1"])
    if problem:
        (out / "BREACH").write_text(problem)
        raise RuntimeError(problem)


def watch(out):
    deadline = time.monotonic() + 30 * 60
    try:
        while time.monotonic() < deadline and not (out / "STOP").exists():
            row = sample(out)
            heartbeat = out / "watch.heartbeat.tmp"
            heartbeat.write_text(str(time.time()))
            heartbeat.replace(out / "watch.heartbeat")
            problem = resource_error(row["freeBytes"], row["load1"])
            if problem:
                (out / "BREACH").write_text(problem)
                return
            time.sleep(1)
    finally:
        (out / "watch.stopped").touch()


def stop_owned(child):
    # Popen created this session/group. Do not reap its leader before escalation:
    # retaining the child PID prevents reuse while signalling the owned group.
    if child.returncode is not None:
        return
    try:
        os.killpg(child.pid, signal.SIGTERM)
    except ProcessLookupError:
        child.wait(timeout=2)
        return
    deadline = time.monotonic() + 2
    while time.monotonic() < deadline:
        try:
            os.killpg(child.pid, 0)
        except ProcessLookupError:
            break
        time.sleep(0.05)
    try:
        os.killpg(child.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    child.wait(timeout=2)


def run_checked(out, argv, env=None, stdout=None, stderr=None):
    guard(out)
    with (out / "commands.log").open("a") as log:
        log.write(json.dumps(argv) + "\n")
    child = subprocess.Popen(argv, env=env, start_new_session=True, stdout=stdout, stderr=stderr)
    try:
        # WNOWAIT observes exit without reaping. Keep the leader PID reserved
        # through the final guard and owned-group cleanup, including descendants
        # surviving a leader that exited successfully or with an error.
        while True:
            status = os.waitid(os.P_PID, child.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT)
            guard(out)
            if status is not None:
                break
            time.sleep(0.1)
        require(status.si_code == os.CLD_EXITED and status.si_status == 0,
                f"command failed status{status.si_status}: {argv[0]}; offline cache miss is not permission to fetch")
    except BaseException:
        stop_owned(child)
        raise
    # Cleanup on successful completion too: a successful leader is not proof
    # that its process group has no live descendants. Reap only after cleanup.
    stop_owned(child)
    guard(out)


def preflight(out, expected):
    require(re.fullmatch(r"[0-9a-f]{40}", expected or ""), "expected_source_sha must be full lowercase SHA")
    actual = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    require(actual == expected == os.environ.get("GITHUB_SHA"), "checkout/dispatch ref/expected SHA mismatch")
    require(not subprocess.check_output(["git", "status", "--porcelain"], text=True), "source checkout is dirty")
    require(all(hasattr(os, key) for key in ["waitid", "WNOWAIT", "P_PID", "CLD_EXITED"]), "waitable-leader resource control unavailable")
    require(os.uname().machine == "arm64" and sys.platform == "darwin", "requires macOS Arm runner")
    require(shutil.disk_usage(Path.cwd()).free >= 15 * GIB, "requires >=15GiB initial free disk")
    require(plistlib.loads(ENTITLEMENTS.read_bytes()) == {"com.apple.security.app-sandbox": True}, "source entitlements widened")
    commands = re.findall(r'"([a-z_]+)"', MANIFEST.read_text())
    require(len(commands) == len(set(commands)) == 28, "host command list must remain28")
    config = json.loads(CONFIG.read_text())
    require(config["identifier"] == IDENTIFIER, "private source bundle ID required")
    require("live_status" not in commands, "live_status probes keychain presence")
    (out / "source.json").write_text(json.dumps({
        "source": actual, "workflowSha": os.environ.get("WORKFLOW_SOURCE_SHA"),
        "workflowRef": os.environ.get("WORKFLOW_SOURCE_REF"),
        "files": {str(p): sha(p) for p in [CONFIG, ENTITLEMENTS, MANIFEST,
                    Path("src-tauri/Cargo.lock"), Path("package-lock.json"),
                    Path(".github/workflows/native-acceptance.yml")]},
    }, indent=2))
    row = sample(out)
    require(row["load1"] <= 20, "initial load above20; no build")
    log = (out / "watch.log").open("w")
    env = dict(os.environ)
    env["RUNNER_TRACKING_ID"] = ""  # Own bounded watcher survives step changes.
    process = subprocess.Popen([sys.executable, __file__, "watch", "--out", str(out)],
                               env=env, stdout=log, stderr=subprocess.STDOUT,
                               start_new_session=True)
    (out / "watch.pid").write_text(str(process.pid))


def build(out):
    env = {key: value for key, value in os.environ.items()
           if not key.startswith(("TALKQTE_", "APPLE_", "TAURI_SIGNING_", "DYLD_"))
           and key not in {"RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS"}}
    env.update({"TAURI_CONFIG": CONFIG.read_text(), "CARGO_BUILD_JOBS": "1",
                "CARGO_NET_OFFLINE": "true", "RUSTUP_TOOLCHAIN": "1.97.1",
                "REMOVE_UNUSED_COMMANDS": str(Path("src-tauri").resolve())})
    (out / "build-start").write_text(str(time.time()))
    run_checked(out, ["npm", "run", "tauri", "--", "build", "--debug", "--ci",
                      "--features", "native-acceptance-host", "--config", str(CONFIG),
                      "--bundles", "app", "--", "--locked", "--offline"], env)


def verify(out, expected):
    guard(out)
    source = json.loads((out / "source.json").read_text())
    require(source["source"] == expected, "source receipt mismatch")
    for path, expected_hash in source["files"].items():
        require(sha(Path(path)) == expected_hash, "reviewed source/config/lock changed during build")
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() == expected,
            "source HEAD changed during build")
    require(not subprocess.check_output(["git", "diff", "--name-only"], text=True), "tracked source changed during build")
    config = json.loads(CONFIG.read_text())
    info = plistlib.loads((APP / "Contents/Info.plist").read_bytes())
    require(info.get("CFBundleIdentifier") == IDENTIFIER, "artifact bundleID not private")
    require(info.get("CFBundleExecutable") == "talkqte", "unexpected executable")
    require(APP.name == config["productName"] + ".app", "artifact/config bundle name mismatch")
    commands = re.findall(r'"([a-z_]+)"', MANIFEST.read_text())
    started = float((out / "build-start").read_text())
    candidates = []
    for allowed in Path("src-tauri/target/debug/build").glob("talkqte-*/out/allowed-commands.json"):
        output = allowed.parent.parent / "output"
        if allowed.stat().st_mtime < started or not output.exists():
            continue
        text = output.read_text()
        if (f"cargo:rustc-env=TALKQTE_BUILD_COMMIT={expected}" in text
                and "cargo:rustc-env=TALKQTE_BUILD_DIRTY=false" in text
                and "cargo:rustc-env=TALKQTE_BUILD_PROFILE=debug" in text):
            validate_allowed(json.loads(allowed.read_text()), commands)
            candidates.append(allowed)
    require(len(candidates) == 1, "need exactly one fresh expected-source debug compiled host ACL receipt")
    shutil.copyfile(candidates[0], out / "compiled-allowed-commands.json")
    shutil.copyfile(CONFIG, out / "reviewed-config.json")
    shutil.copyfile(ENTITLEMENTS, out / "reviewed-entitlements.plist")
    run_checked(out, ["codesign", "--force", "--sign", "-", "--timestamp=none", "--options", "runtime",
                      "--entitlements", str(ENTITLEMENTS), str(APP)])
    run_checked(out, ["codesign", "--verify", "--deep", "--strict", "--verbose=2", str(APP)])
    with (out / "effective-entitlements.plist").open("wb") as xml, (out / "codesign-inspection.stderr").open("wb") as errors:
        run_checked(out, ["codesign", "-d", "--entitlements", ":-", str(APP)], stdout=xml, stderr=errors)
    validate_entitlements(plistlib.loads((out / "effective-entitlements.plist").read_bytes()))
    with (out / "signature.txt").open("wb") as signature:
        run_checked(out, ["codesign", "-d", "--verbose=4", str(APP)], stdout=signature, stderr=subprocess.STDOUT)
    require(b"Signature=adhoc" in (out / "signature.txt").read_bytes(), "artifact must use ad-hoc signing, no developer identity")
    (out / "Info.plist").write_bytes((APP / "Contents/Info.plist").read_bytes())
    files = {}
    for path in sorted(APP.rglob("*")):
        require(not path.is_symlink(), "unexpected app symlink; review before accepting artifact")
        if path.is_file():
            files[str(path.relative_to(APP))] = {"bytes": path.stat().st_size, "sha256": sha(path)}
    archive = out / "native-acceptance.app.tar.gz"
    run_checked(out, ["tar", "-czf", str(archive), "-C", str(APP.parent), APP.name])
    require(archive.stat().st_size <= 150 * 1024 * 1024, "archive exceeds150MiB")
    guard(out)
    (out / "artifact.json").write_text(json.dumps({"source": expected, "bundleID": IDENTIFIER,
        "archiveBytes": archive.stat().st_size, "archiveSha256": sha(archive), "files": files,
        "compiledAclSha256": sha(out / "compiled-allowed-commands.json"),
        "effectiveEntitlementsSha256": sha(out / "effective-entitlements.plist"),
        "nativeLaunch": False, "nativeAcceptance": False}, indent=2))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["preflight", "watch", "guard", "npm", "build", "verify", "finish"])
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--expected", default=os.environ.get("EXPECTED_SOURCE_SHA", ""))
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    try:
        if args.mode == "preflight":
            preflight(out, args.expected)
        elif args.mode == "watch":
            watch(out)
        elif args.mode == "guard":
            guard(out)
        elif args.mode == "npm":
            run_checked(out, ["npm", "ci", "--offline", "--no-audit", "--no-fund"])
        elif args.mode == "build":
            build(out)
        elif args.mode == "verify":
            verify(out, args.expected)
        else:
            (out / "STOP").touch()
            if (out / "watch.pid").exists():
                until = time.monotonic() + 3
                while not (out / "watch.stopped").exists() and time.monotonic() < until:
                    time.sleep(0.1)
                require((out / "watch.stopped").exists(), "own resource watcher did not stop")
            guard(out)
            total = sum(p.stat().st_size for p in out.rglob("*") if p.is_file())
            if total > 150 * 1024 * 1024:
                (out / "native-acceptance.app.tar.gz").unlink(missing_ok=True)
                raise RuntimeError("total evidence/artifact exceeds150MiB; archive withheld")
    except Exception as error:
        print(f"::error::{error}", file=sys.stderr)
        (out / "native-acceptance.app.tar.gz").unlink(missing_ok=True)
        with (out / "failure.txt").open("a") as failure:
            failure.write(f"{args.mode}: {error}\n")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
