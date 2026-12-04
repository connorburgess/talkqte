"""Opt-in default-libtest receipt and retention; never launches the libtest.

Raw Cargo output stays in bounded private scratch. Public forwarding is fixed
summary text only. No installer, compiler runner, native inventory or decoder.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import resource
import shutil
import stat
import subprocess
import sys
import tomllib
from urllib.parse import unquote, urlsplit

SOURCE = "dd4d89d8e30e94b18aee5b53aa36ae82cd69c075"
TREE = "07e68badb459a3e69fcdf57a700886fa454b34d6"
MIB = 1024 * 1024
RECEIPT_CAP = 10 * MIB
RECEIPT_RESERVE = 64 * 1024
LINE_CAP = 128 * 1024
STAGE_CAP = 100 * MIB
METADATA_RESERVE = MIB
FAILURE_RESERVE = 64 * 1024
FREE_FLOOR = 5 * 1024 ** 3
CASE = "meeting_history::playback::descriptor::codec::tests::native_descriptor_callback_roundtrip"


class Refused(RuntimeError):
    """Only fixed, non-sensitive codes may be forwarded."""


def require(value, code):
    if not value:
        raise Refused(code)


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(65536), b""):
            h.update(block)
    return h.hexdigest()


def json_bytes(value):
    return (json.dumps(value, sort_keys=True, indent=2) + "\n").encode()


def write_json(path, value, cap=METADATA_RESERVE):
    data = json_bytes(value)
    require(len(data) <= cap, "metadata-cap")
    path.write_bytes(data)


def candidate(message, root):
    """Return only the root target; paths stay private until normalized."""
    target = message.get("target")
    if not isinstance(target, dict) or target.get("name") != "talkqte_lib":
        return None
    manifest = root / "src-tauri/Cargo.toml"
    src = root / "src-tauri/src/lib.rs"
    require(message.get("manifest_path") == str(manifest), "root-manifest")
    require(target.get("src_path") == str(src), "root-source")
    package = tomllib.loads(manifest.read_text())["package"]
    identity = urlsplit(message.get("package_id", ""))
    require(identity.scheme in ("path+file", "file") and not identity.netloc,
            "root-package")
    require(Path(unquote(identity.path)) == manifest.parent and
            identity.fragment in (package["version"],
                                  package["name"] + "@" + package["version"]),
            "root-package")
    kinds = {"staticlib", "cdylib", "rlib"}
    require(set(target.get("kind", [])) == kinds and
            set(target.get("crate_types", [])) == kinds and target.get("test") is True,
            "library-target")
    profile = message.get("profile")
    require(isinstance(profile, dict) and type(profile.get("test")) is bool, "test-profile")
    require(profile.get("opt_level") in ("0", "1", "2", "3", "s", "z") and
            profile.get("debuginfo") in (None, 0, 1, 2, "line-directives-only", "line-tables-only") and
            type(profile.get("debug_assertions")) is bool and
            type(profile.get("overflow_checks")) is bool, "profile-fields")
    require(isinstance(message.get("features"), list) and
            all(isinstance(feature, str) for feature in message["features"]), "feature-fields")
    require(isinstance(message.get("fresh"), bool), "fresh-field")
    require("executable" in message, "executable-field")
    executable = message.get("executable")
    if profile["test"] is False:
        # Whole cargo test also builds this ordinary library for linked targets.
        # A valid non-test/null record is not the libtest and must not poison it.
        require(executable is None, "non-test-executable")
        return None
    require(message["features"] == [], "default-features")
    require(isinstance(executable, str) and len(executable) <= 4096, "executable-field")
    path = Path(executable)
    require(path.is_absolute() and ".." not in path.parts, "executable-path")
    try:
        relative = path.relative_to(root)
    except ValueError:
        raise Refused("executable-path") from None
    require(relative.parent == Path("src-tauri/target/debug/deps"), "executable-path")
    return {"executable": relative.as_posix(), "package": package["name"],
            "version": package["version"], "target": "talkqte_lib",
            "kind": sorted(kinds), "features": [], "test_profile": True,
            "profile": {key: profile[key] for key in
                        ("opt_level", "debuginfo", "debug_assertions", "overflow_checks", "test")},
            "fresh": message["fresh"]}


def collect(stream, raw, root):
    """Bound before write/parse. Drain after refusal without growing buffers.

    Artifact recognition ends at the first build-finished. Later test output
    cannot forge a second Cargo phase. No arbitrary line is printed.
    """
    seen = 0
    stored = 0
    errors = set()
    matches = []
    boundary = False
    success = False
    lines = 0
    while True:
        line = stream.readline(LINE_CAP)
        if not line:
            break
        seen += len(line)
        lines += 1
        if len(line) == LINE_CAP and not line.endswith(b"\n"):
            errors.add("line-cap")
        if stored + len(line) > RECEIPT_CAP - RECEIPT_RESERVE:
            errors.add("receipt-cap")
        if errors & {"line-cap", "receipt-cap"}:
            # Do not parse/store this chunk or any later chunk. Cargo is still
            # drained so a receipt refusal is not silently converted to SIGPIPE.
            continue
        raw.write(line)
        stored += len(line)
        if boundary or not line.lstrip().startswith(b"{"):
            continue
        try:
            message = json.loads(line)
            require(isinstance(message, dict), "malformed-message")
            reason = message.get("reason")
            if reason == "build-finished":
                boundary = True
                success = message.get("success") is True
                require(success, "build-failed")
            elif reason == "compiler-artifact":
                selected = candidate(message, root)
                if selected is not None:
                    require(not matches, "duplicate-root")
                    matches.append(selected)
            # build-script-executed/env/out_dir and rendered diagnostics never
            # leave private scratch. Unknown/mixed output is not forwarded.
        except (ValueError, TypeError, KeyError, Refused) as error:
            errors.add(str(error) if isinstance(error, Refused) else "malformed-message")
    if not boundary:
        errors.add("missing-build-finished")
    if not success:
        errors.add("build-not-successful")
    if len(matches) != 1:
        errors.add("root-count")
    return {"ok": not errors, "errors": sorted(errors), "received_bytes": seen,
            "stored_bytes": stored, "lines": lines, "build_finished": boundary,
            "build_success": success, "candidate": matches[0] if len(matches) == 1 else None}


def check_source(root, tool):
    require(re.fullmatch(r"[0-9a-f]{40}", tool) is not None, "tool-sha")
    require(tool == os.environ.get("GITHUB_SHA") == os.environ.get("D2_WORKFLOW_SHA"),
            "tool-workflow-dispatch")
    require(digest(Path(__file__)) == os.environ.get("D2_HELPER_SHA256"), "helper-hash")
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root, text=True,
                                       timeout=5).strip()
    require(git("rev-parse", "HEAD") == SOURCE and
            git("rev-parse", "HEAD^{tree}") == TREE, "source-pin")
    require(not git("diff", "--name-only", "HEAD"), "source-dirty")
    return {"source_sha": SOURCE, "source_tree": TREE, "tool_sha": tool,
            "helper_sha256": digest(Path(__file__))}


def checked_file(root, relative):
    path = root
    require(not root.is_symlink() and root.is_dir(), "source-directory")
    for part in Path(relative).parts:
        require(part not in ("", ".", "..") and not Path(part).is_absolute(), "path-component")
        path = path / part
        require(not stat.S_ISLNK(path.lstat().st_mode), "path-symlink")
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode), "not-regular")
    return path, info


def headroom(directory, binary_bytes):
    loads = os.getloadavg()
    free = shutil.disk_usage(directory).free
    require(len(loads) == 3 and all(math.isfinite(n) and 0 <= n < 20 for n in loads), "load-guard")
    require(free - binary_bytes - METADATA_RESERVE >= FREE_FLOOR, "copy-headroom")
    return {"load": loads, "free_bytes": free}


def copy_exact(source, destination, before):
    flags = os.O_RDONLY | os.O_NOFOLLOW
    with os.fdopen(os.open(source, flags), "rb") as incoming:
        opened = os.fstat(incoming.fileno())
        stamp = lambda s: (s.st_dev, s.st_ino, s.st_size, s.st_mtime_ns)
        require(stamp(opened) == stamp(before), "source-changed-before-copy")
        h = hashlib.sha256()
        remaining = before.st_size
        with destination.open("xb") as outgoing:
            while remaining:
                block = incoming.read(min(remaining, 65536))
                require(block, "copy-short")
                outgoing.write(block)
                h.update(block)
                remaining -= len(block)
        require(not incoming.read(1) and stamp(os.fstat(incoming.fileno())) == stamp(before),
                "source-changed-during-copy")
    os.chmod(destination, stat.S_IMODE(before.st_mode))
    require(digest(destination) == h.hexdigest(), "copy-hash")
    return h.hexdigest()


def header_command(argv, scratch, output_cap):
    """Fixed metadata tools only; bounded regular-file output, no raw logging.

    subprocess.run owns/kills/waits its direct child on timeout. It does not
    establish a process-group/OS fence. Stage is single-threaded.
    """
    require(0 < output_cap <= METADATA_RESERVE, "header-output-budget")
    def limit():
        resource.setrlimit(resource.RLIMIT_FSIZE, (output_cap, output_cap))
    with scratch.open("wb") as output:
        env = {**os.environ, "RUSTUP_AUTO_INSTALL": "0"}
        result = subprocess.run(argv, stdout=output, stderr=subprocess.STDOUT,
                                timeout=5, check=False, preexec_fn=limit, env=env)
    require(scratch.stat().st_size < output_cap, "header-output-cap")
    return result.returncode, scratch.read_text(errors="replace")


def inspect_headers(binary, stage):
    # No libtest --list, help, inventory, native case or build invocation.
    commands = [
        ("rustc", ["rustc", "+1.97.1", "-vV"]),
        ("cargo", ["cargo", "+1.97.1", "-V"]),
        ("arch", ["uname", "-m"]),
        ("os", ["sw_vers"]),
        ("sdk", ["xcrun", "--show-sdk-version"]),
        ("file", ["file", "-b", str(binary)]),
        ("libraries", ["otool", "-L", str(binary)]),
        ("load_commands", ["otool", "-l", str(binary)]),
        ("signature", ["codesign", "--display", "--verbose=4", str(binary)]),
    ]
    results = {}
    used = 0
    scratch = stage / ".header-output"
    try:
        for key, argv in commands:
            code, text = header_command(argv, scratch, METADATA_RESERVE // 4 - used)
            used += len(text.encode())
            if key == "signature" and code != 0 and "code object is not signed at all" in text:
                text, code = "unsigned", 0
            require(code == 0, "header-tool-failed")
            results[key] = text
    finally:
        scratch.unlink(missing_ok=True)
    require(results["arch"].strip() == "arm64", "host-arch")
    require(results["file"].strip().startswith("Mach-O 64-bit executable arm64"), "binary-arch")
    require(results["rustc"].startswith("rustc 1.97.1 "), "compiler-version")
    libraries = []
    for line in results.pop("libraries").splitlines()[1:]:
        library = line.strip().split(" (", 1)[0]
        require(library.startswith(("/System/Library/", "/usr/lib/")), "non-system-linkage")
        libraries.append(library)
    require(libraries, "missing-linkage")
    loads = results.pop("load_commands")
    rpaths = re.findall(r"cmd LC_RPATH\s+cmdsize \d+\s+path (.*?) \(offset", loads)
    require(all(p.startswith(("/System/Library/", "/usr/lib/")) for p in rpaths), "non-system-rpath")
    minimum = re.search(r"\bminos (\d+(?:\.\d+)*)", loads)
    if "cmd LC_BUILD_VERSION" in loads:
        require(re.search(r"(?m)^\s*platform (?:1|macos)\s*$", loads), "binary-platform")
    if minimum is None:
        minimum = re.search(r"cmd LC_VERSION_MIN_MACOSX\s+cmdsize \d+\s+version (\d+(?:\.\d+)*)", loads)
    require(minimum is not None, "minimum-os-missing")
    # xcrun reports the HOST SDK. It cannot substitute for missing/invalid
    # SDK fields encoded in this actual Mach-O file.
    binary_sdks = re.findall(r"(?m)^\s*sdk\s+(\S+)\s*$", loads)
    require(0 < len(binary_sdks) <= 4 and all(
        re.fullmatch(r"[1-9]\d{0,4}(?:\.\d{1,3}){0,2}", version) and
        int(version.split(".")[0]) <= 65535 and
        all(int(part) <= 255 for part in version.split(".")[1:])
        for version in binary_sdks), "binary-sdk-missing-or-invalid")
    signature = results.pop("signature")
    results["signature"] = [line for line in signature.splitlines()
                            if line == "unsigned" or line.startswith(
                                ("Signature=", "Identifier=", "TeamIdentifier=", "CodeDirectory ", "Runtime Version="))]
    require(results["signature"], "signature-status-missing")
    results.update(libraries=libraries, rpaths=rpaths, minimum_os=minimum.group(1),
                   sdk_load_commands=binary_sdks)
    return results


def stage(root, out, tool, cargo_exit, collector_exit):
    provenance = check_source(root, tool)
    diagnostics = out / "diagnostics"
    diagnostics.mkdir(exist_ok=True)
    payload = out / "payload"
    work = out / "staging"
    refusal = {**provenance, "cargo_exit": cargo_exit, "collector_exit": collector_exit,
               "complete": False, "executable_included": False, "stage_cap": STAGE_CAP,
               "metadata_reserve": METADATA_RESERVE}
    try:
        require(all(type(code) is int and 0 <= code <= 255
                    for code in (cargo_exit, collector_exit)), "status-fields")
        require(cargo_exit == 0 and collector_exit == 0, "cargo-or-collector-failed")
        receipt = json.loads((out / "receipt.json").read_text())
        require(receipt["ok"] and receipt["build_success"] and receipt["build_finished"], "receipt-refused")
        selected = receipt["candidate"]
        relative = Path(selected["executable"])
        require(relative.parent == Path("src-tauri/target/debug/deps") and
                not relative.is_absolute() and ".." not in relative.parts, "staged-path")
        binary, info = checked_file(root, relative)
        refusal["binary_bytes"] = info.st_size
        # Fixed reserved metadata budget BEFORE copy or header inspection.
        require(0 < info.st_size <= STAGE_CAP - METADATA_RESERVE, "binary-over-stage-cap")
        limits = headroom(out, info.st_size)
        require(not payload.exists() and not work.exists(), "stage-already-exists")
        work.mkdir(mode=0o700)
        copied = work / "talkqte_lib.default"
        binary_hash = copy_exact(binary, copied, info)
        metadata = inspect_headers(copied, work)
        def metadata_room(size):
            present = sum(p.stat().st_size for p in work.iterdir()) - info.st_size
            require(present + size <= METADATA_RESERVE - FAILURE_RESERVE, "metadata-reserve")
        source_hashes = {name: digest(root / name) for name in (
            "src-tauri/Cargo.toml", "src-tauri/Cargo.lock", "rust-toolchain.toml",
            "src-tauri/build.rs", "src-tauri/src/lib.rs",
            "src-tauri/src/meeting_history/descriptor.rs",
            "src-tauri/src/playback/decoder/descriptor_macos.rs")}
        for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
            item, item_info = checked_file(root, Path(name))
            require(item_info.st_size <= METADATA_RESERVE // 4, "notice-size")
            metadata_room(item_info.st_size)
            copy_exact(item, work / name, item_info)
        manifest = {**provenance, "run_id": os.environ["GITHUB_RUN_ID"],
                    "run_attempt": os.environ["GITHUB_RUN_ATTEMPT"],
                    "workflow_ref": os.environ["GITHUB_WORKFLOW_REF"],
                    "runner_image": {k: os.environ.get(k) for k in ("ImageOS", "ImageVersion")},
                    "candidate": selected, "source_hashes": source_hashes, "metadata": metadata,
                    "binary": {"name": copied.name, "bytes": info.st_size, "sha256": binary_hash,
                               "mode": stat.S_IMODE(info.st_mode)},
                    "resources_before_copy": limits, "cargo_exit": cargo_exit,
                    "collector_exit": collector_exit, "ignored_case": CASE,
                    "native_case_executed": False, "complete": True, "retention_days": 3,
                    "limits": {"stage_bytes": STAGE_CAP, "metadata_bytes": METADATA_RESERVE},
                    "disclosures": ["debug binary can contain CI/source paths; not scrubbed",
                                    "action ZIP/spool size unmeasured; acquisition budget separate",
                                    "no executable inventory or native/host compatibility acceptance"]}
        encoded = json_bytes(manifest)
        metadata_room(len(encoded))
        (work / "provenance.json").write_bytes(encoded)
        names = sorted(p.name for p in work.iterdir())
        checksums = "".join(f"{digest(work / name)}  {name}\n" for name in names)
        metadata_room(len(checksums.encode()))
        (work / "SHA256SUMS").write_text(checksums)
        all_files = list(work.iterdir())
        require(all(p.is_file() and not p.is_symlink() for p in all_files), "stage-file-type")
        total = sum(p.stat().st_size for p in all_files)
        require(total <= STAGE_CAP and total - info.st_size <= METADATA_RESERVE - FAILURE_RESERVE,
                "final-stage-cap")
        require(digest(copied) == binary_hash, "final-binary-hash")
        require(not (work / ".header-output").exists(), "header-scratch-remains")
        headroom(out, 0)
        work.rename(payload)
        return True
    except (Refused, OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        refusal["reason"] = str(error) if isinstance(error, Refused) else type(error).__name__
        refusal["errno"] = getattr(error, "errno", None)
        write_json(diagnostics / "refusal.json", refusal, FAILURE_RESERVE)
        # Owned partial staging is never uploaded. No broad cleanup/caches.
        return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phase", choices=("collect", "stage"))
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--tool-sha", required=True)
    parser.add_argument("--cargo-exit", type=int, default=255)
    parser.add_argument("--collector-exit", type=int, default=255)
    args = parser.parse_args()
    root = args.root.resolve()
    if args.phase == "collect":
        check_source(root, args.tool_sha)
        args.out.mkdir(mode=0o700, exist_ok=False)
        with (args.out / "receipt.raw").open("xb") as raw:
            receipt = collect(sys.stdin.buffer, raw, root)
        write_json(args.out / "receipt.json", receipt, RECEIPT_RESERVE - 4096)
        print("Default Cargo receipt accepted." if receipt["ok"] else "Default Cargo receipt refused.")
        return 0 if receipt["ok"] else 1
    status_path = args.out / "status.json"
    status = json.loads(status_path.read_text()) if status_path.exists() else {}
    ok = stage(root, args.out, args.tool_sha,
               status.get("cargo_exit", args.cargo_exit),
               status.get("collector_exit", args.collector_exit))
    if ok:
        with open(os.environ["GITHUB_OUTPUT"], "a") as output:
            output.write("complete=true\n")
    print("Default libtest staged." if ok else "Default libtest retention refused; metadata only.")
    return 0 if ok else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (Refused, OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        # Never echo arbitrary exception arguments, raw Cargo lines or env.
        print("D2 retention refused: " + (str(error) if isinstance(error, Refused) else type(error).__name__),
              file=sys.stderr)
        sys.exit(1)
